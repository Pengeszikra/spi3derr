// The window's picture on the GPU (OpenGL 3.3 core): the scene as spi3derr's software renderer lights it (a light from the
// camera's upper left, flat faces, both sides, emission, see-through faces after the solid ones, the light off: only what
// glows, the fog fading into the background), the edges when the outline is on, the sky's points; over it the overlays the
// workshop drew (cursor, ticks, tools, the edit mode's points and lines) and the grid of text cells (status line, Enter
// box, help, store, palette, lists) with the glyph atlas.
//
// Each object has its own vertex buffer, made again only when the object changed (its points, faces or colours). The
// vertices are relative to the scene's middle (f32 stays exact on a map in metres).
use super::font::Font;
use super::gl::{self, Gl, GLuint};
use crate::app::App;
use crate::math::*;
use crate::scene::{hex_rgb, Material, Scene};
use crate::term::Grid;
use std::collections::HashMap;
use std::ffi::{c_void, CString};

#[repr(C)]
#[derive(Clone, Copy)]
struct Vert {
    p: [f32; 3],
    n: [f32; 3],
    /// rgb, alpha
    c: [u8; 4],
    /// emit (0..5)
    e: f32,
    m: f32,
    r: f32,
    soft: f32,
}

#[repr(C)]
#[derive(Clone, Copy)]
struct UiVert {
    p: [f32; 2],
    t: [f32; 2],
    c: [u8; 4],
}

/// What a procedural material adds to a vertex (in a buffer of its own, only for the objects that have one): kind, seed (a
/// volume: where its voxels are in the texture), scale, amount; the distances to the triangle's edges and their sharpness (a
/// volume: its block's first cell and its size in cells).
#[repr(C)]
#[derive(Clone, Copy)]
struct ProcVert {
    p: [f32; 4],
    ed: [f32; 3],
    es: [f32; 3],
}
const NO_PROC: ProcVert = ProcVert { p: [0.0; 4], ed: [0.0; 3], es: [0.0; 3] };

/// An object's vertices as object_verts makes them.
struct ObjVerts {
    v: Vec<Vert>,
    solid: i32,
    clear: i32,
    lines: i32,
    /// as long as v when a material of it is procedural, else empty
    procs: Vec<ProcVert>,
    /// the clouds and crowns: their voxels and which vertices show them
    blocks: Vec<(crate::proc::Block, Vec<u32>)>,
}

struct ObjGpu {
    vao: GLuint,
    vbo: GLuint,
    pvbo: GLuint,
    procs: Vec<ProcVert>,
    blocks: Vec<(crate::proc::Block, Vec<u32>)>,
    solid: i32,
    clear: i32,
    lines: i32,
    sig: u64,
    center: V3,
}

pub(crate) struct Prog {
    pub id: GLuint,
    pub u: HashMap<&'static str, i32>,
}

pub struct Renderer {
    gl: Gl,
    scene_prog: Prog,
    ui_prog: Prog,
    objs: Vec<ObjGpu>,
    origin: V3,
    pal_sig: u64,
    scene_name: String,
    ui_vao: GLuint,
    ui_vbo: GLuint,
    atlas: GLuint,
    atlas_size: (usize, usize),
    overlay_tex: GLuint,
    font: Font,
    pub info: String,
    /// the star maps' layers (planets, black holes, the cloud and the galaxies, the glows)
    sky_gpu: super::sky::SkyGpu,
    /// device pixels per point (the sky layers count in points, as Spider Paint's CSS pixels)
    pub dpr: f64,
    /// the glow lights (relative to the origin): made again when the scene or what is hidden changed
    lights: Vec<[f32; 7]>,
    lights_key: Option<(u64, Vec<bool>)>,
    geo_gen: u64,
    /// the edit mode's selected faces (orange, over the object): their own small buffer, made each frame they show
    sel_vao: GLuint,
    sel_vbo: GLuint,
    /// the voxels of the clouds and crowns, one block after the other along z
    vol_tex: GLuint,
}

const SCENE_VS: &str = r#"#version 330 core
layout(location = 0) in vec3 aP;
layout(location = 1) in vec3 aN;
layout(location = 2) in vec4 aC;
layout(location = 3) in float aE;
layout(location = 4) in float aM;
layout(location = 5) in float aR;
layout(location = 6) in float aS;
// (only what has a procedural material brings these; else they are 0)
layout(location = 7) in vec4 aP4; layout(location = 8) in vec3 aEd; layout(location = 9) in vec3 aEs;
uniform mat4 uMVP;
out vec3 vN; out vec3 vC; out vec3 vW; out vec4 vM; out float vS; out vec4 vP; out vec3 vEd; out vec3 vEs;
void main() {
  gl_Position = uMVP * vec4(aP, 1.0);
  vN = aN; vC = aC.rgb; vW = aP; vM = vec4(aM, aR, aC.a, aE); vS = aS;
  vP = aP4; vEd = aEd; vEs = aEs;
}
"#;

// 3Draft's WebGL2 fragment shader (engine gl.ts GL_FRAG, the plain look: Spider Paint's default, no tone mapping), as it is:
// the hemisphere light, the studio rig (key, fill, rim), the highlight, metal mirroring sky and ground, soft materials'
// scattered band, the glow lights, emission fading to flat colour, the fog by distance. uLine / uDim: spi3derr's edges and
// the edit mode's dimmed objects.
const SCENE_FS: &str = include_str!("shaders/scene.frag");

const UI_VS: &str = r#"#version 330 core
layout(location = 0) in vec2 aP;
layout(location = 1) in vec2 aT;
layout(location = 2) in vec4 aC;
uniform vec2 uScreen;
out vec2 vT; out vec4 vC;
void main() {
  gl_Position = vec4(aP.x / uScreen.x * 2.0 - 1.0, 1.0 - aP.y / uScreen.y * 2.0, 0.0, 1.0);
  vT = aT; vC = aC;
}
"#;

const UI_FS: &str = r#"#version 330 core
in vec2 vT; in vec4 vC;
uniform sampler2D uTex;
uniform int uRGBA;
out vec4 o;
void main() {
  if (uRGBA == 1) { o = texture(uTex, vT); }
  else { o = vec4(vC.rgb, vC.a * texture(uTex, vT).r); }
}
"#;

fn fnv(h: &mut u64, x: u64) {
    *h ^= x;
    *h = h.wrapping_mul(0x100_0000_01b3);
}

