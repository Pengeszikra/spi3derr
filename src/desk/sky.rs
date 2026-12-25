// A star map on the GPU as Spider Paint draws it (index.html's sky layers and the engine's planet shader), from the map's own
// file (spi3derr keeps it as Sky.raw):
//   - the planets: ray-traced spheres with procedural surfaces, atmospheres and rings (engine planet.ts, PLANET_GLSL_*);
//   - the black holes: a small Schwarzschild ray tracer, the accretion disc above, below and round the shadow (HOLE_FS);
//   - the Milky Way's point cloud and the galaxies sampled from their recipes while they are big on screen (the cloud layer,
//     crate::galaxy = the engine's galaxyPoints), screen-blended, hidden behind a hole's shadow or a planet;
//   - the glow of every star, galaxy and hole (a soft sprite a few pixels wide even when the object is far below a pixel), and
//     the stars' own discs when they are big enough.
// Everything is placed relative to the eye in doubles on the CPU (a planet 1e-9 light years big next to galaxies 5e7 ly away).
use super::gl::{self, Gl, GLuint};
use super::gpu::{program, Prog};
use crate::json::{self, Json};
use crate::math::*;
use std::collections::HashMap;
use std::ffi::c_void;

const LIVE_PX: f64 = 12.0;
const LIVE_POINT_LY: f64 = 140.0;
const LIVE_MAX: usize = 64;
const LIVE_FULL_PX: f64 = 300.0;
const LIVE_POINTS: usize = 1_200_000;
const LIVE_CACHE_POINTS: usize = 3_000_000;
const HOLE_DISC: [f32; 2] = [2.85, 13.0];
const HOLE_REACH: f64 = 15.0;
const HOLE_CORE: f32 = 2.75;
const HOLE_SHADOW: f64 = 3.7;
const HOLE_MAX: usize = 4;
const GLOW_RANGE: f64 = 7000.0;

/// What the picture's camera is, in Spider Paint's terms: the eye and its axes, the focal length and the half size in CSS
/// pixels (device pixels / dpr), the viewport in the window.
pub struct View {
    pub eye: V3,
    pub f: V3,
    pub r: V3,
    pub u: V3,
    pub k: f64,
    pub half: (f64, f64),
    pub dpr: f64,
    pub vp: (i32, i32, i32, i32),
    /// the projection times the view's turn (no move: the eye at the origin), column-major
    pub vp_rot: [f32; 16],
}

struct Inst {
    at: V3,
    size: f64,
    scale: f64,
    rot: (f64, f64),
    glow: f64,
    glow_rgb: [f32; 3],
    ball_rgb: [f32; 3],
    far: bool,
    hole: bool,
    galaxy: Option<(String, Json)>,
    planet: Option<Json>,
}

pub struct SkyGpu {
    key: String,
    insts: Vec<Inst>,
    cloud_prog: Prog,
    hole_prog: Prog,
    planet_prog: Prog,
    glow_prog: Prog,
    cloud: (GLuint, GLuint, i32),
    live: (GLuint, GLuint, i32),
    live_key: String,
    live_origin: V3,
    live_set: Vec<usize>,
    cache: HashMap<String, crate::galaxy::Points>,
    cached: usize,
    quad: (GLuint, GLuint),
    planets: (GLuint, GLuint),
    glows: (GLuint, GLuint),
    started: std::time::Instant,
    /// a frame needs to follow (galaxies still to sample)
    pub more: bool,
}

const GLOW_VS: &str = r#"#version 330 core
layout(location = 0) in vec2 aP;
layout(location = 1) in vec2 aQ;
layout(location = 2) in vec4 aC;
layout(location = 3) in float aM;
out vec2 vQ; out vec4 vC; out float vM;
void main() { gl_Position = vec4(aP, 0.0, 1.0); vQ = aQ; vC = aC; vM = aM; }
"#;

// the glow sprite (index.html glowSprite's radial gradient: white-ish heart, the colour, a soft edge), added on; mode 1: a
// star's own disc, flat (its emissive ball), with a pixel of soft edge
const GLOW_FS: &str = r#"#version 330 core
in vec2 vQ; in vec4 vC; in float vM;
out vec4 o;
void main() {
  float r = length(vQ);
  if (r > 1.0) discard;
  if (vM > 0.5) {
    o = vec4(vC.rgb, clamp((1.0 - r) / max(fwidth(r), 1e-4), 0.0, 1.0) * vC.a);
    return;
  }
  vec3 heart = vC.rgb + (1.0 - vC.rgb) * 0.35;
  vec3 c; float a;
  if (r < 0.15) { float t = r / 0.15; c = mix(heart, vC.rgb, t); a = mix(1.0, 0.95, t); }
  else if (r < 0.5) { float t = (r - 0.15) / 0.35; c = vC.rgb; a = mix(0.95, 0.3, t); }
  else { float t = (r - 0.5) / 0.5; c = vC.rgb; a = mix(0.3, 0.0, t); }
  o = vec4(c, a * vC.a);
}
"#;

fn instsize(o: &Json) -> f64 {
    match o.get("scale") {
        Json::Num(n) => *n,
        s => s.get("core").num().or_else(|| s.get("*").num()).unwrap_or(1.0),
    }
}

