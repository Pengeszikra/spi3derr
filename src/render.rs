// The 3D view in software: a perspective camera, faces clipped at the near plane, a depth buffer, one colour a face
// with a key light from the upper left of the eye, glass and see-through objects blended over, a dark outline at the
// silhouette and at folds (the terminal's stand-in for the GPU's light play), and a sky drawn as points. The picture is
// drawn `ss` times finer and averaged down, then shown two pixels a character cell (▀: upper pixel on the lower).
//
// The pixels are filled by 3Draft's rasterizer (kernel/raster.hexaw, turned into Rust by hexawer: src/kernel): the solid
// faces with a depth test, then the see-through ones from far to near, blended over what is behind them. The depth it
// interpolates is -1/z (linear on the screen, so perspective-correct). SPI3DERR_KERNEL=1 fills the pixels with the HEXAW rasterizer (the closures are the default: faster here).
use crate::math::*;
use crate::scene::{Material, Scene, SkyPoint};
use std::cell::RefCell;
use std::collections::HashMap;
use std::sync::OnceLock;

pub const GROUND: [u8; 3] = [17, 17, 15];

#[derive(Clone, Copy, Debug)]
pub struct Camera {
    pub eye: V3,
    pub f: V3,
    pub r: V3,
    pub u: V3,
    /// pixels per unit at depth 1
    pub k: f64,
    pub cx: f64,
    pub cy: f64,
    pub near: f64,
}

impl Camera {
    /// `fov`: across the shorter side of a `w` × `h` picture
    pub fn new(eye: V3, yaw: f64, pitch: f64, fov: f64, w: usize, h: usize, near: f64) -> Camera {
        let f = forward(yaw, pitch);
        let r = norm(cross(f, [0.0, 1.0, 0.0]));
        let r = if len(r) < 0.5 { [yaw.cos(), 0.0, yaw.sin()] } else { r };
        let u = cross(r, f);
        let size = w.min(h) as f64;
        Camera { eye, f, r, u, k: size / 2.0 / (fov / 2.0).tan(), cx: w as f64 / 2.0, cy: h as f64 / 2.0, near }
    }
    pub fn to_view(&self, p: V3) -> V3 {
        let d = sub(p, self.eye);
        [dot(d, self.r), dot(d, self.u), dot(d, self.f)]
    }
    /// world -> (x, y, depth) in pixels (y down)
    pub fn project(&self, p: V3) -> (f64, f64, f64) {
        let v = self.to_view(p);
        (self.cx + v[0] / v[2] * self.k, self.cy - v[1] / v[2] * self.k, v[2])
    }
    /// the unit ray from the eye through pixel (x, y)
    pub fn ray(&self, x: f64, y: f64) -> V3 {
        let nx = (x - self.cx) / self.k;
        let ny = -(y - self.cy) / self.k;
        norm(add(add(self.f, mul(self.r, nx)), mul(self.u, ny)))
    }
    pub fn scaled(&self, s: f64) -> Camera {
        Camera { k: self.k * s, cx: self.cx * s, cy: self.cy * s, ..*self }
    }
}

/// A picture: colours, which pixels hold something, and what is seen at each (object, face; -1: nothing).
#[derive(Clone)]
pub struct Image {
    pub w: usize,
    pub h: usize,
    pub rgb: Vec<[u8; 3]>,
    pub obj: Vec<i32>,
    pub face: Vec<i32>,
    pub depth: Vec<f32>,
    /// how many pixels across a drawn point or line is (the overlays at a window's resolution)
    pub pen: i64,
    /// the box drawn in (x0, y0, x1, y1; empty when x1 <= x0), and whether the depth was written (the overlays' layer)
    pub touched: [i64; 4],
    pub deep: bool,
}

impl Image {
    pub fn new(w: usize, h: usize, bg: [u8; 3]) -> Image {
        let n = w * h;
        Image { w, h, rgb: vec![bg; n], obj: vec![-1; n], face: vec![-1; n], depth: vec![f32::INFINITY; n], pen: 1, touched: [i64::MAX, i64::MAX, i64::MIN, i64::MIN], deep: false }
    }
    pub fn at(&self, x: usize, y: usize) -> (i32, i32) {
        if x >= self.w || y >= self.h {
            return (-1, -1);
        }
        let k = y * self.w + x;
        (self.obj[k], self.face[k])
    }
}

/// How the scene is drawn this frame.
#[derive(Clone, Default)]
pub struct Look {
    pub outline: bool,
    /// objects drawn lighter (hover, target)
    pub lit: Vec<usize>,
    /// objects drawn with a teal tint (the selection out of Q)
    pub picked: Vec<usize>,
    /// the object in edit mode (Q): the others are dimmed
    pub active: Option<usize>,
    /// selected faces of the active object (edit mode)
    pub faces: Vec<usize>,
    /// a ghost brush (the store's model before it is put down): drawn see-through on top
    pub ghost: Option<crate::mesh::Mesh>,
    /// objects not drawn (`/`: one shown alone); empty: all drawn
    pub hidden: Vec<bool>,
    /// no light in the scene: only what glows shows (L)
    pub unlit: bool,
    /// emitting faces light what is near them (C)
    pub glow: bool,
    /// distance fog: the distance (scene units) where far things have all but faded into `fog_rgb` (0: none); objects wholly
    /// beyond 1.2 × it are not drawn
    pub fog: f64,
    pub fog_rgb: [u8; 3],
    /// procedural materials show their plain colour (the picture is only for the pointer)
    pub plain: bool,
}

/// One glow light: the emitting faces of a cell of a 6 × 6 × 6 grid merged at their weighted centre (3Draft's sceneLights).
pub struct GlowLight {
    pub at: V3,
    pub reach: f64,
    pub rgb: V3,
}

pub const MAX_LIGHTS: usize = 16;