fn obj_sig(o: &crate::scene::Object) -> u64 {
    let mut h = 0xcbf2_9ce4_8422_2325u64;
    // (what the materials make of it: walls, rods, smooth surfaces; else its own mesh)
    let m = o.shown();
    fnv(&mut h, m.positions.len() as u64);
    fnv(&mut h, m.faces.len() as u64);
    for p in &m.positions {
        fnv(&mut h, p[0].to_bits() ^ p[1].to_bits().rotate_left(21) ^ p[2].to_bits().rotate_left(42));
    }
    for f in &m.faces {
        fnv(&mut h, f.v.len() as u64 ^ f.mat.as_ref().map(|s| s.as_ptr() as u64).unwrap_or(1) ^ f.color.as_ref().map(|s| s.as_ptr() as u64 + s.len() as u64).unwrap_or(2).rotate_left(17));
    }
    fnv(&mut h, (o.emit_k * 1000.0) as u64);
    h
}

fn pal_sig(s: &Scene) -> u64 {
    let mut h = 0xcbf2_9ce4_8422_2325u64;
    for m in &s.palette {
        for b in m.name.bytes().chain(m.color.bytes()) {
            fnv(&mut h, b as u64);
        }
        fnv(&mut h, (m.alpha * 1000.0) as u64 ^ ((m.emit * 1000.0) as u64) << 20);
        if let Some(p) = m.proc() {
            for x in [p.kind as u64, p.seed as u64, p.scale.to_bits(), p.amount.to_bits(), p.edge.to_bits(), m.metal.to_bits(), m.rough.to_bits()] {
                fnv(&mut h, x);
            }
        }
    }
    h
}

fn mat4_mul(a: &[f32; 16], b: &[f32; 16]) -> [f32; 16] {
    let mut r = [0f32; 16];
    for c in 0..4 {
        for row in 0..4 {
            r[c * 4 + row] = (0..4).map(|k| a[k * 4 + row] * b[c * 4 + k]).sum();
        }
    }
    r
}

impl Renderer {
    pub fn new(gl: Gl) -> Result<Renderer, String> {
        let scene_prog = program(&gl, SCENE_VS, SCENE_FS, &["uMVP", "uLight", "uSky", "uGround", "uEye", "uMat", "uFx", "uFill", "uRim", "uFog", "uLP", "uLC", "uLN", "uLine", "uDim", "uOrg", "uVol"])?;
        let ui_prog = program(&gl, UI_VS, UI_FS, &["uScreen", "uTex", "uRGBA"])?;
        let font = Font::load();
        let sky_gpu = super::sky::SkyGpu::new(&gl)?;
        let info = format!("{} · {}", gl.string(gl::RENDERER), gl.string(gl::VERSION));
        let mut r = Renderer {
            gl,
            scene_prog,
            ui_prog,
            objs: vec![],
            origin: [0.0; 3],
            pal_sig: 0,
            scene_name: String::new(),
            ui_vao: 0,
            ui_vbo: 0,
            atlas: 0,
            atlas_size: (0, 0),
            overlay_tex: 0,
            font,
            info,
            sky_gpu,
            dpr: 1.0,
            lights: vec![],
            lights_key: None,
            geo_gen: 0,
            sel_vao: 0,
            sel_vbo: 0,
            vol_tex: 0,
        };
        unsafe {
            let g = &r.gl;
            (g.glGenVertexArrays)(1, &mut r.ui_vao);
            (g.glGenBuffers)(1, &mut r.ui_vbo);
            (g.glBindVertexArray)(r.ui_vao);
            (g.glBindBuffer)(gl::ARRAY_BUFFER, r.ui_vbo);
            let st = std::mem::size_of::<UiVert>() as i32;
            (g.glVertexAttribPointer)(0, 2, gl::FLOAT, gl::FALSE, st, std::ptr::null());
            (g.glVertexAttribPointer)(1, 2, gl::FLOAT, gl::FALSE, st, 8 as *const c_void);
            (g.glVertexAttribPointer)(2, 4, gl::UNSIGNED_BYTE, gl::TRUE, st, 16 as *const c_void);
            for i in 0..3 {
                (g.glEnableVertexAttribArray)(i);
            }
            (g.glGenTextures)(1, &mut r.atlas);
            (g.glBindTexture)(gl::TEXTURE_2D, r.atlas);
            (g.glPixelStorei)(gl::UNPACK_ALIGNMENT, 1);
            let (aw, ah) = (r.font.cols * r.font.cw, r.font.rows * r.font.ch);
            r.atlas_size = (aw, ah);
            (g.glTexImage2D)(gl::TEXTURE_2D, 0, gl::R8, aw as i32, ah as i32, 0, gl::RED, gl::UNSIGNED_BYTE, r.font.pixels.as_ptr() as *const c_void);
            (g.glTexParameteri)(gl::TEXTURE_2D, gl::TEXTURE_MIN_FILTER, gl::LINEAR);
            (g.glTexParameteri)(gl::TEXTURE_2D, gl::TEXTURE_MAG_FILTER, gl::LINEAR);
            (g.glTexParameteri)(gl::TEXTURE_2D, gl::TEXTURE_WRAP_S, gl::CLAMP_TO_EDGE);
            (g.glTexParameteri)(gl::TEXTURE_2D, gl::TEXTURE_WRAP_T, gl::CLAMP_TO_EDGE);
            (g.glGenTextures)(1, &mut r.vol_tex);
            (g.glActiveTexture)(gl::TEXTURE1);
            (g.glBindTexture)(gl::TEXTURE_3D, r.vol_tex);
            (g.glTexParameteri)(gl::TEXTURE_3D, gl::TEXTURE_MIN_FILTER, gl::NEAREST);
            (g.glTexParameteri)(gl::TEXTURE_3D, gl::TEXTURE_MAG_FILTER, gl::NEAREST);
            (g.glTexImage3D)(gl::TEXTURE_3D, 0, gl::RGBA8, 1, 1, 1, 0, gl::RGBA, gl::UNSIGNED_BYTE, [0u8; 4].as_ptr() as *const c_void);
            (g.glActiveTexture)(gl::TEXTURE0);
            (g.glGenTextures)(1, &mut r.overlay_tex);
            (g.glBindTexture)(gl::TEXTURE_2D, r.overlay_tex);
            // (linear: a layer finer than the window does not drop the thin lines of the edit mode when it is scaled down)
            (g.glTexParameteri)(gl::TEXTURE_2D, gl::TEXTURE_MIN_FILTER, gl::LINEAR);
            (g.glTexParameteri)(gl::TEXTURE_2D, gl::TEXTURE_MAG_FILTER, gl::NEAREST);
            (g.glTexParameteri)(gl::TEXTURE_2D, gl::TEXTURE_WRAP_S, gl::CLAMP_TO_EDGE);
            (g.glTexParameteri)(gl::TEXTURE_2D, gl::TEXTURE_WRAP_T, gl::CLAMP_TO_EDGE);
        }
        Ok(r)
    }