/// index.html glowRgb: 4 bits a channel, the pale tints pushed so the glow reads as the star's colour
fn glow_rgb(hex: Option<&str>) -> [f32; 3] {
    let c = hex.filter(|h| h.len() == 7 && h.starts_with('#') && h[1..].chars().all(|c| c.is_ascii_hexdigit())).unwrap_or("#ffffff").as_bytes();
    let nib = |i: usize| {
        let h = (c[i] as char).to_digit(16).unwrap_or(15) as f64;
        h * 16.0 + h
    };
    let base = [nib(1), nib(3), nib(5)];
    let lum = (base[0] + base[1] + base[2]) / 3.0;
    base.map(|v| ((lum + (v - lum) * 1.8).round().clamp(0.0, 255.0) / 255.0) as f32)
}

fn hex3(hex: Option<&str>) -> [f32; 3] {
    let c = crate::scene::hex_rgb(hex.unwrap_or("#ffffff"));
    [c[0] as f32 / 255.0, c[1] as f32 / 255.0, c[2] as f32 / 255.0]
}

impl SkyGpu {
    pub fn new(gl: &Gl) -> Result<SkyGpu, String> {
        let cloud_prog = program(gl, include_str!("shaders/cloud.vert"), include_str!("shaders/cloud.frag"), &["uEye", "uF", "uR", "uU", "uK", "uHalf", "uDpr", "uHole"])?;
        let hole_prog = program(gl, "#version 330 core\nlayout(location = 0) in vec2 aP; void main() { gl_Position = vec4(aP, 0.0, 1.0); }\n", include_str!("shaders/hole.frag"), &["uEye", "uF", "uR", "uU", "uC", "uN", "uE1", "uK", "uHalf", "uRs", "uScale", "uH", "uIn", "uOut", "uB", "uCore", "uOff"])?;
        let planet_prog = program(gl, include_str!("shaders/planet.vert"), include_str!("shaders/planet.frag"), &["uInv", "uVpR", "uRes", "uOff"])?;
        let glow_prog = program(gl, GLOW_VS, GLOW_FS, &[])?;
        let mk = || {
            let (mut a, mut b) = (0, 0);
            unsafe {
                (gl.glGenVertexArrays)(1, &mut a);
                (gl.glGenBuffers)(1, &mut b);
            }
            (a, b)
        };
        let (cloud, live, quad, planets, glows) = (mk(), mk(), mk(), mk(), mk());
        unsafe {
            // the point layers: x y z radius r g b brightness
            for (vao, vbo) in [cloud, live] {
                (gl.glBindVertexArray)(vao);
                (gl.glBindBuffer)(gl::ARRAY_BUFFER, vbo);
                for (loc, n, off) in [(0, 3, 0), (1, 1, 3), (2, 3, 4), (3, 1, 7)] {
                    (gl.glVertexAttribPointer)(loc, n, gl::FLOAT, gl::FALSE, 32, (off * 4) as *const c_void);
                    (gl.glEnableVertexAttribArray)(loc);
                }
            }
            (gl.glBindVertexArray)(quad.0);
            (gl.glBindBuffer)(gl::ARRAY_BUFFER, quad.1);
            let q: [f32; 8] = [-1.0, -1.0, 1.0, -1.0, -1.0, 1.0, 1.0, 1.0];
            (gl.glBufferData)(gl::ARRAY_BUFFER, 32, q.as_ptr() as *const c_void, gl::STATIC_DRAW);
            (gl.glVertexAttribPointer)(0, 2, gl::FLOAT, gl::FALSE, 8, std::ptr::null());
            (gl.glEnableVertexAttribArray)(0);
            // a planet: 36 floats, nine vec4 a planet (per instance)
            (gl.glBindVertexArray)(planets.0);
            (gl.glBindBuffer)(gl::ARRAY_BUFFER, planets.1);
            for loc in 0..9 {
                (gl.glVertexAttribPointer)(loc, 4, gl::FLOAT, gl::FALSE, 144, (loc as usize * 16) as *const c_void);
                (gl.glEnableVertexAttribArray)(loc);
                (gl.glVertexAttribDivisor)(loc, 1);
            }
            // the glows: x y (NDC), q (−1…1 across the sprite), rgba, mode
            (gl.glBindVertexArray)(glows.0);
            (gl.glBindBuffer)(gl::ARRAY_BUFFER, glows.1);
            for (loc, n, off) in [(0, 2, 0), (1, 2, 2), (2, 4, 4), (3, 1, 8)] {
                (gl.glVertexAttribPointer)(loc, n, gl::FLOAT, gl::FALSE, 36, (off * 4) as *const c_void);
                (gl.glEnableVertexAttribArray)(loc);
            }
        }
        Ok(SkyGpu {
            key: String::new(),
            insts: vec![],
            cloud_prog,
            hole_prog,
            planet_prog,
            glow_prog,
            cloud: (cloud.0, cloud.1, 0),
            live: (live.0, live.1, 0),
            live_key: String::new(),
            live_origin: [0.0; 3],
            live_set: vec![],
            cache: HashMap::new(),
            cached: 0,
            quad,
            planets,
            glows,
            started: std::time::Instant::now(),
            more: false,
        })
    }