pub fn glow_lights(scene: &Scene, pal: &HashMap<String, Material>, look: &Look) -> Vec<GlowLight> {
    // (centre, area × emit, colour 0..1)
    let mut em: Vec<(V3, f64, V3)> = vec![];
    for (oi, o) in scene.objects.iter().enumerate() {
        if look.hidden.get(oi).copied().unwrap_or(false) {
            continue;
        }
        let mut last: Option<(Option<&str>, Option<&str>, ([u8; 3], f64, f64))> = None;
        let pos = &o.shown().positions;
        for f in &o.shown().faces {
            let key = (f.mat.as_deref(), f.color.as_deref());
            let (rgb, _, emit) = match last {
                Some((m, c, v)) if (m, c) == key => v,
                _ => {
                    let v = surface(f, pal);
                    last = Some((key.0, key.1, v));
                    v
                }
            };
            let emit = emit * o.emit_k;
            if emit < 0.05 || f.v.len() < 3 {
                continue;
            }
            let mut n = [0.0; 3];
            let mut c = [0.0; 3];
            for i in 0..f.v.len() {
                let (a, b) = (pos[f.v[i] as usize], pos[f.v[(i + 1) % f.v.len()] as usize]);
                n[0] += (a[1] - b[1]) * (a[2] + b[2]);
                n[1] += (a[2] - b[2]) * (a[0] + b[0]);
                n[2] += (a[0] - b[0]) * (a[1] + b[1]);
                c = add(c, a);
            }
            let area = len(n);
            if area <= 0.0 {
                continue;
            }
            em.push((mul(c, 1.0 / f.v.len() as f64), area * emit, [rgb[0] as f64 / 255.0, rgb[1] as f64 / 255.0, rgb[2] as f64 / 255.0]));
        }
    }
    if em.is_empty() {
        return vec![];
    }
    let mut lo = [f64::INFINITY; 3];
    let mut hi = [f64::NEG_INFINITY; 3];
    for (c, _, _) in &em {
        for k in 0..3 {
            lo[k] = lo[k].min(c[k]);
            hi[k] = hi[k].max(c[k]);
        }
    }
    let cell = ((hi[0] - lo[0]).max(hi[1] - lo[1]).max(hi[2] - lo[2]) / 6.0).max(1e-3);
    let mut cells: HashMap<[i64; 3], (f64, V3, V3)> = HashMap::new();
    for (c, w, rgb) in &em {
        let key = [0, 1, 2].map(|k| ((c[k] - lo[k]) / cell).floor() as i64);
        let e = cells.entry(key).or_insert((0.0, [0.0; 3], [0.0; 3]));
        e.0 += w;
        e.1 = add(e.1, mul(*c, *w));
        e.2 = add(e.2, mul(*rgb, *w));
    }
    let mut top: Vec<(f64, V3, V3)> = cells.into_values().collect();
    top.sort_by(|a, b| b.0.total_cmp(&a.0));
    top.truncate(MAX_LIGHTS);
    top.into_iter().map(|(p, c, rgb)| GlowLight { at: mul(c, 1.0 / p), reach: (2.5 * p.sqrt()).max(0.05), rgb: mul(rgb, 1.0 / p) }).collect()
}

/// The glow lights' colour at a point of a face (the shader's glowAt: a smooth falloff to zero at the reach, a little wrap).
fn glow_at(lights: &[GlowLight], p: V3, n: V3) -> V3 {
    let mut sum = [0.0; 3];
    for l in lights {
        let d = sub(l.at, p);
        let d2 = dot(d, d);
        if d2 >= l.reach * l.reach {
            continue; // (beyond its reach: nothing, and no square root)
        }
        let dist = d2.sqrt().max(0.001);
        let x = dist / l.reach;
        let win = (1.0 - x * x * x * x).clamp(0.0, 1.0).powi(2);
        let s = dist / (l.reach * 0.25);
        let wrap = ((dot(n, mul(d, 1.0 / dist)) + 0.3) / 1.3).max(0.0);
        sum = add(sum, mul(l.rgb, win / (1.0 + s * s) * wrap * 1.6));
    }
    sum
}

/// A face's colour with the glow lights (and, unlit, only what glows: its own emission and the glow).
fn shade_glow(rgb: [u8; 3], n: V3, light: V3, emit: f64, metal: f64, unlit: bool, glow: V3) -> [u8; 3] {
    let base = if unlit { emit.min(1.0) } else { (0.32 + 0.85 * dot(n, light).max(0.0) + emit * 0.4).min(1.25) };
    let k = 1.0 - metal;
    [0, 1, 2].map(|i| (rgb[i] as f64 * (base + glow[i] * k)).round().clamp(0.0, 255.0) as u8)
}

struct Tri {
    p: [(f64, f64, f64); 3],
}

fn clip_near(v: &[V3], near: f64) -> Vec<V3> {
    let mut out = Vec::with_capacity(v.len() + 2);
    for i in 0..v.len() {
        let a = v[i];
        let b = v[(i + 1) % v.len()];
        let ia = a[2] >= near;
        let ib = b[2] >= near;
        if ia {
            out.push(a);
        }
        if ia != ib {
            let t = (near - a[2]) / (b[2] - a[2]);
            out.push(lerp(a, b, t));
        }
    }
    out
}

fn shade_of(m_color: [u8; 3], n: V3, light: V3, emit: f64, mode: u8) -> [u8; 3] {
    let s = (0.32 + 0.85 * dot(n, light).max(0.0) + emit * 0.4).min(1.25);
    let c = |v: u8| -> u8 {
        let v = v as f64;
        let x = match mode {
            1 => v * s * 0.75 + 70.0,                // lit: lighter, towards white
            2 => v * s * 0.6 + 0.35 * 90.0,          // picked: towards teal (the blue/green get more below)
            3 => v * s * 0.35 + 6.0,                 // dimmed (another object while one is edited)
            _ => v * s,
        };
        x.round().clamp(0.0, 255.0) as u8
    };
    let mut o = [c(m_color[0]), c(m_color[1]), c(m_color[2])];
    if mode == 2 {
        o[1] = o[1].saturating_add(55);
        o[2] = o[2].saturating_add(60);
    }
    o
}

fn surface(face: &crate::mesh::Face, pal: &HashMap<String, Material>) -> ([u8; 3], f64, f64) {
    if let Some(m) = face.mat.as_ref().and_then(|m| pal.get(m)) {
        // (a cloud is seen through: here it is its mass, thinly; the window walks its voxels)
        let cloud = m.proc().is_some_and(|p| p.kind == crate::proc::CLOUD);
        return (m.rgb(), if cloud { m.alpha.min(0.6) } else { m.alpha }, m.emit);
    }
    (crate::scene::hex_rgb(face.color.as_deref().unwrap_or("#c8c8c8")), 1.0, 0.0)
}

/// Draw the scene's meshes into `img` (already sized, `ss` times the cell pixels).
pub fn draw_scene(scene: &Scene, cam: &Camera, look: &Look, img: &mut Image) {
    // the closures of this file by default (faster here: no copying into the kernel's memory); SPI3DERR_KERNEL=1 fills the
    // pixels with the HEXAW rasterizer instead
    static KERNEL: OnceLock<bool> = OnceLock::new();
    draw_scene_with(scene, cam, look, img, *KERNEL.get_or_init(|| std::env::var_os("SPI3DERR_KERNEL").is_some()));
}