    /// The scene's buffers up to date: a new scene starts again, a changed object is made again.
    pub fn sync(&mut self, s: &Scene) {
        let ps = pal_sig(s);
        let fresh = s.name != self.scene_name || ps != self.pal_sig || s.objects.len() < self.objs.len() / 2;
        if fresh {
            self.geo_gen += 1;
            self.scene_name = s.name.clone();
            self.pal_sig = ps;
            let b = s.bounds();
            self.origin = if b.radius.is_finite() && b.min[0].is_finite() { b.center } else { [0.0; 3] };
            for o in self.objs.drain(..) {
                unsafe {
                    (self.gl.glDeleteBuffers)(1, &o.pvbo);
                    (self.gl.glDeleteBuffers)(1, &o.vbo);
                    (self.gl.glDeleteVertexArrays)(1, &o.vao);
                }
            }
        }
        let mut volumes = fresh;
        let pal = s.palette_map();
        while self.objs.len() > s.objects.len() {
            let o = self.objs.pop().unwrap();
            volumes |= !o.blocks.is_empty();
            unsafe {
                (self.gl.glDeleteBuffers)(1, &o.pvbo);
                (self.gl.glDeleteBuffers)(1, &o.vbo);
                (self.gl.glDeleteVertexArrays)(1, &o.vao);
            }
        }
        for (i, o) in s.objects.iter().enumerate() {
            let sig = obj_sig(o);
            if self.objs.get(i).is_some_and(|g| g.sig == sig) {
                continue;
            }
            let verts = self.object_verts(o, &pal);
            if i >= self.objs.len() {
                let mut g = ObjGpu { vao: 0, vbo: 0, pvbo: 0, procs: vec![], blocks: vec![], solid: 0, clear: 0, lines: 0, sig: 0, center: [0.0; 3] };
                unsafe {
                    (self.gl.glGenVertexArrays)(1, &mut g.vao);
                    (self.gl.glGenBuffers)(1, &mut g.vbo);
                    (self.gl.glBindVertexArray)(g.vao);
                    (self.gl.glBindBuffer)(gl::ARRAY_BUFFER, g.vbo);
                    vert_layout(&self.gl);
                }
                self.objs.push(g);
            }
            self.geo_gen += 1;
            let g = &mut self.objs[i];
            g.sig = sig;
            g.solid = verts.solid;
            g.clear = verts.clear;
            g.lines = verts.lines;
            volumes |= !g.blocks.is_empty() || !verts.blocks.is_empty();
            g.blocks = verts.blocks;
            let had = !g.procs.is_empty();
            g.procs = verts.procs;
            g.center = o.shown().bounds().center;
            unsafe {
                (self.gl.glBindBuffer)(gl::ARRAY_BUFFER, g.vbo);
                (self.gl.glBufferData)(gl::ARRAY_BUFFER, (verts.v.len() * std::mem::size_of::<Vert>()) as isize, verts.v.as_ptr() as *const c_void, gl::STATIC_DRAW);
                if had || !g.procs.is_empty() {
                    proc_upload(&self.gl, g);
                }
            }
        }
        if volumes {
            self.volumes();
        }
    }

    /// The voxels of every cloud and crown into the one 3D texture, and where each lies in it into their vertices.
    fn volumes(&mut self) {
        let max_depth = 2048;
        let (mut w, mut h, mut d) = (1usize, 1usize, 0usize);
        for (b, _) in self.objs.iter().flat_map(|o| &o.blocks) {
            w = w.max(b.dims[0] as usize);
            h = h.max(b.dims[1] as usize);
        }
        let mut data: Vec<u8> = vec![];
        for g in self.objs.iter_mut().filter(|g| !g.blocks.is_empty()) {
            for (b, at) in &g.blocks {
                let [bw, bh, bd] = b.dims.map(|v| v as usize);
                let room = d + bd <= max_depth;
                for &i in at {
                    let v = &mut g.procs[i as usize];
                    v.p[1] = d as f32;
                    v.ed = b.origin.map(|x| x as f32);
                    // (no room: the mass's own surface)
                    v.es = if room { b.dims.map(|x| x as f32) } else { [0.0; 3] };
                }
                if !room {
                    continue;
                }
                data.resize((d + bd) * w * h * 4, 0);
                for z in 0..bd {
                    for y in 0..bh {
                        let (from, to) = ((z * bh + y) * bw * 4, (((d + z) * h + y) * w) * 4);
                        data[to..to + bw * 4].copy_from_slice(&b.data[from..from + bw * 4]);
                    }
                }
                d += bd;
            }
            unsafe { proc_upload(&self.gl, g) };
        }
        if d == 0 {
            return;
        }
        let gl = &self.gl;
        unsafe {
            (gl.glActiveTexture)(gl::TEXTURE1);
            (gl.glBindTexture)(gl::TEXTURE_3D, self.vol_tex);
            (gl.glPixelStorei)(gl::UNPACK_ALIGNMENT, 1);
            (gl.glTexImage3D)(gl::TEXTURE_3D, 0, gl::RGBA8, w as i32, h as i32, d as i32, 0, gl::RGBA, gl::UNSIGNED_BYTE, data.as_ptr() as *const c_void);
            (gl.glActiveTexture)(gl::TEXTURE0);
        }
    }