    /// The map's instances and its cloud, once per map.
    fn load(&mut self, gl: &Gl, raw: &Json, key: &str) {
        if self.key == key {
            return;
        }
        self.key = key.to_string();
        let pal: HashMap<&str, &str> = raw.get("palette").arr().iter().filter_map(|m| Some((m.get("name").str()?, m.get("color").str()?))).collect();
        self.insts = raw
            .get("objects")
            .arr()
            .iter()
            .filter_map(|o| {
                let at = o.get("at").vec3()?;
                let core = o.get("mats").get("core").str();
                let rot = o.get("rot").arr();
                let galaxy = match o.get("galaxy") {
                    g @ Json::Obj(_) => Some((json::stringify(g, false), g.clone())),
                    _ => None,
                };
                Some(Inst {
                    at,
                    size: instsize(o),
                    scale: o.get("scale").num().unwrap_or_else(|| instsize(o)),
                    rot: (rot.first().map(|v| v.f(0.0)).unwrap_or(0.0), rot.get(1).map(|v| v.f(0.0)).unwrap_or(0.0)),
                    glow: o.get("glow").num().unwrap_or(0.0),
                    glow_rgb: glow_rgb(o.get("glowColor").str().or_else(|| o.get("color").str())),
                    ball_rgb: hex3(core.and_then(|c| pal.get(c).copied()).or_else(|| o.get("color").str())),
                    far: o.get("far").bool().unwrap_or(false),
                    hole: core == Some("bh-core"),
                    galaxy,
                    planet: match o.get("planet") {
                        p @ Json::Obj(_) => Some(p.clone()),
                        _ => None,
                    },
                })
            })
            .collect();
        // the Milky Way's cloud: x y z (× unit) radius colour brightness / 100
        let c = raw.get("cloud");
        let unit = c.get("unit").f(1.0);
        let (p, r, col, l) = (c.get("p").arr(), c.get("r").arr(), c.get("c").arr(), c.get("l").arr());
        let n = r.len().min(p.len() / 3).min(col.len()).min(l.len());
        let mut data: Vec<f32> = Vec::with_capacity(n * 8);
        for i in 0..n {
            let cc = col[i].f(0.0) as u32;
            data.extend_from_slice(&[(p[3 * i].f(0.0) * unit) as f32, (p[3 * i + 1].f(0.0) * unit) as f32, (p[3 * i + 2].f(0.0) * unit) as f32, r[i].f(0.0) as f32, ((cc >> 16) & 255) as f32 / 255.0, ((cc >> 8) & 255) as f32 / 255.0, (cc & 255) as f32 / 255.0, (l[i].f(0.0) / 100.0) as f32]);
        }
        unsafe {
            (gl.glBindBuffer)(gl::ARRAY_BUFFER, self.cloud.1);
            (gl.glBufferData)(gl::ARRAY_BUFFER, (data.len() * 4) as isize, data.as_ptr() as *const c_void, gl::STATIC_DRAW);
        }
        self.cloud.2 = n as i32;
        self.live_key.clear();
        self.live.2 = 0;
        self.live_set.clear();
    }

    pub fn draw(&mut self, gl: &Gl, raw: &Json, key: &str, v: &View) {
        self.load(gl, raw, key);
        self.more = false;
        unsafe {
            (gl.glDisable)(gl::DEPTH_TEST);
            (gl.glDepthMask)(gl::FALSE);
        }
        self.draw_planets(gl, v);
        let traced = self.draw_holes(gl, v);
        self.live_galaxies(gl, v);
        self.draw_cloud(gl, v);
        self.draw_glows(gl, v, &traced);
        unsafe {
            (gl.glDepthMask)(gl::TRUE);
            (gl.glDisable)(gl::BLEND);
        }
    }

    fn rel(&self, at: V3, v: &View) -> (V3, f64, f64) {
        let d = sub(at, v.eye);
        (d, len(d), dot(d, v.f))
    }