/// One face's triangles for the kernel (screen x, y and -1/z), with its colour and alpha byte.
struct Glass {
    z: f64,
    tris: Vec<Tri>,
    c: [u8; 3],
    a: u8,
}

/// `kernel`: fill the pixels with the HEXAW rasterizer (else with the closures of this file).
pub fn draw_scene_with(scene: &Scene, cam: &Camera, look: &Look, img: &mut Image, kernel: bool) {
    let (w, h) = (img.w, img.h);
    let pal = scene.palette_map();
    let to_eye = mul(cam.f, -1.0);
    let light = norm(add(add(mul(to_eye, 0.55), mul(cam.r, -0.35)), mul(cam.u, 0.75)));
    let mut normals: Vec<Vec<V3>> = Vec::with_capacity(scene.objects.len());
    // (object, face, colour, alpha, view points) of the see-through faces, drawn after the solid ones
    let mut late: Vec<(usize, usize, [u8; 3], f64, Vec<V3>, bool)> = vec![];
    // for the kernel: the solid triangles and the faces they belong to
    let mut solid: Vec<(Tri, u32, i32)> = vec![];
    let mut faces: Vec<(i32, i32)> = vec![];
    let lights = if look.glow { glow_lights(scene, &pal, look) } else { vec![] };
    let special = look.unlit || !lights.is_empty();
    // per object: every point turned into view space and projected once (a point is shared by ~6 triangles)
    let mut view_pts: Vec<V3> = Vec::new();
    let mut scr: Vec<(f64, f64, f64)> = Vec::new();
    // faces of one material follow each other: the palette is looked up once per run
    let mut last_mat: Option<(Option<&str>, Option<&str>, ([u8; 3], f64, f64))> = None;
    let (fw, fh) = (w as f64, h as f64);
    // the scene's size (the outline's depth step), from the objects' spheres gathered on the way (no second pass over the points)
    let (mut all_lo, mut all_hi) = ([f64::INFINITY; 3], [f64::NEG_INFINITY; 3]);
    for (oi, o) in scene.objects.iter().enumerate() {
        let mut ns = Vec::with_capacity(o.shown().faces.len());
        if look.hidden.get(oi).copied().unwrap_or(false) {
            normals.push(ns);
            continue;
        }
        // a big scene in parts (a map in tiles): an object the camera cannot see, or one under half a pixel, is skipped
        // before any of its points are turned (its faces show no pixel, so nothing needs their normals)
        let (bc, br) = sphere_of(&o.shown().positions);
        if br >= 0.0 {
            for k in 0..3 {
                all_lo[k] = all_lo[k].min(bc[k] - br);
                all_hi[k] = all_hi[k].max(bc[k] + br);
            }
        }
        if !sphere_visible(cam, fw, fh, bc, br) || (look.fog > 0.0 && len(sub(bc, cam.eye)) - br > look.fog * 1.2) {
            normals.push(ns);
            continue;
        }
        let pos = &o.shown().positions;
        view_pts.clear();
        view_pts.extend(pos.iter().map(|p| cam.to_view(*p)));
        scr.clear();
        scr.extend(view_pts.iter().map(|q| (cam.cx + q[0] / q[2] * cam.k, cam.cy - q[1] / q[2] * cam.k, q[2])));
        let dim = look.active.is_some_and(|a| a != oi);
        let mode = if dim { 3 } else if look.picked.contains(&oi) { 2 } else if look.lit.contains(&oi) { 1 } else { 0 };
        for (fi, f) in o.shown().faces.iter().enumerate() {
            let n = newell_of(pos, &f.v);
            ns.push(n);
            if f.v.len() < 3 {
                continue;
            }
            let all_front = f.v.iter().all(|&i| view_pts[i as usize][2] >= cam.near);
            if all_front {
                // wholly off the picture: nothing to draw (and nothing to feel)
                let (mut x0, mut x1, mut y0, mut y1) = (f64::INFINITY, f64::NEG_INFINITY, f64::INFINITY, f64::NEG_INFINITY);
                for &i in &f.v {
                    let q = scr[i as usize];
                    x0 = x0.min(q.0);
                    x1 = x1.max(q.0);
                    y0 = y0.min(q.1);
                    y1 = y1.max(q.1);
                }
                if x1 < 0.0 || y1 < 0.0 || x0 > fw || y0 > fh {
                    continue;
                }
            } else if f.v.iter().all(|&i| view_pts[i as usize][2] < cam.near) {
                continue;
            }
            let facing = dot(n, sub(cam.eye, pos[f.v[0] as usize]));
            let nn = if facing < 0.0 { mul(n, -1.0) } else { n }; // (an open shell is seen from both sides)
            let key = (f.mat.as_deref(), f.color.as_deref());
            let (rgb, alpha, emit) = match last_mat {
                Some((m, c, v)) if (m, c) == key => v,
                _ => {
                    let v = surface(f, &pal);
                    last_mat = Some((key.0, key.1, v));
                    v
                }
            };
            let emit = emit * o.emit_k;
            let sel = look.active == Some(oi) && !look.faces.is_empty() && usize::try_from(o.cage_face(fi as i32)).is_ok_and(|c| look.faces.contains(&c));
            let mut c = if special && mode == 0 && !sel {
                let metal = f.mat.as_deref().and_then(|m| pal.get(m)).map(|m| m.metal).unwrap_or(0.0);
                let g = if lights.is_empty() {
                    [0.0; 3]
                } else {
                    let mut m = [0.0; 3];
                    for &i in &f.v {
                        m = add(m, pos[i as usize]);
                    }
                    glow_at(&lights, mul(m, 1.0 / f.v.len() as f64), nn)
                };
                shade_glow(rgb, nn, light, emit, metal, look.unlit, g)
            } else {
                shade_of(rgb, nn, light, emit, if sel { 1 } else { mode })
            };
            if sel {
                c = [c[0] / 2 + 100, c[1] / 2 + 80, c[2] / 3]; // (a selected face: orange)
            }
            if alpha < 0.99 || o.ghost {
                let view: Vec<V3> = f.v.iter().map(|&i| view_pts[i as usize]).collect();
                late.push((oi, fi, c, if o.ghost { 0.3 } else { alpha.max(0.15) }, view, o.ghost));
                continue;
            }
            let id = faces.len() as i32;
            if kernel {
                faces.push((oi as i32, fi as i32));
            }
            let rgba = c[0] as u32 | (c[1] as u32) << 8 | (c[2] as u32) << 16 | 0xff00_0000;
            let mut emit_tri = |t: Tri| {
                if kernel {
                    solid.push((t, rgba, id));
                } else {
                    fill_tri(img, &t, c, oi as i32, fi as i32);
                }
            };
            if all_front {
                let a = scr[f.v[0] as usize];
                for t in 1..f.v.len() - 1 {
                    emit_tri(Tri { p: [a, scr[f.v[t] as usize], scr[f.v[t + 1] as usize]] });
                }
            } else {
                let view: Vec<V3> = f.v.iter().map(|&i| view_pts[i as usize]).collect();
                for t in tris(cam, &view) {
                    emit_tri(t);
                }
            }
        }
        normals.push(ns);
    }
    if !kernel && !look.plain {
        // the procedural materials: each pixel that shows one, by the point it shows
        crate::proc::paint_pixels(img, cam, &scene.objects, &pal, &|o, fi, rgb, metal, nn| {
            let oi = scene.objects.iter().position(|x| std::ptr::eq(x, o)).unwrap_or(0);
            let dim = look.active.is_some_and(|a| a != oi);
            let mode = if dim { 3 } else if look.picked.contains(&oi) { 2 } else if look.lit.contains(&oi) { 1 } else { 0 };
            let sel = look.active == Some(oi) && !look.faces.is_empty() && usize::try_from(o.cage_face(fi as i32)).is_ok_and(|c| look.faces.contains(&c));
            let f = &o.shown().faces[fi];
            let emit = surface(f, &pal).2 * o.emit_k;
            if sel {
                let c = shade_of(rgb, nn, light, emit, 1);
                return [c[0] / 2 + 100, c[1] / 2 + 80, c[2] / 3];
            }
            if special && mode == 0 {
                let g = if lights.is_empty() { [0.0; 3] } else { glow_at(&lights, crate::mesh::center_of(&o.shown().face_points(f)), nn) };
                return shade_glow(rgb, nn, light, emit, metal, look.unlit, g);
            }
            shade_of(rgb, nn, light, emit, mode)
        });
    }
    // the ghost brush (the store's model before it is put down): see-through on top
    let mut ghost: Vec<([u8; 3], f64, Vec<V3>)> = vec![];
    if let Some(g) = &look.ghost {
        for f in &g.faces {
            let world: Vec<V3> = f.v.iter().map(|&i| g.positions[i as usize]).collect();
            if world.len() < 3 {
                continue;
            }
            let n = crate::mesh::newell(&world);
            let (rgb, _, emit) = surface(f, &pal);
            let nn = if dot(n, sub(cam.eye, crate::mesh::center_of(&world))) < 0.0 { mul(n, -1.0) } else { n };
            let c = shade_of(rgb, nn, light, emit, 1);
            let view: Vec<V3> = world.iter().map(|p| cam.to_view(*p)).collect();
            ghost.push((c, 0.55, view));
        }
    }
    if kernel {
        // the see-through faces from far to near (by their mean depth), each face's triangles together
        let mut glass: Vec<Glass> = late
            .iter()
            .map(|(_, _, c, a, view, _)| (*c, *a, view))
            .chain(ghost.iter().map(|(c, a, view)| (*c, *a, view)))
            .map(|(c, a, view)| Glass { z: view.iter().map(|p| p[2]).sum::<f64>() / view.len() as f64, tris: tris(cam, view), c, a: (a * 255.0).round().clamp(1.0, 254.0) as u8 })
            .collect();
        glass.sort_by(|p, q| q.z.total_cmp(&p.z));
        kernel_fill(img, &solid, &glass, &faces);
    } else {
        // the see-through faces: blended over what is behind them; the nearest one is what the pointer feels (unless it is
        // a ghost: O), kept aside so it does not hide the faces behind it from the blending
        let mut sense = if late.iter().any(|l| !l.5) { img.depth.clone() } else { vec![] };
        for (oi, fi, c, a, view, ghost) in &late {
            let (c, a) = (*c, *a);
            for t in tris(cam, view) {
                raster_tri(&t, w, h, |x, y, z| {
                    let k = y * w + x;
                    if z >= img.depth[k] {
                        return;
                    }
                    let o = img.rgb[k];
                    img.rgb[k] = [mix(o[0], c[0], a), mix(o[1], c[1], a), mix(o[2], c[2], a)];
                    if !*ghost && z < sense[k] {
                        sense[k] = z;
                        img.obj[k] = *oi as i32;
                        img.face[k] = *fi as i32;
                    }
                });
            }
        }
        if !sense.is_empty() {
            img.depth = sense;
        }
        for (c, a, view) in &ghost {
            blend_poly(img, cam, view, *c, *a);
        }
    }
    // a see-through surface is still a surface: the pointer feels it (the sea over the globe's far side), and the outline
    // sees it as one; only an object made see-through with O (a ghost) lets the pointer through
    for (oi, fi, _, _, view, ghost) in &late {
        if *ghost || !kernel {
            continue; // (the closures felt them while blending)
        }
        for t in tris(cam, view) {
            raster_tri(&t, w, h, |x, y, z| {
                let k = y * w + x;
                if z < img.depth[k] {
                    img.depth[k] = z;
                    img.obj[k] = *oi as i32;
                    img.face[k] = *fi as i32;
                }
            });
        }
    }
    if look.outline {
        let radius = if all_lo[0].is_finite() { len(sub(all_hi, all_lo)) / 2.0 } else { 1.7 };
        outline(img, &normals, radius, w, h);
    }
    if look.fog > 0.0 {
        fog_pass(img, look.fog, look.fog_rgb);
    }
}