    /// An object's triangles (solid, then see-through) and its edges, one run after the other. The normals as Spider Paint's
    /// (its SMOOTH switch, on by default): at each corner the faces meeting there within 40° (less for a hard material:
    /// soft) are averaged by their area, so curved surfaces shade smoothly and edges stay sharp.
    fn object_verts(&self, o: &crate::scene::Object, pal: &HashMap<String, Material>) -> ObjVerts {
        let m = o.shown();
        let (mut solid, mut clear, mut lines) = (vec![], vec![], vec![]);
        let rel = |p: V3| [(p[0] - self.origin[0]) as f32, (p[1] - self.origin[1]) as f32, (p[2] - self.origin[2]) as f32];
        struct Surf {
            c: [u8; 4],
            e: f32,
            m: f32,
            r: f32,
            soft: f32,
            proc: Option<crate::proc::Proc>,
        }
        let mut cache: HashMap<(Option<&str>, Option<&str>), usize> = HashMap::new();
        let mut surfs: Vec<Surf> = vec![];
        let ok = |f: &crate::mesh::Face| f.v.len() >= 3 && f.v.iter().all(|&i| (i as usize) < m.positions.len());
        let face_surf: Vec<usize> = m
            .faces
            .iter()
            .map(|f| {
                *cache.entry((f.mat.as_deref(), f.color.as_deref())).or_insert_with(|| {
                    let s = match f.mat.as_ref().and_then(|n| pal.get(n)) {
                        Some(mt) => Surf { proc: mt.proc(), c: rgba(mt.rgb(), if mt.proc().is_some_and(|p| p.kind == crate::proc::CLOUD) { mt.alpha.min(0.99) } else { mt.alpha }), e: (mt.emit.clamp(0.0, 5.0) * o.emit_k) as f32, m: mt.metal.clamp(0.0, 1.0) as f32, r: mt.rough.clamp(0.0, 1.0) as f32, soft: mt.soft.clamp(0.0, 1.0) as f32 },
                        None => Surf { proc: None, c: rgba(hex_rgb(f.color.as_deref().unwrap_or("#c8c8c8")), 1.0), e: 0.0, m: 0.0, r: 0.7, soft: 0.0 },
                    };
                    surfs.push(s);
                    surfs.len() - 1
                })
            })
            .collect();
        // the faces' area normals, and which faces meet at each point (points that lie together count as one)
        let area: Vec<V3> = m.faces.iter().map(|f| if ok(f) { newell_area(&f.v.iter().map(|&i| m.positions[i as usize]).collect::<Vec<_>>()) } else { [0.0, 1.0, 0.0] }).collect();
        let unit: Vec<V3> = area.iter().map(|n| if len(*n) > 0.0 { norm(*n) } else { [0.0, 1.0, 0.0] }).collect();
        let q = (m.bounds().radius.max(1e-9)) * 1e-6;
        let key = |p: V3| ((p[0] / q).round() as i64, (p[1] / q).round() as i64, (p[2] / q).round() as i64);
        let mut at: HashMap<(i64, i64, i64), Vec<u32>> = HashMap::with_capacity(m.positions.len());
        for (i, f) in m.faces.iter().enumerate() {
            if !ok(f) {
                continue;
            }
            for &k in &f.v {
                let l = at.entry(key(m.positions[k as usize])).or_default();
                if l.last() != Some(&(i as u32)) {
                    l.push(i as u32);
                }
            }
        }
        const CREASE: f64 = 40.0;
        let corner = |i: usize, p: V3| -> [f32; 3] {
            let si = surfs[face_surf[i]].soft as f64;
            let mut sum = [0.0; 3];
            for &j in at.get(&key(p)).map(|v| v.as_slice()).unwrap_or(&[]) {
                let j = j as usize;
                let sj = surfs[face_surf[j]].soft as f64;
                // (the harder material rules: soft 0 keeps every edge hard, from 0.5 up the whole crease angle is allowed)
                if i != j && si.min(sj) <= 0.0 {
                    continue;
                }
                let k = 1.0f64.min(2.0 * si.min(sj));
                if dot(unit[i], unit[j]) < (CREASE * k).to_radians().cos() - 1e-12 {
                    continue;
                }
                sum = add(sum, area[j]);
            }
            let n = if len(sum) > 0.0 { norm(sum) } else { unit[i] };
            [n[0] as f32, n[1] as f32, n[2] as f32]
        };
        // the procedural materials: the shape for those that read it, the parts for those that fill the volume
        let has = surfs.iter().any(|s| s.proc.is_some());
        let sharp = if surfs.iter().any(|s| s.proc.is_some_and(|p| p.edges())) { crate::proc::sharpness(m) } else { vec![] };
        let part = if surfs.iter().any(|s| s.proc.is_some_and(|p| p.volume())) { crate::proc::parts(m, |i| surfs[face_surf[i]].proc.is_some_and(|p| p.volume())) } else { vec![] };
        let (mut solid_p, mut clear_p): (Vec<ProcVert>, Vec<ProcVert>) = (vec![], vec![]);
        // (part, surface) -> its triangles and their first vertices (in the solid run or the see-through one)
        let mut vols: std::collections::BTreeMap<(usize, usize), (Vec<[V3; 3]>, Vec<(bool, u32)>)> = Default::default();
        let mut edge_seen: std::collections::HashSet<(u32, u32)> = std::collections::HashSet::new();
        let edges_too = m.faces.len() <= 300_000; // (3Draft: a bigger mesh has no edge lines)
        for (fi, f) in m.faces.iter().enumerate() {
            if !ok(f) {
                continue;
            }
            let su = &surfs[face_surf[fi]];
            let pts: Vec<V3> = f.v.iter().map(|&i| m.positions[i as usize]).collect();
            let ns: Vec<[f32; 3]> = pts.iter().map(|p| corner(fi, *p)).collect();
            let out = if su.c[3] < 255 { &mut clear } else { &mut solid };
            for k in 1..pts.len() - 1 {
                if has {
                    let see = su.c[3] < 255;
                    let pv = if see { &mut clear_p } else { &mut solid_p };
                    if let Some(pr) = su.proc {
                        let p = [pr.kind as f32, pr.seed as f32, pr.scale as f32, pr.amount as f32];
                        if pr.volume() {
                            let v = vols.entry((part[fi], face_surf[fi])).or_default();
                            v.0.push([pts[0], pts[k], pts[k + 1]]);
                            v.1.push((see, pv.len() as u32));
                            pv.extend([ProcVert { p, ..NO_PROC }; 3]);
                        } else if pr.edges() {
                            let e = crate::proc::triangle_edges(&pts, [0, k, k + 1], &sharp[fi], pr.edge);
                            pv.extend(e.map(|e| ProcVert { p, ed: [e[0], e[1], e[2]], es: [e[3], e[4], e[5]] }));
                        } else {
                            pv.extend([ProcVert { p, ..NO_PROC }; 3]);
                        }
                    } else {
                        pv.extend([NO_PROC; 3]);
                    }
                }
                for c in [0, k, k + 1] {
                    out.push(Vert { p: rel(pts[c]), n: ns[c], c: su.c, e: su.e, m: su.m, r: su.r, soft: su.soft });
                }
            }
            // each edge once (3Draft buildEdges): its lines are see-through, so twice would be darker
            for k in 0..if edges_too { f.v.len() } else { 0 } {
                let (ia, ib) = (f.v[k], f.v[(k + 1) % f.v.len()]);
                if !edge_seen.insert(if ia < ib { (ia, ib) } else { (ib, ia) }) {
                    continue;
                }
                for p in [m.positions[ia as usize], m.positions[ib as usize]] {
                    lines.push(Vert { p: rel(p), n: ns[0], c: [0, 0, 0, 255], e: 0.0, m: 0.0, r: 0.7, soft: 0.0 });
                }
            }
        }
        let (ns, nc, nl) = (solid.len() as i32, clear.len() as i32, lines.len() as i32);
        solid.extend(clear);
        solid.extend(lines);
        let mut procs = solid_p;
        procs.extend(clear_p);
        if has {
            procs.resize(solid.len(), NO_PROC);
        }
        let blocks = vols
            .into_iter()
            .map(|((_, s), (tris, at))| {
                let at = at.into_iter().map(|(see, i)| if see { i + ns as u32 } else { i }).flat_map(|i| [i, i + 1, i + 2]).collect();
                (crate::proc::bake(&surfs[s].proc.unwrap(), &tris), at)
            })
            .collect();
        ObjVerts { v: solid, solid: ns, clear: nc, lines: nl, procs, blocks }
    }