    // ---- the planets (engine planet.ts planetInstances + PLANET_GLSL)
    fn draw_planets(&mut self, gl: &Gl, v: &View) {
        let m = v.vp_rot.map(|x| x as f64);
        let mut out: Vec<f32> = vec![];
        let t = self.started.elapsed().as_secs_f64();
        for i in &self.insts {
            let Some(p) = &i.planet else { continue };
            let r = i.size;
            if !(r > 0.0) {
                continue;
            }
            let c = sub(i.at, v.eye);
            let atm = if p.get("atmosphere").is_null() { 0.0 } else { p.get("atmosphere").get("size").f(0.025) };
            let ring = p.get("ring");
            let reach = r * (1.0 + atm * 1.5).max(ring.get("outer").f(0.0)) * 1.02;
            let d = len(c);
            let mut rect = [-1.0f64, -1.0, 1.0, 1.0];
            if d > reach * 1.05 {
                let (mut x0, mut y0, mut x1, mut y1, mut behind) = (f64::INFINITY, f64::INFINITY, f64::NEG_INFINITY, f64::NEG_INFINITY, false);
                for k in 0..8 {
                    let q = [c[0] + if k & 1 != 0 { reach } else { -reach }, c[1] + if k & 2 != 0 { reach } else { -reach }, c[2] + if k & 4 != 0 { reach } else { -reach }];
                    let w = m[3] * q[0] + m[7] * q[1] + m[11] * q[2] + m[15];
                    if w <= 0.0 {
                        behind = true;
                        break;
                    }
                    let x = (m[0] * q[0] + m[4] * q[1] + m[8] * q[2] + m[12]) / w;
                    let y = (m[1] * q[0] + m[5] * q[1] + m[9] * q[2] + m[13]) / w;
                    x0 = x0.min(x);
                    y0 = y0.min(y);
                    x1 = x1.max(x);
                    y1 = y1.max(y);
                }
                if !behind {
                    if x1 < -1.0 || x0 > 1.0 || y1 < -1.0 || y0 > 1.0 {
                        continue;
                    }
                    rect = [x0.max(-1.0), y0.max(-1.0), x1.min(1.0), y1.min(1.0)];
                } else if m[3] * c[0] + m[7] * c[1] + m[11] * c[2] + m[15] < -reach {
                    continue;
                }
            }
            let pole = norm(p.get("pole").vec3().unwrap_or([0.0, 1.0, 0.0]));
            let e1 = norm(cross(if pole[1].abs() > 0.9 { [1.0, 0.0, 0.0] } else { [0.0, 1.0, 0.0] }, pole));
            let lp = p.get("light").vec3().unwrap_or([0.0; 3]);
            let l = norm(sub(lp, i.at));
            let cols = p.get("colors").arr();
            let col = |k: usize, d: [f64; 3]| cols.get(k).and_then(|c| c.str()).map(|h| hex3(Some(h)).map(|x| x as f64)).unwrap_or(d);
            let (c0, c1, c2) = (col(0, [0.6, 0.6, 0.6]), col(1, [0.8, 0.8, 0.8]), col(2, [0.4, 0.4, 0.4]));
            let c3 = ring.get("color").str().or_else(|| p.get("atmosphere").get("color").str()).map(|h| hex3(Some(h)).map(|x| x as f64)).unwrap_or([0.6, 0.75, 1.0]);
            let kind = match p.get("kind").str() {
                Some("gas") => 1.0,
                Some("earth") => 2.0,
                Some("ice") => 3.0,
                Some("cloud") => 4.0,
                Some("lava") => 5.0,
                _ => 0.0,
            };
            let spot = if p.get("spot").bool().unwrap_or(false) { 1.0 } else { 0.0 };
            let row = [
                c[0] / r, c[1] / r, c[2] / r, r,
                rect[0], rect[1], rect[2], rect[3],
                pole[0], pole[1], pole[2], kind,
                e1[0], e1[1], e1[2], p.get("seed").f(0.0) % 1000.0,
                l[0], l[1], l[2], ring.get("inner").f(0.0),
                c0[0], c0[1], c0[2], ring.get("outer").f(0.0),
                c1[0], c1[1], c1[2], atm,
                c2[0], c2[1], c2[2], p.get("detail").f(-1.0),
                c3[0], c3[1], c3[2], spot + (t.floor() % 10000.0) * 2.0,
            ];
            out.extend(row.iter().map(|x| *x as f32));
        }
        let n = out.len() / 36;
        if n == 0 {
            return;
        }
        let inv = inv4(&v.vp_rot);
        let p = &self.planet_prog;
        unsafe {
            (gl.glEnable)(gl::BLEND);
            (gl.glBlendFunc)(gl::SRC_ALPHA, gl::ONE_MINUS_SRC_ALPHA);
            (gl.glUseProgram)(p.id);
            (gl.glUniformMatrix4fv)(p.u["uInv"], 1, gl::FALSE, inv.as_ptr());
            (gl.glUniformMatrix4fv)(p.u["uVpR"], 1, gl::FALSE, v.vp_rot.as_ptr());
            (gl.glUniform4f)(p.u["uRes"], v.vp.2 as f32, v.vp.3 as f32, 0.0, 0.0);
            (gl.glUniform2f)(p.u["uOff"], v.vp.0 as f32, v.vp.1 as f32);
            (gl.glBindVertexArray)(self.planets.0);
            (gl.glBindBuffer)(gl::ARRAY_BUFFER, self.planets.1);
            (gl.glBufferData)(gl::ARRAY_BUFFER, (out.len() * 4) as isize, out.as_ptr() as *const c_void, gl::STREAM_DRAW);
            (gl.glDrawArraysInstanced)(gl::TRIANGLES, 0, 6, n as i32);
        }
    }