/// Distance fog over what was drawn (3Draft's fog): the farther a pixel's surface, the more of the fog's colour, clear near
/// and all but fog at `dist` (squared exponential, on the view depth).
pub fn fog_pass(img: &mut Image, dist: f64, rgb: [u8; 3]) {
    let k2 = (2.0 / dist) as f32;
    for k in 0..img.rgb.len() {
        if img.obj[k] < 0 || !img.depth[k].is_finite() {
            continue;
        }
        let d = img.depth[k] * k2;
        let f = 1.0 - (-d * d).exp();
        let c = img.rgb[k];
        img.rgb[k] = [0, 1, 2].map(|i| (c[i] as f32 + (rgb[i] as f32 - c[i] as f32) * f).round() as u8);
    }
}

thread_local! {
    /// the rasterizer's memory, kept between frames
    static RASTER: RefCell<crate::kernel::raster::Raster> = RefCell::new(crate::kernel::raster::Raster::new());
}

const LIST: usize = 64; // the triangles start here, 80 bytes each

/// The sphere round every point: the middle of the box, out to the farthest corner of the box (quick, a little generous).
pub fn sphere_of(pos: &[V3]) -> (V3, f64) {
    if pos.is_empty() {
        return ([0.0; 3], -1.0);
    }
    let (mut lo, mut hi) = ([f64::INFINITY; 3], [f64::NEG_INFINITY; 3]);
    for p in pos {
        for k in 0..3 {
            lo[k] = lo[k].min(p[k]);
            hi[k] = hi[k].max(p[k]);
        }
    }
    let c = [(lo[0] + hi[0]) / 2.0, (lo[1] + hi[1]) / 2.0, (lo[2] + hi[2]) / 2.0];
    (c, len(sub(hi, c)))
}