    /// One frame: the picture (in `app.pic_rect`, in cells), the overlays, the text. `cell`: a cell's size in pixels.
    pub fn draw(&mut self, app: &App, g: &Grid, size: (usize, usize), cell: (f64, f64)) {
        let (w, h) = size;
        let gl = &self.gl;
        unsafe {
            (gl.glViewport)(0, 0, w as i32, h as i32);
            let bg = crate::render::GROUND;
            (gl.glClearColor)(bg[0] as f32 / 255.0, bg[1] as f32 / 255.0, bg[2] as f32 / 255.0, 1.0);
            (gl.glClear)(gl::COLOR_BUFFER_BIT | gl::DEPTH_BUFFER_BIT);
        }
        // the picture: the box the app laid it in (full height; the status line and the bottom line are drawn over it)
        let (rx, ry, rw, rh) = app.pic_rect;
        let (x0, y0, x1, y1) = (rx.min(g.w), ry.min(g.h), (rx + rw).min(g.w), (ry + rh).min(g.h));
        if x0 < x1 {
            let (px0, py0) = ((x0 as f64 * cell.0).round() as i32, (y0 as f64 * cell.1).round() as i32);
            // the picture reaches the window's edge when its cells do (no strip left over)
            let px1 = if x1 == g.w { w as i32 } else { (x1 as f64 * cell.0).round() as i32 };
            let py1 = if y1 == g.h { h as i32 } else { (y1 as f64 * cell.1).round() as i32 };
            self.picture(app, (px0, py0, px1 - px0, py1 - py0), h as i32);
            if let Some(o) = &app.overlay {
                // (the layer covers the picture's cells; only the box drawn in comes)
                let (lw, lh) = ((x1 - x0) as f32 * cell.0 as f32, (y1 - y0) as f32 * cell.1 as f32);
                let (sx, sy) = (lw / o.w.max(1) as f32, lh / o.h.max(1) as f32);
                if o.sw > 0 && o.sh > 0 {
                    self.overlay(o.sw, o.sh, &o.rgba, (px0 as f32 + o.x as f32 * sx, py0 as f32 + o.y as f32 * sy, o.sw as f32 * sx, o.sh as f32 * sy), (w, h));
                }
            }
        }
        self.text(g, size, cell);
    }