    // ---- the black holes (index.html holePlans + HOLE_FS)
    fn draw_holes(&mut self, gl: &Gl, v: &View) -> Vec<usize> {
        let mut ranked: Vec<(usize, f64)> = self.insts.iter().enumerate().filter(|(_, i)| i.hole).map(|(n, i)| (n, HOLE_REACH * i.size.max(1e-300) * v.k / len(sub(i.at, v.eye)).max(1e-9))).filter(|(_, p)| *p >= 6.0).collect();
        ranked.sort_by(|a, b| b.1.total_cmp(&a.1));
        ranked.truncate(HOLE_MAX);
        let traced: Vec<usize> = ranked.iter().map(|r| r.0).collect();
        let p = &self.hole_prog;
        let mut began = false;
        for &(n, _) in &ranked {
            let i = &self.insts[n];
            let rs = if i.size > 0.0 { i.size } else { 1.0 };
            let (d, dist, depth) = self.rel(i.at, v);
            let reach = HOLE_REACH * rs;
            let px_r = reach * v.k / depth.max(1e-9);
            if depth <= reach * 0.2 && dist > reach {
                continue;
            }
            if px_r < 6.0 {
                continue;
            }
            let (w, h) = (v.half.0 * 2.0, v.half.1 * 2.0);
            let mut sc = [0.0, 0.0, w, h];
            if dist > reach * 1.05 {
                let cx = v.half.0 + dot(d, v.r) / depth * v.k;
                let cy = v.half.1 - dot(d, v.u) / depth * v.k;
                sc = [(cx - px_r * 1.05).max(0.0), (cy - px_r * 1.05).max(0.0), (cx + px_r * 1.05).min(w), (cy + px_r * 1.05).min(h)];
                if sc[2] <= sc[0] || sc[3] <= sc[1] {
                    continue;
                }
            }
            let (ta, tb) = i.rot;
            let nrm = [ta.sin() * tb.sin(), ta.cos(), ta.sin() * tb.cos()];
            let e = if nrm[0].abs() < 0.9 { [1.0, 0.0, 0.0] } else { [0.0, 1.0, 0.0] };
            let e1 = norm(sub(e, mul(nrm, dot(e, nrm))));
            unsafe {
                if !began {
                    began = true;
                    (gl.glEnable)(gl::BLEND);
                    (gl.glBlendFunc)(gl::ONE, gl::ONE_MINUS_SRC_ALPHA); // (premultiplied)
                    (gl.glUseProgram)(p.id);
                    (gl.glBindVertexArray)(self.quad.0);
                }
                let s = v.dpr;
                (gl.glEnable)(gl::SCISSOR_TEST);
                (gl.glScissor)(v.vp.0 + (sc[0] * s).floor() as i32, v.vp.1 + ((h - sc[3]) * s).floor() as i32, ((sc[2] - sc[0]) * s).ceil() as i32 + 1, ((sc[3] - sc[1]) * s).ceil() as i32 + 1);
                let f3 = |x: V3| [x[0] as f32, x[1] as f32, x[2] as f32];
                let set3 = |name: &str, x: V3| {
                    let a = f3(x);
                    (gl.glUniform3f)(p.u[name], a[0], a[1], a[2]);
                };
                set3("uEye", [0.0; 3]);
                set3("uF", v.f);
                set3("uR", v.r);
                set3("uU", v.u);
                set3("uC", d);
                set3("uN", nrm);
                set3("uE1", e1);
                (gl.glUniform1f)(p.u["uK"], v.k as f32);
                (gl.glUniform2f)(p.u["uHalf"], v.half.0 as f32, v.half.1 as f32);
                (gl.glUniform1f)(p.u["uRs"], rs as f32);
                (gl.glUniform1f)(p.u["uScale"], s as f32);
                (gl.glUniform1f)(p.u["uH"], v.vp.3 as f32);
                (gl.glUniform2f)(p.u["uOff"], v.vp.0 as f32, v.vp.1 as f32);
                (gl.glUniform1f)(p.u["uIn"], HOLE_DISC[0]);
                (gl.glUniform1f)(p.u["uOut"], HOLE_DISC[1]);
                (gl.glUniform1f)(p.u["uB"], HOLE_REACH as f32);
                (gl.glUniform1f)(p.u["uCore"], HOLE_CORE);
                (gl.glDrawArrays)(gl::TRIANGLE_STRIP, 0, 4);
            }
        }
        unsafe {
            (gl.glScissor)(v.vp.0, v.vp.1, v.vp.2, v.vp.3);
        }
        traced
    }

    /// the nearest black hole in view darkens what lies behind it (its shadow, about HOLE_SHADOW horizon radii across); so does
    /// a planet or a star whose ball is big on screen: [x, y (CSS px from the middle, y up), radius, its depth]
    fn shadow(&self, v: &View) -> [f32; 4] {
        let mut s = [0.0f64; 4];
        for i in &self.insts {
            let (d, _, depth) = self.rel(i.at, v);
            if depth <= 0.0 {
                continue;
            }
            let rad = if i.hole { HOLE_SHADOW * i.size.max(1e-300) * v.k / depth } else if !i.far { i.size * v.k / depth } else { 0.0 };
            if (i.hole || rad > 2.0) && rad > s[2] {
                s = [dot(d, v.r) / depth * v.k, dot(d, v.u) / depth * v.k, rad, depth];
            }
        }
        s.map(|x| x as f32)
    }