/// Can the camera see any of the sphere? Not when it is wholly behind the near plane, outside one of the picture's four
/// sides, or under half a pixel across. Conservative: a sphere just off a corner may count as seen, never the other way.
pub fn sphere_visible(cam: &Camera, w: f64, h: f64, c: V3, r: f64) -> bool {
    if r < 0.0 {
        return false;
    }
    let v = cam.to_view(c);
    let (x, y, z) = (v[0], v[1], v[2]);
    if z < cam.near - r {
        return false;
    }
    // a side plane through the eye: inside while x * k <= z * (w - cx) (right), and so on; its distance is that over |(k, side)|
    let side = |a: f64, half: f64| (a * cam.k - z * half) / cam.k.hypot(half) > r;
    if side(x, w - cam.cx) || side(-x, cam.cx) || side(y, cam.cy) || side(-y, h - cam.cy) {
        return false;
    }
    !(z > r && 2.0 * r * cam.k / (z - r) < 0.5)
}

fn put_tri(mem: &mut [u8], at: usize, t: &Tri, rgba: u32, id: i32) {
    let mut o = at;
    for (x, y, z) in t.p {
        for v in [x, y, -1.0 / z] {
            mem[o..o + 8].copy_from_slice(&v.to_le_bytes());
            o += 8;
        }
    }
    mem[at + 72..at + 76].copy_from_slice(&rgba.to_le_bytes());
    mem[at + 76..at + 80].copy_from_slice(&id.to_le_bytes());
}

/// The kernel's two passes over the picture as it is (the background and the sky already in it): the solid triangles
/// (they write the depth and the face seen), then the glass, far to near (blended; the pointer still sees through it,
/// so its ids go to a scratch buffer).
fn kernel_fill(img: &mut Image, solid: &[(Tri, u32, i32)], glass: &[Glass], faces: &[(i32, i32)]) {
    let (w, h) = (img.w, img.h);
    let n = w * h;
    let glass_tris: usize = glass.iter().map(|g| g.tris.len()).sum();
    let cap = solid.len().max(glass_tris);
    let color = (LIST + cap * 80 + 7) & !7;
    let depth = color + ((n * 4 + 7) & !7);
    let ids = depth + n * 8;
    let scratch = ids + n * 4;
    let end = scratch + n * 4;
    RASTER.with(|r| {
        let mut r = r.borrow_mut();
        let size = end.div_ceil(65536) * 65536;
        if r.memory.len() < size {
            r.memory.resize(size, 0);
        }
        let mem = &mut r.memory;
        for k in 0..n {
            let c = img.rgb[k];
            mem[color + k * 4..color + k * 4 + 4].copy_from_slice(&[c[0], c[1], c[2], 255]);
            let z = img.depth[k];
            let d = if z.is_finite() { -1.0 / z as f64 } else { f64::INFINITY };
            mem[depth + k * 8..depth + k * 8 + 8].copy_from_slice(&d.to_le_bytes());
        }
        mem[ids..end].fill(0xff); // -1: nothing (the sky's ids stay in the image)
        for (i, (t, rgba, id)) in solid.iter().enumerate() {
            put_tri(mem, LIST + i * 80, t, *rgba, *id);
        }
        r.draw(LIST as i32, solid.len() as i32, w as i32, h as i32, color as i32, depth as i32, ids as i32, 0);
        let mem = &mut r.memory;
        let mut i = 0;
        for g in glass {
            let rgba = g.c[0] as u32 | (g.c[1] as u32) << 8 | (g.c[2] as u32) << 16 | (g.a as u32) << 24;
            for t in &g.tris {
                put_tri(mem, LIST + i * 80, t, rgba, -1);
                i += 1;
            }
        }
        r.draw(LIST as i32, i as i32, w as i32, h as i32, color as i32, depth as i32, scratch as i32, 0);
        let mem = &r.memory;
        for k in 0..n {
            let p = &mem[color + k * 4..color + k * 4 + 3];
            img.rgb[k] = [p[0], p[1], p[2]];
            let id = i32::from_le_bytes(mem[ids + k * 4..ids + k * 4 + 4].try_into().unwrap());
            if id >= 0 {
                let (o, f) = faces[id as usize];
                img.obj[k] = o;
                img.face[k] = f;
                let d = f64::from_le_bytes(mem[depth + k * 8..depth + k * 8 + 8].try_into().unwrap());
                img.depth[k] = (-1.0 / d) as f32;
            }
        }
    });
}

/// The unit normal of a face given by point indices (Newell's method, nothing allocated).
fn newell_of(pos: &[V3], v: &[u32]) -> V3 {
    let mut n = [0.0; 3];
    for i in 0..v.len() {
        let a = pos[v[i] as usize];
        let b = pos[v[(i + 1) % v.len()] as usize];
        n[0] += (a[1] - b[1]) * (a[2] + b[2]);
        n[1] += (a[2] - b[2]) * (a[0] + b[0]);
        n[2] += (a[0] - b[0]) * (a[1] + b[1]);
    }
    norm(n)
}

/// One solid triangle: depth-tested, it writes its colour and its (object, face).
fn fill_tri(img: &mut Image, t: &Tri, c: [u8; 3], o: i32, f: i32) {
    let w = img.w;
    raster_tri(t, img.w, img.h, |x, y, z| {
        let k = y * w + x;
        if z >= img.depth[k] {
            return;
        }
        img.depth[k] = z;
        img.rgb[k] = c;
        img.obj[k] = o;
        img.face[k] = f;
    });
}

/// A solid convex polygon given in view space: depth-tested, it writes its colour and its (object, face).
fn fill_solid(img: &mut Image, cam: &Camera, view: &[V3], c: [u8; 3], o: i32, f: i32) {
    let w = img.w;
    for t in tris(cam, view) {
        raster_tri(&t, img.w, img.h, |x, y, z| {
            let k = y * w + x;
            if z >= img.depth[k] {
                return;
            }
            img.depth[k] = z;
            img.rgb[k] = c;
            img.obj[k] = o;
            img.face[k] = f;
        });
    }
}