    fn picture(&mut self, app: &App, rect: (i32, i32, i32, i32), win_h: i32) {
        let (x, y, w, h) = rect;
        if w <= 0 || h <= 0 {
            return;
        }
        self.sync(&app.scene);
        let gl = &self.gl;
        let look = app.look();
        // (the theme's ground as Spider Paint's: #121210)
        let back = match app.backdrop() {
            c if c == crate::render::GROUND => [18, 18, 16],
            c => c,
        };
        unsafe {
            (gl.glViewport)(x, win_h - y - h, w, h);
            (gl.glEnable)(gl::SCISSOR_TEST);
            (gl.glScissor)(x, win_h - y - h, w, h);
            (gl.glClearColor)(back[0] as f32 / 255.0, back[1] as f32 / 255.0, back[2] as f32 / 255.0, 1.0);
            (gl.glClear)(gl::COLOR_BUFFER_BIT | gl::DEPTH_BUFFER_BIT);
        }
        // the camera: as spi3derr's (the field of view across the shorter side), around the scene's middle
        let cam = &app.cam;
        let (r, u, f) = cam.basis();
        let eye = sub(cam.eye, self.origin);
        let view: [f32; 16] = [
            r[0] as f32, u[0] as f32, -f[0] as f32, 0.0,
            r[1] as f32, u[1] as f32, -f[1] as f32, 0.0,
            r[2] as f32, u[2] as f32, -f[2] as f32, 0.0,
            -dot(r, eye) as f32, -dot(u, eye) as f32, dot(f, eye) as f32, 1.0,
        ];
        let b = app.scene.bounds();
        let mut far = if b.radius.is_finite() { len(sub(b.center, cam.eye)) + b.radius * 1.5 } else { 100.0 };
        if look.fog > 0.0 {
            far = far.min(look.fog * 1.5);
        }
        // the near plane as far out as the scene allows (seen from outside, a tenth of the way to it): depth stays exact
        // enough for faces that touch (a 24-bit depth buffer, not the browser's reversed depth)
        let base = if app.car.is_some() { 0.05 } else { (app.unit * 0.005).max(1e-5) };
        let gap = if b.radius.is_finite() { len(sub(b.center, cam.eye)) - b.radius } else { 0.0 };
        let near = if app.car.is_none() && gap > 0.0 { base.max(gap * 0.1) } else { base };
        let far = far.max(near * 1000.0);
        let aspect = w as f64 / h as f64;
        let short = app.lens(w as f64, h as f64);
        let fovy = if w >= h { short } else { 2.0 * ((short / 2.0).tan() / aspect).atan() };
        let t = 1.0 / (fovy / 2.0).tan();
        let proj: [f32; 16] = [
            (t / aspect) as f32, 0.0, 0.0, 0.0,
            0.0, t as f32, 0.0, 0.0,
            0.0, 0.0, ((far + near) / (near - far)) as f32, -1.0,
            0.0, 0.0, (2.0 * far * near / (near - far)) as f32, 0.0,
        ];
        let mvp = mat4_mul(&proj, &view);
        if look.glow {
            let key = (self.geo_gen, look.hidden.clone());
            if self.lights_key.as_ref() != Some(&key) {
                let pal = app.scene.palette_map();
                let o = self.origin;
                self.lights = crate::render::glow_lights(&app.scene, &pal, &look)
                    .iter()
                    .map(|l| [(l.at[0] - o[0]) as f32, (l.at[1] - o[1]) as f32, (l.at[2] - o[2]) as f32, l.reach as f32, l.rgb[0] as f32, l.rgb[1] as f32, l.rgb[2] as f32])
                    .collect();
                self.lights_key = Some(key);
            }
        }
        // a star map: Spider Paint's sky layers, under the meshes
        if let Some(sky) = &app.scene.sky {
            let dpr = self.dpr.max(0.5);
            let view_rot: [f32; 16] = [
                r[0] as f32, u[0] as f32, -f[0] as f32, 0.0,
                r[1] as f32, u[1] as f32, -f[1] as f32, 0.0,
                r[2] as f32, u[2] as f32, -f[2] as f32, 0.0,
                0.0, 0.0, 0.0, 1.0,
            ];
            let v = super::sky::View {
                eye: cam.eye,
                f,
                r,
                u,
                k: (h as f64 / dpr / 2.0) / (fovy / 2.0).tan(),
                half: (w as f64 / dpr / 2.0, h as f64 / dpr / 2.0),
                dpr,
                vp: (x, win_h - y - h, w, h),
                vp_rot: mat4_mul(&proj, &view_rot),
            };
            self.sky_gpu.draw(&self.gl, &sky.raw, &app.scene.name, &v);
        }
        let n_lights = if look.glow { self.lights.len().min(16) } else { 0 };
        let glow_p: Vec<f32> = self.lights.iter().take(16).flat_map(|l| [l[0], l[1], l[2], l[3]]).collect();
        let glow_c: Vec<f32> = self.lights.iter().take(16).flat_map(|l| [l[4], l[5], l[6], 0.0]).collect();
        let gl = &self.gl;
        unsafe {
            let p = &self.scene_prog;
            (gl.glUseProgram)(p.id);
            (gl.glUniformMatrix4fv)(p.u["uMVP"], 1, gl::FALSE, mvp.as_ptr());
            // Spider Paint's light: the studio rig placed by the camera (key upper left in front, fill from the right, rim from
            // behind and above), the hemisphere of sky and ground, its material numbers (engine defaultLight / defaultMaterial)
            let rig = |a: f64, b: f64, c: f64| norm(add(add(mul(f, -a), mul(r, b)), mul(u, c)));
            let (key, fill, rim) = (rig(0.7, -0.5, 0.6), rig(0.6, 0.8, 0.1), rig(-0.8, 0.3, 0.5));
            (gl.glUniform4f)(p.u["uLight"], key[0] as f32, key[1] as f32, key[2] as f32, look.unlit as i32 as f32);
            (gl.glUniform4f)(p.u["uSky"], 1.0, 0.97, 0.92, 0.0);
            (gl.glUniform4f)(p.u["uGround"], 0.42, 0.38, 0.36, 0.0);
            (gl.glUniform4f)(p.u["uEye"], eye[0] as f32, eye[1] as f32, eye[2] as f32, 0.0);
            (gl.glUniform4f)(p.u["uMat"], 0.62, 0.78, 0.2, 30.0);
            (gl.glUniform4f)(p.u["uFx"], 0.0, 1.0, 0.0, 1.0);
            (gl.glUniform4f)(p.u["uFill"], fill[0] as f32, fill[1] as f32, fill[2] as f32, 0.4);
            (gl.glUniform4f)(p.u["uRim"], rim[0] as f32, rim[1] as f32, rim[2] as f32, 1.0);
            (gl.glUniform1i)(p.u["uLine"], 0);
            (gl.glUniform1i)(p.u["uDim"], 0);
            (gl.glUniform1i)(p.u["uVol"], 1);
            (gl.glUniform3f)(p.u["uOrg"], self.origin[0] as f32, self.origin[1] as f32, self.origin[2] as f32);
            (gl.glActiveTexture)(gl::TEXTURE1);
            (gl.glBindTexture)(gl::TEXTURE_3D, self.vol_tex);
            (gl.glActiveTexture)(gl::TEXTURE0);
            let fr = if look.fog_rgb == crate::render::GROUND { [18, 18, 16] } else { look.fog_rgb };
            (gl.glUniform4f)(p.u["uFog"], fr[0] as f32 / 255.0, fr[1] as f32 / 255.0, fr[2] as f32 / 255.0, look.fog as f32);
            (gl.glUniform1f)(p.u["uLN"], n_lights as f32);
            if n_lights > 0 {
                (gl.glUniform4fv)(p.u["uLP"], n_lights as i32, glow_p.as_ptr());
                (gl.glUniform4fv)(p.u["uLC"], n_lights as i32, glow_c.as_ptr());
            }
            (gl.glEnable)(gl::MULTISAMPLE);
            (gl.glEnable)(gl::DEPTH_TEST);
            (gl.glDepthFunc)(gl::LEQUAL);
            (gl.glDepthMask)(gl::TRUE);
            (gl.glDisable)(gl::BLEND);
            if look.outline {
                (gl.glEnable)(gl::POLYGON_OFFSET_FILL);
                (gl.glPolygonOffset)(1.0, 1.0);
            }
            let hidden = |i: usize| look.hidden.get(i).copied().unwrap_or(false);
            let fog_cut = if look.fog > 0.0 { look.fog * 1.2 } else { f64::INFINITY };
            let seen = |o: &ObjGpu, i: usize| !hidden(i) && len(sub(o.center, cam.eye)) - app.scene.objects.get(i).map(|x| x.shown().bounds().radius).unwrap_or(0.0) <= fog_cut;
            for (i, o) in self.objs.iter().enumerate() {
                if o.solid == 0 || !seen(o, i) {
                    continue;
                }
                (gl.glUniform1i)(p.u["uDim"], look.active.is_some_and(|a| a != i) as i32);
                (gl.glBindVertexArray)(o.vao);
                (gl.glDrawArrays)(gl::TRIANGLES, 0, o.solid);
            }
            (gl.glDisable)(gl::POLYGON_OFFSET_FILL);
            // the edit mode's selected faces: orange, drawn again just in front of the object (as spi3derr's picture tints them)
            if let (Some(a), false) = (look.active, look.faces.is_empty()) {
                if let Some(o) = app.scene.objects.get(a).filter(|_| !hidden(a)) {
                    let m = &o.mesh;
                    let rel = |p: V3| [(p[0] - self.origin[0]) as f32, (p[1] - self.origin[1]) as f32, (p[2] - self.origin[2]) as f32];
                    let mut v: Vec<Vert> = vec![];
                    for &fi in &look.faces {
                        let Some(f) = m.faces.get(fi) else { continue };
                        if f.v.len() < 3 || f.v.iter().any(|&i| i as usize >= m.positions.len()) {
                            continue;
                        }
                        let pts: Vec<V3> = f.v.iter().map(|&i| m.positions[i as usize]).collect();
                        let n = norm(newell_area(&pts));
                        let n = [n[0] as f32, n[1] as f32, n[2] as f32];
                        let vert = |p: V3| Vert { p: rel(p), n, c: [235, 140, 50, 255], e: 0.35, m: 0.0, r: 0.7, soft: 0.0 };
                        for k in 1..pts.len() - 1 {
                            v.push(vert(pts[0]));
                            v.push(vert(pts[k]));
                            v.push(vert(pts[k + 1]));
                        }
                    }
                    if !v.is_empty() {
                        if self.sel_vao == 0 {
                            (gl.glGenVertexArrays)(1, &mut self.sel_vao);
                            (gl.glGenBuffers)(1, &mut self.sel_vbo);
                            (gl.glBindVertexArray)(self.sel_vao);
                            (gl.glBindBuffer)(gl::ARRAY_BUFFER, self.sel_vbo);
                            vert_layout(gl);
                        }
                        (gl.glBindVertexArray)(self.sel_vao);
                        (gl.glBindBuffer)(gl::ARRAY_BUFFER, self.sel_vbo);
                        (gl.glBufferData)(gl::ARRAY_BUFFER, (v.len() * std::mem::size_of::<Vert>()) as isize, v.as_ptr() as *const c_void, gl::STREAM_DRAW);
                        (gl.glUniform1i)(p.u["uDim"], 0);
                        (gl.glEnable)(gl::POLYGON_OFFSET_FILL);
                        (gl.glPolygonOffset)(-1.0, -2.0);
                        (gl.glDrawArrays)(gl::TRIANGLES, 0, v.len() as i32);
                        (gl.glDisable)(gl::POLYGON_OFFSET_FILL);
                    }
                }
            }
            if look.outline {
                (gl.glUniform1i)(p.u["uLine"], 1);
                (gl.glEnable)(gl::BLEND);
                (gl.glBlendFunc)(gl::SRC_ALPHA, gl::ONE_MINUS_SRC_ALPHA);
                for (i, o) in self.objs.iter().enumerate() {
                    if o.lines == 0 || !seen(o, i) {
                        continue;
                    }
                    (gl.glBindVertexArray)(o.vao);
                    (gl.glDrawArrays)(gl::LINES, o.solid + o.clear, o.lines);
                }
                (gl.glUniform1i)(p.u["uLine"], 0);
                (gl.glDisable)(gl::BLEND);
            }
            // the see-through faces: the far objects first, blended, without writing depth
            let mut order: Vec<(f64, usize)> = self.objs.iter().enumerate().filter(|(i, o)| o.clear > 0 && seen(o, *i)).map(|(i, o)| (len(sub(o.center, cam.eye)), i)).collect();
            if !order.is_empty() {
                order.sort_by(|a, b| b.0.total_cmp(&a.0));
                (gl.glEnable)(gl::BLEND);
                (gl.glBlendFunc)(gl::SRC_ALPHA, gl::ONE_MINUS_SRC_ALPHA);
                (gl.glDepthMask)(gl::FALSE);
                for (_, i) in order {
                    let o = &self.objs[i];
                    (gl.glUniform1i)(p.u["uDim"], look.active.is_some_and(|a| a != i) as i32);
                    (gl.glBindVertexArray)(o.vao);
                    (gl.glDrawArrays)(gl::TRIANGLES, o.solid, o.clear);
                }
                (gl.glDepthMask)(gl::TRUE);
            }
            (gl.glDisable)(gl::SCISSOR_TEST);
            (gl.glDisable)(gl::DEPTH_TEST);
        }
    }