    // ---- the galaxies sampled from their recipes while big on screen (index.html liveGalaxies)
    fn live_galaxies(&mut self, gl: &Gl, v: &View) {
        let mut want: Vec<(f64, usize)> = vec![];
        for (n, i) in self.insts.iter().enumerate() {
            if i.galaxy.is_none() {
                continue;
            }
            let sc = if i.size > 0.0 { i.size } else { 1.0 };
            let (d, dist, depth) = self.rel(i.at, v);
            let px = sc * v.k / dist.max(1e-9);
            if dist > sc {
                if px < LIVE_PX || depth < -sc {
                    continue;
                }
                if depth > 0.0 {
                    let (x, y, reach) = (dot(d, v.r) / depth * v.k, dot(d, v.u) / depth * v.k, sc * v.k / depth);
                    if x.abs() - reach > v.half.0 || y.abs() - reach > v.half.1 {
                        continue;
                    }
                }
            }
            want.push((if dist > sc { px } else { 1e9 }, n));
        }
        want.sort_by(|a, b| b.0.total_cmp(&a.0));
        let mut chosen: Vec<(usize, usize, f32)> = vec![];
        let mut drawn = 0;
        let mut fresh = 0;
        for &(px, n) in want.iter().take(LIVE_MAX) {
            let (key, rec) = self.insts[n].galaxy.clone().unwrap();
            if !self.cache.contains_key(&key) {
                // (sampled here, a few at a time: the rest on the next frames)
                if fresh > 80_000 {
                    self.more = true;
                    continue;
                }
                let q = crate::galaxy::points(&rec);
                fresh += q.n;
                self.cached += q.n;
                self.cache.insert(key.clone(), q);
                while self.cached > LIVE_CACHE_POINTS && self.cache.len() > 1 {
                    let k0 = self.cache.keys().find(|k| **k != key).cloned().unwrap();
                    self.cached -= self.cache.remove(&k0).map(|q| q.n).unwrap_or(0);
                }
            }
            let full = self.cache[&key].n.max(1);
            let step = (LIVE_FULL_PX / px.min(1e6)).log2().round().clamp(0.0, 5.0) as i32;
            let m = full.min(((full as f64 / 2f64.powi(step)).ceil() as usize).max(200));
            if drawn + m > LIVE_POINTS {
                break;
            }
            drawn += m;
            chosen.push((n, m, (full as f64 / m as f64).sqrt().min(2.0) as f32));
        }
        let key: String = chosen.iter().map(|(n, m, _)| format!("{n}#{m}|")).collect();
        if key == self.live_key {
            return;
        }
        self.live_key = key;
        self.live_set = chosen.iter().map(|c| c.0).collect();
        let origin = chosen.first().map(|c| self.insts[c.0].at).unwrap_or([0.0; 3]);
        let mut data: Vec<f32> = Vec::with_capacity(drawn * 8);
        for &(n, m, lift) in &chosen {
            let i = &self.insts[n];
            let q = &self.cache[&i.galaxy.as_ref().unwrap().0];
            let s = if i.size > 0.0 { i.size } else { 1.0 };
            let point_scale = s.min((LIVE_POINT_LY / 0.04) * (s / 45000.0).max(1.0));
            let (ca, sa, cb, sb) = (i.rot.0.cos(), i.rot.0.sin(), i.rot.1.cos(), i.rot.1.sin());
            for j in 0..m.min(q.n) {
                let (mut x, mut y, mut z) = (q.p[3 * j] as f64 * s, q.p[3 * j + 1] as f64 * s, q.p[3 * j + 2] as f64 * s);
                (y, z) = (y * ca - z * sa, y * sa + z * ca); // the same turn as `instantiate`: tilt about x, then turn about y
                (x, z) = (x * cb + z * sb, -x * sb + z * cb);
                let c = q.c[j];
                data.extend_from_slice(&[(x + i.at[0] - origin[0]) as f32, (y + i.at[1] - origin[1]) as f32, (z + i.at[2] - origin[2]) as f32, (q.r[j] as f64 * point_scale) as f32, ((c >> 16) & 255) as f32 / 255.0, ((c >> 8) & 255) as f32 / 255.0, (c & 255) as f32 / 255.0, q.l[j] * lift]);
            }
        }
        unsafe {
            (gl.glBindBuffer)(gl::ARRAY_BUFFER, self.live.1);
            (gl.glBufferData)(gl::ARRAY_BUFFER, (data.len() * 4) as isize, data.as_ptr() as *const c_void, gl::STREAM_DRAW);
        }
        self.live.2 = (data.len() / 8) as i32;
        self.live_origin = origin;
    }

    // ---- the point layers (the cloud's shader), screen blended
    fn draw_cloud(&self, gl: &Gl, v: &View) {
        if self.cloud.2 == 0 && self.live.2 == 0 {
            return;
        }
        let p = &self.cloud_prog;
        let hole = self.shadow(v);
        unsafe {
            (gl.glEnable)(gl::BLEND);
            (gl.glBlendFunc)(gl::ONE, gl::ONE_MINUS_SRC_COLOR); // soft saturation: a dense core stays bright, not clipped white
            (gl.glEnable)(gl::PROGRAM_POINT_SIZE);
            (gl.glUseProgram)(p.id);
            let set3 = |name: &str, x: V3| (gl.glUniform3f)(p.u[name], x[0] as f32, x[1] as f32, x[2] as f32);
            set3("uF", v.f);
            set3("uR", v.r);
            set3("uU", v.u);
            (gl.glUniform1f)(p.u["uK"], v.k as f32);
            (gl.glUniform2f)(p.u["uHalf"], v.half.0 as f32, v.half.1 as f32);
            (gl.glUniform1f)(p.u["uDpr"], v.dpr as f32);
            (gl.glUniform4f)(p.u["uHole"], hole[0], hole[1], hole[2], hole[3]);
            if self.cloud.2 > 0 {
                set3("uEye", v.eye);
                (gl.glBindVertexArray)(self.cloud.0);
                (gl.glDrawArrays)(gl::POINTS, 0, self.cloud.2);
            }
            if self.live.2 > 0 {
                set3("uEye", sub(v.eye, self.live_origin)); // (the live points are relative to their origin; the subtraction in doubles)
                (gl.glBindVertexArray)(self.live.0);
                (gl.glDrawArrays)(gl::POINTS, 0, self.live.2);
            }
        }
    }