fn blend_poly(img: &mut Image, cam: &Camera, view: &[V3], c: [u8; 3], a: f64) {
    for t in tris(cam, view) {
        raster_tri(&t, img.w, img.h, |x, y, z| {
            let k = y * img.w + x;
            if z >= img.depth[k] {
                return;
            }
            let o = img.rgb[k];
            img.rgb[k] = [mix(o[0], c[0], a), mix(o[1], c[1], a), mix(o[2], c[2], a)];
        });
    }
}

fn mix(a: u8, b: u8, t: f64) -> u8 {
    (a as f64 * (1.0 - t) + b as f64 * t).round() as u8
}

fn tris(cam: &Camera, view: &[V3]) -> Vec<Tri> {
    let v = if view.iter().all(|p| p[2] >= cam.near) { view.to_vec() } else { clip_near(view, cam.near) };
    if v.len() < 3 {
        return vec![];
    }
    let p: Vec<(f64, f64, f64)> = v.iter().map(|q| (cam.cx + q[0] / q[2] * cam.k, cam.cy - q[1] / q[2] * cam.k, q[2])).collect();
    (1..p.len() - 1).map(|t| Tri { p: [p[0], p[t], p[t + 1]] }).collect()
}

/// The pixels of a triangle (centres inside), with the depth interpolated perspective-correctly (1/z is linear).
fn raster_tri(t: &Tri, w: usize, h: usize, mut put: impl FnMut(usize, usize, f32)) {
    let [a, b, d] = t.p;
    let area = (b.0 - a.0) * (d.1 - a.1) - (b.1 - a.1) * (d.0 - a.0);
    if area.abs() < 1e-12 {
        return;
    }
    let x0 = a.0.min(b.0).min(d.0).floor().max(0.0) as i64;
    let x1 = (a.0.max(b.0).max(d.0).ceil() as i64).min(w as i64 - 1);
    let y0 = a.1.min(b.1).min(d.1).floor().max(0.0) as i64;
    let y1 = (a.1.max(b.1).max(d.1).ceil() as i64).min(h as i64 - 1);
    if x0 > x1 || y0 > y1 {
        return;
    }
    let (ia, ib, id) = (1.0 / a.2, 1.0 / b.2, 1.0 / d.2);
    // the edge functions are linear in x: computed at the row's first pixel, then stepped (no division per pixel)
    let inv = 1.0 / area;
    let (s0, s1) = ((b.1 - d.1) * inv, (d.1 - a.1) * inv); // d(w0)/dx, d(w1)/dx
    for y in y0..=y1 {
        let py = y as f64 + 0.5;
        let px = x0 as f64 + 0.5;
        let mut w0 = ((b.0 - px) * (d.1 - py) - (b.1 - py) * (d.0 - px)) * inv;
        let mut w1 = ((d.0 - px) * (a.1 - py) - (d.1 - py) * (a.0 - px)) * inv;
        for x in x0..=x1 {
            let w2 = 1.0 - w0 - w1;
            if w0 >= -1e-9 && w1 >= -1e-9 && w2 >= -1e-9 {
                let z = 1.0 / (w0 * ia + w1 * ib + w2 * id);
                put(x as usize, y as usize, z as f32);
            }
            w0 += s0;
            w1 += s1;
        }
    }
}

fn outline(img: &mut Image, normals: &[Vec<V3>], radius: f64, w: usize, h: usize) {
    let mut edge = vec![false; w * h];
    for y in 0..h {
        for x in 0..w {
            let k = y * w + x;
            let (o, f) = (img.obj[k], img.face[k]);
            if o < 0 {
                continue;
            }
            let z = img.depth[k];
            let jump = (0.04 * radius.max(0.05)).max(z as f64 * 0.015) as f32;
            for (dx, dy) in [(1i64, 0i64), (-1, 0), (0, 1), (0, -1)] {
                let nx = x as i64 + dx;
                let ny = y as i64 + dy;
                if nx < 0 || ny < 0 || nx >= w as i64 || ny >= h as i64 {
                    continue;
                }
                let j = ny as usize * w + nx as usize;
                let (jo, jf) = (img.obj[j], img.face[j]);
                if jo < 0 {
                    edge[k] = true; // (the silhouette)
                    break;
                }
                if jo == o && jf == f {
                    continue;
                }
                if img.depth[j] < z - jump {
                    continue; // (the nearer pixel draws the line)
                }
                let n1 = normals[o as usize][f as usize];
                let n2 = normals[jo as usize][jf as usize];
                if img.depth[j] > z + jump || dot(n1, n2) < 0.6 {
                    edge[k] = true;
                    break;
                }
            }
        }
    }
    for (k, e) in edge.iter().enumerate() {
        if *e {
            let c = img.rgb[k];
            img.rgb[k] = [c[0] / 2, c[1] / 2, c[2] / 2];
        }
    }
}

/// A sky: points seen from the camera; the brighter one wins a pixel, the biggest galaxies are a little smudge.
pub fn draw_sky(points: &[SkyPoint], cam: &Camera, img: &mut Image, ss: usize) {
    let mut best = vec![0f32; img.w * img.h];
    for (i, p) in points.iter().enumerate() {
        let (x, y, z) = cam.project(p.at);
        if !(z > 0.0) || !x.is_finite() || !y.is_finite() {
            continue;
        }
        let r = (p.big as i64 + 1) * ss as i64 / 2; // (a star is one cell pixel: ss × ss here)
        let (xi, yi) = (x.floor() as i64, y.floor() as i64);
        for dy in -r..=r.max(0) {
            for dx in -r..=r.max(0) {
                let (xx, yy) = (xi + dx, yi + dy);
                if xx < 0 || yy < 0 || xx >= img.w as i64 || yy >= img.h as i64 {
                    continue;
                }
                let far = (dx * dx + dy * dy) as f64 > (r * r) as f64 * 0.6 && p.big > 0;
                let b = p.b * if far { 0.55 } else { 1.0 };
                let k = yy as usize * img.w + xx as usize;
                if b <= best[k] {
                    continue;
                }
                best[k] = b;
                img.rgb[k] = [(p.rgb[0] as f32 * b) as u8, (p.rgb[1] as f32 * b) as u8, (p.rgb[2] as f32 * b) as u8];
                // a named sky point: -2 - its index (the objects' ids are 0 and up, -1 is nothing)
                img.obj[k] = if p.name.is_empty() { -1 } else { -2 - i as i32 };
                img.face[k] = -1;
            }
        }
    }
}