    fn overlay(&mut self, ow: usize, oh: usize, rgba: &[u8], r: (f32, f32, f32, f32), size: (usize, usize)) {
        if !rgba.chunks(4).any(|p| p[3] != 0) {
            return;
        }
        let gl = &self.gl;
        unsafe {
            (gl.glActiveTexture)(gl::TEXTURE0);
            (gl.glBindTexture)(gl::TEXTURE_2D, self.overlay_tex);
            (gl.glPixelStorei)(gl::UNPACK_ALIGNMENT, 1);
            (gl.glTexImage2D)(gl::TEXTURE_2D, 0, gl::RGBA8, ow as i32, oh as i32, 0, gl::RGBA, gl::UNSIGNED_BYTE, rgba.as_ptr() as *const c_void);
        }
        let (x, y, w, h) = r;
        let c = [255; 4];
        let v = [
            UiVert { p: [x, y], t: [0.0, 0.0], c },
            UiVert { p: [x + w, y], t: [1.0, 0.0], c },
            UiVert { p: [x + w, y + h], t: [1.0, 1.0], c },
            UiVert { p: [x, y], t: [0.0, 0.0], c },
            UiVert { p: [x + w, y + h], t: [1.0, 1.0], c },
            UiVert { p: [x, y + h], t: [0.0, 1.0], c },
        ];
        self.ui_draw(&v, size, true);
    }

    fn text(&mut self, g: &Grid, size: (usize, usize), cell: (f64, f64)) {
        let f = &self.font;
        let (aw, ah) = (self.atlas_size.0 as f32, self.atlas_size.1 as f32);
        let uv = |slot: usize| {
            let (gx, gy) = ((slot % f.cols) * f.cw, (slot / f.cols) * f.ch);
            (gx as f32 / aw, gy as f32 / ah, (gx + f.cw) as f32 / aw, (gy + f.ch) as f32 / ah)
        };
        let solid = uv(f.solid());
        let solid = ((solid.0 + solid.2) / 2.0, (solid.1 + solid.3) / 2.0);
        let mut v: Vec<UiVert> = Vec::with_capacity(g.w * g.h * 12);
        let quad = |v: &mut Vec<UiVert>, x0: f32, y0: f32, x1: f32, y1: f32, t: (f32, f32, f32, f32), c: [u8; 4]| {
            v.extend_from_slice(&[
                UiVert { p: [x0, y0], t: [t.0, t.1], c },
                UiVert { p: [x1, y0], t: [t.2, t.1], c },
                UiVert { p: [x1, y1], t: [t.2, t.3], c },
                UiVert { p: [x0, y0], t: [t.0, t.1], c },
                UiVert { p: [x1, y1], t: [t.2, t.3], c },
                UiVert { p: [x0, y1], t: [t.0, t.3], c },
            ]);
        };
        let (cw, chh) = (cell.0 as f32, cell.1 as f32);
        for y in 0..g.h {
            for x in 0..g.w {
                let c = g.cells[y * g.w + x];
                if c.ch == '\0' {
                    continue;
                }
                let (x0, y0) = ((x as f32 * cw).round(), (y as f32 * chh).round());
                let (x1, y1) = (((x + 1) as f32 * cw).round(), ((y + 1) as f32 * chh).round());
                if c.bg != crate::hud::CLEAR {
                    // (a HUD label lets the picture through: no box under it)
                    quad(&mut v, x0, y0, x1, y1, (solid.0, solid.1, solid.0, solid.1), [c.bg[0], c.bg[1], c.bg[2], 255]);
                }
                if c.ch != ' ' {
                    let fg = if c.bold { c.fg.map(|v| v.saturating_add(24)) } else { c.fg };
                    quad(&mut v, x0, y0, x1, y1, uv(f.slot(c.ch)), [fg[0], fg[1], fg[2], 255]);
                }
            }
        }
        unsafe {
            (self.gl.glActiveTexture)(gl::TEXTURE0);
            (self.gl.glBindTexture)(gl::TEXTURE_2D, self.atlas);
        }
        self.ui_draw(&v, size, false);
    }