    // ---- the glows and the stars' discs (index.html drawGlow)
    fn draw_glows(&self, gl: &Gl, v: &View, traced: &[usize]) {
        let (hw, hh) = v.half;
        let (w, h) = (hw * 2.0, hh * 2.0);
        struct Sh {
            x: f64,
            y: f64,
            depth: f64,
            r: f64,
            n: usize,
            hard: bool,
        }
        let mut shadows: Vec<Sh> = vec![];
        let mut ball: Option<Sh> = None;
        for (n, i) in self.insts.iter().enumerate() {
            let (d, _, depth) = self.rel(i.at, v);
            if depth < 1e-3 {
                continue;
            }
            let (x, y) = (hw + dot(d, v.r) / depth * v.k, hh - dot(d, v.u) / depth * v.k);
            if i.hole && i.glow > 0.0 {
                let r = HOLE_SHADOW * i.size.max(1e-300) * v.k / depth;
                if r >= 1.5 {
                    shadows.push(Sh { x, y, depth, r, n, hard: false });
                }
            } else if !i.far && !i.hole {
                let r = i.size * v.k / depth;
                if r > 2.0 && ball.as_ref().is_none_or(|b| r > b.r) {
                    ball = Some(Sh { x, y, depth, r, n, hard: true });
                }
            }
        }
        shadows.extend(ball);
        let shade = |x: f64, y: f64, depth: f64, n: usize| {
            let mut a = 1.0;
            for s in &shadows {
                if s.n == n || depth <= s.depth {
                    continue;
                }
                let d = ((x - s.x).powi(2) + (y - s.y).powi(2)).sqrt();
                if d < s.r {
                    a *= if s.hard { 0.0 } else { ((d - s.r * 0.85) / (s.r * 0.15)).clamp(0.0, 1.0) };
                }
            }
            a
        };
        let mut out: Vec<f32> = vec![];
        let mut quad = |x: f64, y: f64, rad: f64, c: [f32; 3], a: f32, mode: f32| {
            let nx = |px: f64| (px - hw) / hw;
            let ny = |py: f64| (hh - py) / hh;
            let corners = [(-1.0, -1.0), (1.0, -1.0), (1.0, 1.0), (-1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)];
            for (qx, qy) in corners {
                out.extend_from_slice(&[nx(x + qx * rad) as f32, ny(y - qy * rad) as f32, qx as f32, qy as f32, c[0], c[1], c[2], a, mode]);
            }
        };
        for (n, i) in self.insts.iter().enumerate() {
            let (d, dist, depth) = self.rel(i.at, v);
            if depth < 1e-3 {
                continue;
            }
            let x = hw + dot(d, v.r) / depth * v.k;
            let y = hh - dot(d, v.u) / depth * v.k;
            if x < -64.0 || y < -64.0 || x > w + 64.0 || y > h + 64.0 {
                continue;
            }
            // a star's own disc (its emissive ball) once it is wider than a pixel (planets and holes have their shaders)
            let ball_px = if !i.far { i.size * v.k / depth } else { 0.0 };
            if !i.far && !i.hole && i.planet.is_none() && ball_px > 0.6 {
                let a = shade(x, y, depth, n) as f32;
                if a > 0.01 {
                    quad(x, y, ball_px.max(0.8), i.ball_rgb, a * (ball_px / 1.2).min(1.0) as f32, 1.0);
                }
            }
            if i.glow <= 0.0 {
                continue;
            }
            if !i.far && dist > GLOW_RANGE {
                continue;
            }
            if i.hole && traced.contains(&n) {
                continue;
            }
            let natural = i.glow * v.k / depth;
            let fade = if natural < 2.0 { (natural / 2.0).powi(2) } else { 1.0 };
            if fade < 0.01 {
                continue;
            }
            let rad = natural.clamp(1.2, 48.0);
            let big_px = if i.far && self.live_set.contains(&n) { i.scale * v.k / depth } else { 0.0 };
            let alpha = fade
                * if natural > 20.0 { 0.55 } else { 0.9 }
                * if big_px > 30.0 { (1.0 - (big_px - 30.0) / 60.0).max(0.0) } else { 1.0 }
                * if ball_px > 3.0 { (1.0 - (ball_px - 3.0) / 12.0).max(0.0) } else { 1.0 }
                * if shadows.is_empty() { 1.0 } else { shade(x, y, depth, n) };
            if alpha < 0.01 {
                continue;
            }
            quad(x, y, rad, i.glow_rgb, alpha as f32, 0.0);
        }
        if out.is_empty() {
            return;
        }
        unsafe {
            (gl.glEnable)(gl::BLEND);
            (gl.glBlendFunc)(gl::SRC_ALPHA, gl::ONE); // ('lighter': the glows add up)
            (gl.glUseProgram)(self.glow_prog.id);
            (gl.glBindVertexArray)(self.glows.0);
            (gl.glBindBuffer)(gl::ARRAY_BUFFER, self.glows.1);
            (gl.glBufferData)(gl::ARRAY_BUFFER, (out.len() * 4) as isize, out.as_ptr() as *const c_void, gl::STREAM_DRAW);
            (gl.glDrawArrays)(gl::TRIANGLES, 0, (out.len() / 9) as i32);
        }
    }
}