/// The ss × ss blocks averaged into one pixel each; ids from the block's middle.
pub fn downsample(img: &Image, ss: usize) -> Image {
    if ss == 1 {
        return img.clone();
    }
    let (w, h) = (img.w / ss, img.h / ss);
    let mut out = Image::new(w, h, GROUND);
    for y in 0..h {
        for x in 0..w {
            let mut s = [0u32; 3];
            let mut best_d = f32::INFINITY;
            let mut id = (-1, -1);
            for dy in 0..ss {
                for dx in 0..ss {
                    let k = (y * ss + dy) * img.w + x * ss + dx;
                    for c in 0..3 {
                        s[c] += img.rgb[k][c] as u32;
                    }
                    if img.obj[k] != -1 && (img.depth[k] < best_d || id.0 == -1) {
                        best_d = img.depth[k];
                        id = (img.obj[k], img.face[k]);
                    }
                }
            }
            let n = (ss * ss) as u32;
            let k = y * w + x;
            out.rgb[k] = [(s[0] / n) as u8, (s[1] / n) as u8, (s[2] / n) as u8];
            out.obj[k] = id.0;
            out.face[k] = id.1;
            out.depth[k] = best_d;
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mesh::Mesh;
    use crate::scene::{Material, Object, Scene};
    #[test]
    fn a_cube_is_seen_and_picked() {
        let mut s = Scene::empty("t");
        s.objects.push(Object::new("cube", Mesh::cube([1.0; 3], [0.0; 3], "brick", "#b5473a")));
        let cam = Camera::new([0.0, 0.0, 4.0], 0.0, 0.0, 60.0 * DEG, 40, 40, 0.05);
        let mut img = Image::new(40, 40, GROUND);
        draw_scene(&s, &cam, &Look { outline: true, ..Default::default() }, &mut img);
        assert_eq!(img.at(20, 20).0, 0);
        assert_eq!(img.at(1, 1).0, -1);
        assert_ne!(img.rgb[20 * 40 + 20], GROUND);
    }
    /// the same scene through the kernel and through the closures: the same objects seen (the pictures differ only
    /// where the two rasterizers' edge rules and blending round differently)
    #[test]
    fn the_kernel_sees_what_the_closures_see() {
        let s = Scene::load(concat!(env!("CARGO_MANIFEST_DIR"), "/testdata/library/bridge.scene.json")).unwrap();
        let b = s.bounds();
        let eye = add(b.center, [b.radius * 1.2, b.radius * 0.8, b.radius * 2.0]);
        let d = norm(sub(b.center, eye));
        let cam = Camera::new(eye, d[0].atan2(-d[2]), d[1].asin(), 50.0 * DEG, 160, 100, 0.01);
        let (mut a, mut k) = (Image::new(160, 100, GROUND), Image::new(160, 100, GROUND));
        draw_scene_with(&s, &cam, &Look::default(), &mut a, false);
        draw_scene_with(&s, &cam, &Look::default(), &mut k, true);
        let same = (0..a.obj.len()).filter(|&i| a.obj[i] == k.obj[i] && a.face[i] == k.face[i]).count();
        assert!(same as f64 > 0.98 * a.obj.len() as f64, "{same} of {}", a.obj.len());
        assert!(k.obj.iter().filter(|&&o| o >= 0).count() > 1000);
    }

    /// light off: only what glows shows; glow: an emitting face lights the face beside it
    #[test]
    fn unlit_and_glow() {
        let mut s = Scene::empty("t");
        s.palette.push(Material::new("lamp", "#ffcc88", 0.0, 0.7, 1.0, 1.5));
        let mut lamp = Mesh::cube([0.2, 0.2, 0.2], [0.0, 0.0, 0.0], "lamp", "#ffcc88");
        lamp.faces.iter_mut().for_each(|f| f.mat = Some("lamp".into()));
        s.objects.push(Object::new("lamp", lamp));
        s.objects.push(Object::new("wall", Mesh::cube([3.0, 3.0, 0.05], [0.0, 0.0, -0.4], "plaster", "#c8c8c8")));
        let cam = Camera::new([0.0, 0.0, 4.0], 0.0, 0.0, 40.0 * DEG, 60, 60, 0.05);
        let px = |look: &Look| {
            let mut img = Image::new(60, 60, [0, 0, 0]);
            draw_scene_with(&s, &cam, look, &mut img, false);
            (img.rgb[30 * 60 + 30], img.rgb[30 * 60 + 40]) // (the lamp, the wall beside it)
        };
        let (lamp_lit, wall_lit) = px(&Look::default());
        let (lamp_dark, wall_dark) = px(&Look { unlit: true, ..Default::default() });
        assert!(lamp_dark[0] > 200, "the lamp glows unlit: {lamp_dark:?}");
        assert!(wall_dark.iter().all(|&c| c < 10), "nothing lights the wall: {wall_dark:?}");
        let (_, wall_glow) = px(&Look { unlit: true, glow: true, ..Default::default() });
        assert!(wall_glow[0] > wall_dark[0] + 20, "the lamp lights the wall: {wall_glow:?}");
        assert!(wall_lit[0] > 50 && lamp_lit[0] > 200);
    }

    /// glass far to near: two see-through faces, the nearer one drawn last whatever order the scene lists them in
    #[test]
    fn glass_is_blended_far_to_near() {
        let mut s = Scene::empty("t");
        let mut near = Mesh::cube([2.0, 2.0, 0.01], [0.0, 0.0, 1.0], "glass", "#00ff00");
        let far = Mesh::cube([2.0, 2.0, 0.01], [0.0, 0.0, 0.0], "glass", "#ff0000");
        near.faces.iter_mut().for_each(|f| f.mat = None);
        s.objects.push(Object::new("near", near));
        s.objects.push(Object::new("far", far));
        for o in &mut s.objects {
            o.ghost = true; // (see-through, alpha 0.3)
        }
        let cam = Camera::new([0.0, 0.0, 4.0], 0.0, 0.0, 40.0 * DEG, 40, 40, 0.05);
        let mut img = Image::new(40, 40, [0, 0, 0]);
        draw_scene_with(&s, &cam, &Look::default(), &mut img, true);
        let c = img.rgb[20 * 40 + 20];
        assert!(c[1] > c[0], "the near green is on top: {c:?}");
    }

    /// `cargo test --release bench -- --ignored --nocapture`: milliseconds a frame, kernel against closures
    #[test]
    #[ignore]
    fn bench() {
        for name in ["globe", "bridge", "command-bridge", "station-screen", "mechanics"] {
            let dir = if name == "globe" { "models" } else { "testdata/library" };
            let s = Scene::load(&format!("{}/{dir}/{name}.scene.json", env!("CARGO_MANIFEST_DIR"))).unwrap();
            let b = s.bounds();
            let eye = add(b.center, [b.radius * 1.2, b.radius * 0.8, b.radius * 2.0]);
            let d = norm(sub(b.center, eye));
            let (w, h) = (320, 200); // 160 × 50 cells, twice as fine
            let cam = Camera::new(eye, d[0].atan2(-d[2]), d[1].asin(), 50.0 * DEG, w, h, 0.01);
            let mut times = [0.0; 2];
            for (i, kernel) in [false, true].into_iter().enumerate() {
                let t = std::time::Instant::now();
                for _ in 0..40 {
                    let mut img = Image::new(w, h, GROUND);
                    draw_scene_with(&s, &cam, &Look { outline: true, ..Default::default() }, &mut img, kernel);
                }
                times[i] = t.elapsed().as_secs_f64() * 1000.0 / 40.0;
            }
            let faces: usize = s.objects.iter().map(|o| o.mesh.faces.len()).sum();
            println!("{name:16} {faces:6} faces   closures {:6.2} ms   kernel {:6.2} ms", times[0], times[1]);
        }
    }

    /// `SPI3DERR_BIG=file.3draft cargo test --release big_scene -- --ignored --nocapture`: a big map in tiles, from the street
    #[test]
    #[ignore]
    fn big_scene() {
        let Ok(path) = std::env::var("SPI3DERR_BIG") else { return };
        let t = std::time::Instant::now();
        let s = Scene::load(&path).unwrap();
        let faces: usize = s.objects.iter().map(|o| o.mesh.faces.len()).sum();
        println!("load {:.0} ms, {} objects, {faces} faces", t.elapsed().as_secs_f64() * 1000.0, s.objects.len());
        let b = s.bounds();
        let (w, h) = (320, 200);
        for (label, eye, yaw, pitch) in [("street", add(b.center, [0.0, 2.0, 0.0]), 0.3, -0.05), ("above", add(b.center, [0.0, b.radius, b.radius]), 0.0, -0.6)] {
            let cam = Camera::new(eye, yaw, pitch, 60.0 * DEG, w, h, 0.05);
            let seen = s.objects.iter().filter(|o| { let (c, r) = sphere_of(&o.mesh.positions); sphere_visible(&cam, w as f64, h as f64, c, r) }).count();
            let t = std::time::Instant::now();
            for _ in 0..5 {
                let mut img = Image::new(w, h, GROUND);
                draw_scene_with(&s, &cam, &Look { outline: true, ..Default::default() }, &mut img, false);
            }
            println!("{label:7} {:7.1} ms a frame, {seen} of {} objects drawn", t.elapsed().as_secs_f64() * 1000.0 / 5.0, s.objects.len());
        }
    }

    #[test]
    fn near_clipping_keeps_the_floor() {
        // the eye stands on a big floor: the faces cut by the near plane still cover the lower half
        let mut s = Scene::empty("t");
        s.objects.push(Object::new("floor", Mesh::cube([100.0, 0.1, 100.0], [0.0, -0.05, 0.0], "grass", "#7d9b4e")));
        let cam = Camera::new([0.0, 1.0, 0.0], 0.0, 0.0, 60.0 * DEG, 40, 40, 0.05);
        let mut img = Image::new(40, 40, GROUND);
        draw_scene(&s, &cam, &Look::default(), &mut img);
        assert_eq!(img.at(20, 38).0, 0);
        assert_eq!(img.at(20, 2).0, -1);
    }
    #[test]
    fn fog_fades_far_surfaces_into_its_colour() {
        let mut img = Image::new(3, 1, GROUND);
        img.obj = vec![0, 0, -1];
        img.depth = vec![1.0, 1000.0, f32::INFINITY];
        img.rgb = vec![[200, 0, 0], [200, 0, 0], GROUND];
        fog_pass(&mut img, 100.0, [100, 150, 200]);
        assert!(img.rgb[0][0] > 195, "near stays: {:?}", img.rgb[0]);
        assert_eq!(img.rgb[1], [100, 150, 200], "far is fog");
        assert_eq!(img.rgb[2], GROUND, "nothing drawn there: untouched");
    }

    #[test]
    fn sphere_visible_skips_what_is_behind_aside_or_tiny() {
        let cam = Camera::new([0.0, 0.0, 10.0], 0.0, 0.0, 60.0 * DEG, 200, 100, 0.05);
        let ahead = add(cam.eye, mul(cam.f, 5.0));
        assert!(sphere_visible(&cam, 200.0, 100.0, ahead, 1.0), "ahead");
        assert!(!sphere_visible(&cam, 200.0, 100.0, sub(cam.eye, mul(cam.f, 5.0)), 1.0), "behind");
        assert!(!sphere_visible(&cam, 200.0, 100.0, add(ahead, mul(cam.r, 200.0)), 1.0), "far to the right");
        assert!(!sphere_visible(&cam, 200.0, 100.0, add(cam.eye, mul(cam.f, 1e6)), 0.01), "a speck");
        assert!(sphere_visible(&cam, 200.0, 100.0, add(cam.eye, mul(cam.f, 1e6)), 1e5), "far but big");
        // culling changes nothing on the picture: a row of boxes, half of them off to the side
        let mut s = Scene::empty("row");
        for i in 0..20 {
            let m = crate::mesh::Mesh::cube([1.0, 1.0, 1.0], [i as f64 * 3.0 - 30.0, 0.0, 0.0], "", "#c08040");
            s.objects.push(crate::scene::Object::new(&format!("b{i}"), m));
        }
        let cam = Camera::new([0.0, 0.0, 12.0], 0.0, 0.0, 50.0 * DEG, 80, 60, 0.05);
        let mut img = Image::new(80, 60, [0, 0, 0]);
        draw_scene_with(&s, &cam, &Look::default(), &mut img, false);
        let seen: std::collections::HashSet<i32> = img.obj.iter().copied().filter(|&o| o >= 0).collect();
        let culled: Vec<usize> = (0..20).filter(|&i| !sphere_visible(&cam, 80.0, 60.0, sphere_of(&s.objects[i].mesh.positions).0, sphere_of(&s.objects[i].mesh.positions).1)).collect();
        assert!(!culled.is_empty(), "some boxes are off the picture");
        assert!(culled.iter().all(|i| !seen.contains(&(*i as i32))), "none of the skipped ones would have shown");
    }
}