    fn ui_draw(&self, v: &[UiVert], size: (usize, usize), rgba: bool) {
        if v.is_empty() {
            return;
        }
        let gl = &self.gl;
        let p = &self.ui_prog;
        unsafe {
            (gl.glViewport)(0, 0, size.0 as i32, size.1 as i32);
            (gl.glDisable)(gl::DEPTH_TEST);
            (gl.glEnable)(gl::BLEND);
            (gl.glBlendFunc)(gl::SRC_ALPHA, gl::ONE_MINUS_SRC_ALPHA);
            (gl.glUseProgram)(p.id);
            (gl.glUniform2f)(p.u["uScreen"], size.0 as f32, size.1 as f32);
            (gl.glUniform1i)(p.u["uTex"], 0);
            (gl.glUniform1i)(p.u["uRGBA"], rgba as i32);
            (gl.glBindVertexArray)(self.ui_vao);
            (gl.glBindBuffer)(gl::ARRAY_BUFFER, self.ui_vbo);
            (gl.glBufferData)(gl::ARRAY_BUFFER, std::mem::size_of_val(v) as isize, v.as_ptr() as *const c_void, gl::STREAM_DRAW);
            (gl.glDrawArrays)(gl::TRIANGLES, 0, v.len() as i32);
            (gl.glDisable)(gl::BLEND);
        }
    }

    /// The frame as it is on screen (RGB rows from the top), for --shot.
    pub fn read(&self, size: (usize, usize)) -> Vec<[u8; 3]> {
        let (w, h) = size;
        let mut buf = vec![0u8; w * h * 4];
        unsafe {
            (self.gl.glFinish)();
            (self.gl.glPixelStorei)(gl::PACK_ALIGNMENT, 1);
            (self.gl.glReadPixels)(0, 0, w as i32, h as i32, gl::RGBA, gl::UNSIGNED_BYTE, buf.as_mut_ptr() as *mut c_void);
        }
        (0..h).rev().flat_map(|y| (0..w).map(move |x| (x, y))).map(|(x, y)| {
            let k = (y * w + x) * 4;
            [buf[k], buf[k + 1], buf[k + 2]]
        }).collect()
    }
}

fn rgba(c: [u8; 3], alpha: f64) -> [u8; 4] {
    [c[0], c[1], c[2], (alpha.clamp(0.0, 1.0) * 255.0).round() as u8]
}

/// A polygon's normal, as long as twice its area (Newell).
fn newell_area(pts: &[V3]) -> V3 {
    let mut n = [0.0; 3];
    for i in 0..pts.len() {
        let (a, b) = (pts[i], pts[(i + 1) % pts.len()]);
        n[0] += (a[1] - b[1]) * (a[2] + b[2]);
        n[1] += (a[2] - b[2]) * (a[0] + b[0]);
        n[2] += (a[0] - b[0]) * (a[1] + b[1]);
    }
    n
}

/// An object's procedural vertices into their own buffer (none: the attributes are off, and 0).
unsafe fn proc_upload(gl: &Gl, g: &mut ObjGpu) {
    (gl.glBindVertexArray)(g.vao);
    if g.procs.is_empty() {
        for i in 7..10 {
            (gl.glDisableVertexAttribArray)(i);
        }
        return;
    }
    if g.pvbo == 0 {
        (gl.glGenBuffers)(1, &mut g.pvbo);
    }
    (gl.glBindBuffer)(gl::ARRAY_BUFFER, g.pvbo);
    (gl.glBufferData)(gl::ARRAY_BUFFER, std::mem::size_of_val(g.procs.as_slice()) as isize, g.procs.as_ptr() as *const c_void, gl::STATIC_DRAW);
    let st = std::mem::size_of::<ProcVert>() as i32;
    (gl.glVertexAttribPointer)(7, 4, gl::FLOAT, gl::FALSE, st, std::ptr::null());
    (gl.glVertexAttribPointer)(8, 3, gl::FLOAT, gl::FALSE, st, 16 as *const c_void);
    (gl.glVertexAttribPointer)(9, 3, gl::FLOAT, gl::FALSE, st, 28 as *const c_void);
    for i in 7..10 {
        (gl.glEnableVertexAttribArray)(i);
    }
}

unsafe fn vert_layout(gl: &Gl) {
    let st = std::mem::size_of::<Vert>() as i32;
    (gl.glVertexAttribPointer)(0, 3, gl::FLOAT, gl::FALSE, st, std::ptr::null());
    (gl.glVertexAttribPointer)(1, 3, gl::FLOAT, gl::FALSE, st, 12 as *const c_void);
    (gl.glVertexAttribPointer)(2, 4, gl::UNSIGNED_BYTE, gl::TRUE, st, 24 as *const c_void);
    (gl.glVertexAttribPointer)(3, 1, gl::FLOAT, gl::FALSE, st, 28 as *const c_void);
    (gl.glVertexAttribPointer)(4, 1, gl::FLOAT, gl::FALSE, st, 32 as *const c_void);
    (gl.glVertexAttribPointer)(5, 1, gl::FLOAT, gl::FALSE, st, 36 as *const c_void);
    (gl.glVertexAttribPointer)(6, 1, gl::FLOAT, gl::FALSE, st, 40 as *const c_void);
    for i in 0..7 {
        (gl.glEnableVertexAttribArray)(i);
    }
}

pub(crate) fn program(gl: &Gl, vs: &str, fs: &str, uniforms: &[&'static str]) -> Result<Prog, String> {
    unsafe {
        let compile = |kind, src: &str| -> Result<GLuint, String> {
            let s = (gl.glCreateShader)(kind);
            let c = CString::new(src).unwrap();
            let p = c.as_ptr();
            (gl.glShaderSource)(s, 1, &p, std::ptr::null());
            (gl.glCompileShader)(s);
            let mut ok = 0;
            (gl.glGetShaderiv)(s, gl::COMPILE_STATUS, &mut ok);
            if ok == 0 {
                let mut log = vec![0u8; 4096];
                let mut n = 0;
                (gl.glGetShaderInfoLog)(s, 4096, &mut n, log.as_mut_ptr() as *mut gl::GLchar);
                return Err(format!("shader: {}", String::from_utf8_lossy(&log[..n.max(0) as usize])));
            }
            Ok(s)
        };
        let id = (gl.glCreateProgram)();
        (gl.glAttachShader)(id, compile(gl::VERTEX_SHADER, vs)?);
        (gl.glAttachShader)(id, compile(gl::FRAGMENT_SHADER, fs)?);
        (gl.glLinkProgram)(id);
        let mut ok = 0;
        (gl.glGetProgramiv)(id, gl::LINK_STATUS, &mut ok);
        if ok == 0 {
            let mut log = vec![0u8; 4096];
            let mut n = 0;
            (gl.glGetProgramInfoLog)(id, 4096, &mut n, log.as_mut_ptr() as *mut gl::GLchar);
            return Err(format!("link: {}", String::from_utf8_lossy(&log[..n.max(0) as usize])));
        }
        let mut u = HashMap::new();
        for name in uniforms {
            let c = CString::new(*name).unwrap();
            u.insert(*name, (gl.glGetUniformLocation)(id, c.as_ptr()));
        }
        Ok(Prog { id, u })
    }
}