/// The 4 × 4 inverse (column-major), as the engine's inv4.
fn inv4(m: &[f32; 16]) -> [f32; 16] {
    let a: Vec<f64> = m.iter().map(|x| *x as f64).collect();
    let mut o = [0f64; 16];
    o[0] = a[5] * a[10] * a[15] - a[5] * a[11] * a[14] - a[9] * a[6] * a[15] + a[9] * a[7] * a[14] + a[13] * a[6] * a[11] - a[13] * a[7] * a[10];
    o[4] = -a[4] * a[10] * a[15] + a[4] * a[11] * a[14] + a[8] * a[6] * a[15] - a[8] * a[7] * a[14] - a[12] * a[6] * a[11] + a[12] * a[7] * a[10];
    o[8] = a[4] * a[9] * a[15] - a[4] * a[11] * a[13] - a[8] * a[5] * a[15] + a[8] * a[7] * a[13] + a[12] * a[5] * a[11] - a[12] * a[7] * a[9];
    o[12] = -a[4] * a[9] * a[14] + a[4] * a[10] * a[13] + a[8] * a[5] * a[14] - a[8] * a[6] * a[13] - a[12] * a[5] * a[10] + a[12] * a[6] * a[9];
    o[1] = -a[1] * a[10] * a[15] + a[1] * a[11] * a[14] + a[9] * a[2] * a[15] - a[9] * a[3] * a[14] - a[13] * a[2] * a[11] + a[13] * a[3] * a[10];
    o[5] = a[0] * a[10] * a[15] - a[0] * a[11] * a[14] - a[8] * a[2] * a[15] + a[8] * a[3] * a[14] + a[12] * a[2] * a[11] - a[12] * a[3] * a[10];
    o[9] = -a[0] * a[9] * a[15] + a[0] * a[11] * a[13] + a[8] * a[1] * a[15] - a[8] * a[3] * a[13] - a[12] * a[1] * a[11] + a[12] * a[3] * a[9];
    o[13] = a[0] * a[9] * a[14] - a[0] * a[10] * a[13] - a[8] * a[1] * a[14] + a[8] * a[2] * a[13] + a[12] * a[1] * a[10] - a[12] * a[2] * a[9];
    o[2] = a[1] * a[6] * a[15] - a[1] * a[7] * a[14] - a[5] * a[2] * a[15] + a[5] * a[3] * a[14] + a[13] * a[2] * a[7] - a[13] * a[3] * a[6];
    o[6] = -a[0] * a[6] * a[15] + a[0] * a[7] * a[14] + a[4] * a[2] * a[15] - a[4] * a[3] * a[14] - a[12] * a[2] * a[7] + a[12] * a[3] * a[6];
    o[10] = a[0] * a[5] * a[15] - a[0] * a[7] * a[13] - a[4] * a[1] * a[15] + a[4] * a[3] * a[13] + a[12] * a[1] * a[7] - a[12] * a[3] * a[5];
    o[14] = -a[0] * a[5] * a[14] + a[0] * a[6] * a[13] + a[4] * a[1] * a[14] - a[4] * a[2] * a[13] - a[12] * a[1] * a[6] + a[12] * a[2] * a[5];
    o[3] = -a[1] * a[6] * a[11] + a[1] * a[7] * a[10] + a[5] * a[2] * a[11] - a[5] * a[3] * a[10] - a[9] * a[2] * a[7] + a[9] * a[3] * a[6];
    o[7] = a[0] * a[6] * a[11] - a[0] * a[7] * a[10] - a[4] * a[2] * a[11] + a[4] * a[3] * a[10] + a[8] * a[2] * a[7] - a[8] * a[3] * a[6];
    o[11] = -a[0] * a[5] * a[11] + a[0] * a[7] * a[9] + a[4] * a[1] * a[11] - a[4] * a[3] * a[9] - a[8] * a[1] * a[7] + a[8] * a[3] * a[5];
    o[15] = a[0] * a[5] * a[10] - a[0] * a[6] * a[9] - a[4] * a[1] * a[10] + a[4] * a[2] * a[9] + a[8] * a[1] * a[6] - a[8] * a[2] * a[5];
    let det = a[0] * o[0] + a[1] * o[4] + a[2] * o[8] + a[3] * o[12];
    let det = if det == 0.0 { 1.0 } else { det };
    o.map(|v| (v / det) as f32)
}
