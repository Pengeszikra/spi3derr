// The screen: the picture (two pixels a cell, ▀), what is drawn over it (the target's ticks, the selection, the edit
// mode's points and lines, the turn's ring), the store pane on the left, the palette on the right, the status line and
// the Enter box under it; or the help in place of all that.
use crate::app::{App, Frame, Kind, Line, Overlay, Scope, Tgt};
use crate::edit::{self, Mode, Xf};
use crate::math::*;
use crate::render::{self, Camera, Image, Look, GROUND};
use crate::term::{Cell, Grid};
use std::time::Instant;

const SS: usize = 2;
const BAR: [u8; 3] = [24, 26, 30];
const BOX: [u8; 3] = [52, 56, 62];
const TEXT: [u8; 3] = [220, 222, 214];
const DIM: [u8; 3] = [130, 134, 140];
const TEAL: [u8; 3] = [47, 191, 201];
const BLUE: [u8; 3] = [77, 171, 247];
/// the selection's one box (Spider Paint's #b266ff) and the entered group's frame
const PURPLE: [u8; 3] = [178, 102, 255];
const SCOPE: [u8; 3] = [255, 212, 59];
const ORANGE: [u8; 3] = [255, 160, 60];
const PANEL: [u8; 3] = [22, 24, 28];

fn axis_rgb(c: char) -> [u8; 3] {
    match c {
        'x' => [235, 85, 85],
        'y' => [110, 215, 110],
        'z' => [90, 145, 255],
        'n' => [235, 205, 90],
        _ => [225, 225, 225],
    }
}

/// A colour no overlay draws with: the finer overlay layer's blank.
const SENT: [u8; 3] = [1, 0, 1];

fn put(img: &mut Image, x: i64, y: i64, c: [u8; 3]) {
    let t = &mut img.touched;
    let h = img.pen / 2;
    t[0] = t[0].min(x - h);
    t[1] = t[1].min(y - h);
    t[2] = t[2].max(x - h + img.pen);
    t[3] = t[3].max(y - h + img.pen);
    if img.pen <= 1 {
        if x >= 0 && y >= 0 && (x as usize) < img.w && (y as usize) < img.h {
            img.rgb[y as usize * img.w + x as usize] = c;
        }
        return;
    }
    let h = img.pen / 2;
    for yy in y - h..y - h + img.pen {
        for xx in x - h..x - h + img.pen {
            if xx >= 0 && yy >= 0 && (xx as usize) < img.w && (yy as usize) < img.h {
                img.rgb[yy as usize * img.w + xx as usize] = c;
            }
        }
    }
}

/// A line in picture pixels (Bresenham); with `depth`, only where nothing nearer hides it.
pub(crate) fn line(img: &mut Image, a: (f64, f64, f64), b: (f64, f64, f64), c: [u8; 3], depth: bool) {
    let (mut x0, mut y0) = (a.0.floor() as i64, a.1.floor() as i64);
    let (x1, y1) = (b.0.floor() as i64, b.1.floor() as i64);
    if (x0 - x1).abs() > 8000 || (y0 - y1).abs() > 8000 {
        return;
    }
    let (dx, dy) = ((x1 - x0).abs(), -(y1 - y0).abs());
    let (sx, sy) = (if x0 < x1 { 1 } else { -1 }, if y0 < y1 { 1 } else { -1 });
    let mut err = dx + dy;
    let n = (dx.max(-dy)).max(1) as f64;
    let mut k = 0.0;
    loop {
        let ok = !depth || {
            let t = k / n;
            // 1/z is linear on the screen
            let z = 1.0 / ((1.0 - t) / a.2 + t / b.2);
            x0 < 0 || y0 < 0 || x0 as usize >= img.w || y0 as usize >= img.h || z as f32 <= img.depth[y0 as usize * img.w + x0 as usize] * 1.04 + 1e-4
        };
        if ok {
            put(img, x0, y0, c);
        }
        if x0 == x1 && y0 == y1 {
            break;
        }
        let e2 = 2 * err;
        if e2 >= dy {
            err += dy;
            x0 += sx;
        }
        if e2 <= dx {
            err += dx;
            y0 += sy;
        }
        k += 1.0;
    }
}

/// A world line, cut at the near plane.
pub(crate) fn wline(img: &mut Image, cam: &Camera, a: V3, b: V3, c: [u8; 3], depth: bool) {
    let (mut va, mut vb) = (cam.to_view(a), cam.to_view(b));
    if va[2] < cam.near && vb[2] < cam.near {
        return;
    }
    if va[2] < cam.near {
        va = lerp(va, vb, (cam.near - va[2]) / (vb[2] - va[2]));
    } else if vb[2] < cam.near {
        vb = lerp(vb, va, (cam.near - vb[2]) / (va[2] - vb[2]));
    }
    let p = |v: V3| (cam.cx + v[0] / v[2] * cam.k, cam.cy - v[1] / v[2] * cam.k, v[2]);
    line(img, p(va), p(vb), c, depth);
}

/// Corner ticks round a box of pixels.
fn ticks(img: &mut Image, x0: f64, y0: f64, x1: f64, y1: f64, c: [u8; 3], s: f64) {
    let l = ((x1 - x0).min(y1 - y0) / 4.0).clamp(2.0 * s, 12.0 * s);
    for (cx, cy, sx, sy) in [(x0, y0, 1.0, 1.0), (x1, y0, -1.0, 1.0), (x0, y1, 1.0, -1.0), (x1, y1, -1.0, -1.0)] {
        line(img, (cx, cy, 1.0), (cx + sx * l, cy, 1.0), c, false);
        line(img, (cx, cy, 1.0), (cx, cy + sy * l * 1.0, 1.0), c, false);
    }
}

/// The screen box of an object (None: behind the eye).
fn screen_box(cam: &Camera, b: &crate::mesh::Bounds) -> Option<(f64, f64, f64, f64)> {
    let mut r = (f64::INFINITY, f64::INFINITY, f64::NEG_INFINITY, f64::NEG_INFINITY);
    for k in 0..8 {
        let p = [if k & 1 == 0 { b.min[0] } else { b.max[0] }, if k & 2 == 0 { b.min[1] } else { b.max[1] }, if k & 4 == 0 { b.min[2] } else { b.max[2] }];
        let (x, y, z) = cam.project(p);
        if z <= cam.near {
            return None;
        }
        r = (r.0.min(x), r.1.min(y), r.2.max(x), r.3.max(y));
    }
    Some((r.0 - 1.0, r.1 - 1.0, r.2 + 1.0, r.3 + 1.0))
}

fn fit(s: &str, n: usize) -> String {
    let c: Vec<char> = s.chars().collect();
    if c.len() > n {
        let mut t: String = c[..n.saturating_sub(1)].iter().collect();
        t.push('…');
        t
    } else {
        format!("{s}{}", " ".repeat(n - c.len()))
    }
}

/// A speed (m/s) in km/h: "4.3 km/h", "54 km/h" (the sign kept).
pub fn kmh(v: f64) -> String {
    let k = v * 3.6;
    if k.abs() < 10.0 {
        format!("{k:.1} km/h")
    } else {
        format!("{k:.0} km/h")
    }
}

/// A distance in metres as it reads best: "7.5 m", "380 m", "2.35 km".
pub fn metres(d: f64) -> String {
    if d < 10.0 {
        format!("{d:.1} m")
    } else if d < 1000.0 {
        format!("{d:.0} m")
    } else if d < 10000.0 {
        format!("{:.2} km", d / 1000.0)
    } else {
        format!("{:.1} km", d / 1000.0)
    }
}

fn short(v: f64) -> String {
    let a = v.abs();
    if a >= 1e9 {
        format!("{:.1}G", v / 1e9)
    } else if a >= 1e6 {
        format!("{:.1}M", v / 1e6)
    } else if a >= 1e3 {
        format!("{:.1}k", v / 1e3)
    } else if a >= 10.0 {
        format!("{v:.1}")
    } else {
        format!("{v:.2}")
    }
}

/// An image into cells: ▀ with the upper pixel as the letter's colour, the lower one as the cell's.
pub fn blit(g: &mut Grid, img: &Image, x0: usize, y0: usize) {
    for cy in 0..img.h / 2 {
        for x in 0..img.w {
            let top = img.rgb[(cy * 2) * img.w + x];
            let bot = img.rgb[(cy * 2 + 1) * img.w + x];
            g.set(x0 + x, y0 + cy, Cell { fg: top, bg: bot, ch: '▀', bold: false });
        }
    }
}

/// The grid as text lines (--once, a pipe).
pub fn lines_of(g: &Grid) -> Vec<String> {
    (0..g.h)
        .map(|y| {
            let mut s = String::new();
            let (mut fg, mut bg) = (None, None);
            for x in 0..g.w {
                let c = g.get(x, y);
                if fg != Some(c.fg) {
                    s.push_str(&format!("\x1b[38;2;{};{};{}m", c.fg[0], c.fg[1], c.fg[2]));
                    fg = Some(c.fg);
                }
                if bg != Some(c.bg) {
                    s.push_str(&format!("\x1b[48;2;{};{};{}m", c.bg[0], c.bg[1], c.bg[2]));
                    bg = Some(c.bg);
                }
                s.push(c.ch);
            }
            s.push_str("\x1b[0m");
            s
        })
        .collect()
}

impl App {
    pub fn store_width(&self, cols: usize) -> usize {
        if self.store_open {
            (cols * 34 / 100).clamp(22, 52).min(cols.saturating_sub(10))
        } else {
            0
        }
    }

    /// The whole screen for a terminal `cols` × `rows`.
    pub fn draw(&mut self, cols: usize, rows: usize) -> Grid {
        self.size = (cols, rows);
        self.derive();
        let mut g = Grid::new(cols, rows, GROUND);
        if rows < 3 || cols < 10 {
            return g;
        }
        if self.help_on {
            self.help.draw(&mut g, 0, rows - 1);
            self.bottom_line(&mut g);
            return g;
        }
        // the status line on top (over the picture's first row), the bottom line (over its last) only while it has something
        // to show
        let sw = self.store_width(cols);
        let ph = self.picture_rows(rows);
        let pw = cols - sw;
        self.pic_rect = (sw, 0, pw, ph);
        self.picture(&mut g, sw, pw, ph);
        if self.palette_open {
            self.palette_panel(&mut g, sw, pw, ph);
        }
        if sw > 0 {
            self.store_pane(&mut g, sw, ph - usize::from(self.bottom_shown()));
        }
        if self.player.is_some() {
            self.captions(&mut g, sw, pw, ph);
        }
        if !self.zen && !self.in_demo() {
            self.status_line(&mut g, sw, 0);
        }
        self.spot_bar(&mut g, sw);
        self.hud_text(&mut g, sw);
        self.gg_text(&mut g, sw);
        if self.picker.is_some() {
            self.picker_panel(&mut g, cols, rows - 1);
        }
        if self.bottom_shown() {
            self.bottom_line(&mut g);
        }
        g
    }

    /// What the materials make of the objects, as they stand now (coarser for what is being dragged).
    pub fn derive(&mut self) {
        let light = match (&self.tool, &self.gg) {
            (Some(t), _) => match &t.scope {
                Scope::Objects(v) => v.clone(),
                Scope::Points(o, _) => vec![*o],
            },
            (_, Some(g)) if g.drag.is_some() => g.objs.clone(),
            _ => vec![],
        };
        self.scene.derive(&light);
    }

    /// The scene list over the picture: the built-in models and the model library, found by typing.
    fn picker_panel(&mut self, g: &mut Grid, cols: usize, rows: usize) {
        let list = self.picker_list();
        let total = self.picker_entries().len();
        let w = cols.saturating_sub(4).min(96).max(20.min(cols));
        let h = rows.saturating_sub(2).max(5.min(rows));
        let x0 = (cols - w) / 2;
        let y0 = (rows - h) / 2;
        let Some(p) = self.picker.as_mut() else { return };
        g.fill(x0, y0, w, h, PANEL);
        let title = match &p.import {
            Some(ip) => match &ip.browse {
                crate::app::Browse::Sources => format!(" import: the sources · {} of {} · Enter: its categories · Esc · (or /import words, /import pdb:1BNA)", list.len(), total),
                crate::app::Browse::Categories { source, .. } => format!(" import: {source} · its categories · {} of {} · type to narrow · Enter: its models · Esc back", list.len(), total),
                crate::app::Browse::Models { .. } => format!(" import: {} · {} of {} · type to narrow · Enter puts it down at the cross · Esc back", ip.words, list.len(), total),
                crate::app::Browse::Search => format!(" import: {} · {} of {} · type to narrow · ↑ ↓ PgUp PgDn · Enter puts it down at the cross · Esc", ip.words, list.len(), total),
            },
            None => format!(" {} · {} of {} · type to find · ↑ ↓ PgUp PgDn · Enter {} · Esc", if p.merge { "merge a scene" } else { "load a scene" }, list.len(), total, if p.merge { "adds it" } else { "opens it" }),
        };
        g.text(x0, y0, &fit(&title, w), TEXT, [24, 70, 74], w);
        let find = format!(" find: {}", p.q);
        g.text(x0, y0 + 1, &fit(&find, w), if p.q.is_empty() { DIM } else { TEXT }, PANEL, w);
        g.set(x0 + find.chars().count().min(w - 1), y0 + 1, Cell { fg: PANEL, bg: [230, 196, 120], ch: ' ', bold: false });
        let list_h = h.saturating_sub(3);
        p.at = p.at.min(list.len().saturating_sub(1));
        if p.at < p.top {
            p.top = p.at;
        }
        if list_h > 0 && p.at >= p.top + list_h {
            p.top = p.at + 1 - list_h;
        }
        let name_w = (w / 3).clamp(10, 30);
        for row in 0..list_h {
            let Some(e) = list.get(p.top + row) else { break };
            let on = p.top + row == p.at;
            let (fg, bg) = if on { ([4, 20, 36], BLUE) } else { (TEXT, PANEL) };
            let y = y0 + 2 + row;
            g.fill(x0, y, w, 1, bg);
            let size = if e.bytes > 0 { if e.bytes >= 1 << 20 { format!("{:.1} MB", e.bytes as f64 / 1048576.0) } else { format!("{} kB", (e.bytes + 1023) / 1024) } } else { String::new() };
            let tail = format!("{:>9} {:>8}", e.kind, size);
            let label = if e.label == e.value { String::new() } else { e.label.clone() };
            let room = w.saturating_sub(name_w + tail.chars().count() + 4);
            g.text(x0, y, &format!(" {} {}", fit(&e.value, name_w), fit(&label, room)), fg, bg, w);
            let kind_fg = if on { fg } else if e.file.is_none() { TEAL } else { DIM };
            g.text(x0 + w - tail.chars().count() - 1, y, &tail, kind_fg, bg, tail.chars().count());
        }
        if list.is_empty() {
            g.text(x0, y0 + 2, &fit(" nothing found", w), DIM, PANEL, w);
        }
        let state = match self.picker.as_ref().and_then(|p| p.import.as_ref()) {
            Some(ip) if !ip.errors.is_empty() => format!(" free models, low-poly first · not reached: {}", ip.errors.iter().map(|(s, e)| format!("{s} ({e})")).collect::<Vec<_>>().join(" · ")),
            Some(_) => " free models (OmniMod: Kenney + KayKit, 3DAssets.dev, Grab3D), low-poly first · geometry and colours only".to_string(),
            None if self.library_state.is_empty() => " built-in models".to_string(),
            None => format!(" built-in models + {}", self.library_state),
        };
        g.text(x0, y0 + h - 1, &fit(&state, w), DIM, [34, 37, 43], w);
    }

    pub fn look(&self) -> Look {
        let n = self.scene.objects.len();
        let mut look = Look { outline: self.outline, unlit: !self.scene.light, glow: self.scene.glow, fog: self.scene.fog, fog_rgb: self.backdrop(), ..Default::default() };
        if let Some(e) = &self.edit {
            look.active = Some(e.obj);
            if e.mode == Mode::Faces {
                look.faces = e.sel.faces.clone();
            }
        }
        // (out of Q the objects keep their own colours, as in spider-paint: the selection and the target show as corner
        // ticks, the pointer as the cursor on the surface. Tinting the object under the pointer repainted the whole globe
        // each time the pointer crossed from land to sea, and the terminal could not keep up)
        if let Some(s) = self.solo {
            look.hidden = (0..n).map(|i| i != s).collect();
        }
        // Q: what comes nearer to the eye than the edited object is not drawn (only its lines, in the overlays)
        let fore = self.fore_objects();
        if !fore.is_empty() {
            if look.hidden.len() != n {
                look.hidden = vec![false; n];
            }
            for i in fore {
                look.hidden[i] = true;
            }
        }
        look
    }

    /// Behind the scene: the background colour (black while the light is off, as in spider-paint), else the theme's ground.
    pub fn backdrop(&self) -> [u8; 3] {
        if !self.scene.light { [0, 0, 0] } else { self.scene.background.unwrap_or(GROUND) }
    }

    fn picture(&mut self, g: &mut Grid, x0: usize, pw: usize, ph: usize) {
        // a window (gpu): the picture for the pointer is pick_scale times finer than the cells, and it is not shown
        let ps = if self.gpu { self.pick_scale.max(1) } else { 1 };
        let (w, h) = (pw * ps, ph * 2 * ps);
        if w == 0 || h == 0 {
            return;
        }
        // while the camera moves the picture is drawn once a pixel (twice as many frames); still, twice as fine and averaged
        let ss = if self.fast || self.gpu { 1 } else { SS };
        // (in the car the eye is 1.3 m above the road: the near plane must not cut the bonnet's view of the kerb)
        let near = if self.car.is_some() { 0.05 } else { (self.unit * 0.005).max(1e-5) };
        let mut cam = Camera::new(self.cam.eye, self.cam.yaw, self.cam.pitch, self.lens(w as f64, h as f64), w * ss, h * ss, near);
        (cam.r, cam.u, _) = self.cam.basis();
        let fcam = cam.scaled(1.0 / ss as f64);
        // when only the pointer moved (the same view, the same scene, the same sharpness) the picture is the last one: a
        // window's picture for the pointer, and the terminal's whole picture (the cursor and the overlays go on a copy)
        let key = self.frame_key(w, h).map(|k| k ^ (ss as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15));
        let img = match (key, &self.frame_base) {
            (Some(k), Some((k0, base))) if k == *k0 => base.clone(),
            // a window while the view moves: the GPU draws it; the picture for the pointer waits until the view stands (on a
            // big map it costs a whole software frame)
            _ if self.gpu && self.fast => Image::new(w, h, self.backdrop()),
            _ => {
                let mut big = Image::new(w * ss, h * ss, self.backdrop());
                if let Some(sky) = &self.scene.sky {
                    render::draw_sky(&sky.points, &cam, &mut big, ss);
                }
                render::draw_scene(&self.scene, &cam, &Look { plain: self.gpu, ..self.look() }, &mut big);
                let img = render::downsample(&big, ss);
                self.frame_base = key.map(|k| (k, img.clone()));
                img
            }
        };
        let k = if self.gpu { self.over_k.max(1) } else { 1 };
        if self.gpu {
            // the overlays' own layer, k × k pixels a picture pixel: blank (SENT) where the last frame drew, the picture's depth
            // spread over it where the edit mode tests it
            let (bw, bh) = (img.w * k, img.h * k);
            let mut big = self.over_buf.take().filter(|b| b.w == bw && b.h == bh).unwrap_or_else(|| Image::new(bw, bh, SENT));
            let t = big.touched;
            if t[2] > t[0] {
                for y in t[1].max(0) as usize..(t[3] as usize).min(bh) {
                    big.rgb[y * bw + t[0].max(0) as usize..y * bw + (t[2] as usize).min(bw)].fill(SENT);
                }
            }
            big.touched = [i64::MAX, i64::MAX, i64::MIN, i64::MIN];
            if self.edit.is_some() {
                for y in 0..bh {
                    for x in 0..bw {
                        big.depth[y * bw + x] = img.depth[(y / k) * img.w + x / k];
                    }
                }
                big.deep = true;
            } else if big.deep {
                big.depth.fill(f32::INFINITY);
                big.deep = false;
            }
            big.pen = ((k as i64 + 4) / 9).max(1);
            self.over_frame = Some(Frame { img: big, cam: fcam.scaled(k as f64), x0 });
        }
        self.frame = Some(Frame { img, cam: fcam, x0 });
        self.overlays();
        // the HUD's rims, on the same layer as the overlays
        if self.hud.on {
            let k = if self.gpu && self.over_frame.is_some() { self.over_k.max(1) } else { 1 };
            let mut fr = self.over_take(k);
            self.hud_rims(&mut fr.img);
            self.over_put(fr, k);
        }
        if let Some(of) = self.over_frame.take() {
            // only the box the overlays drew in goes to the window
            let t = of.img.touched;
            let (bw, bh) = (of.img.w as i64, of.img.h as i64);
            let (tx0, ty0, tx1, ty1) = (t[0].clamp(0, bw), t[1].clamp(0, bh), t[2].clamp(0, bw), t[3].clamp(0, bh));
            let (sw, sh) = ((tx1 - tx0).max(0) as usize, (ty1 - ty0).max(0) as usize);
            let mut rgba = vec![0u8; sw * sh * 4];
            for y in 0..sh {
                for x in 0..sw {
                    let c = of.img.rgb[(ty0 as usize + y) * of.img.w + tx0 as usize + x];
                    if c != SENT {
                        rgba[(y * sw + x) * 4..(y * sw + x) * 4 + 4].copy_from_slice(&[c[0], c[1], c[2], 255]);
                    }
                }
            }
            self.overlay = Some(Overlay { w: of.img.w, h: of.img.h, x: tx0 as usize, y: ty0 as usize, sw, sh, rgba });
            self.over_buf = Some(of.img);
        }
        if self.gpu {
            for y in 0..ph {
                for x in 0..pw {
                    g.set(x0 + x, y, Cell { fg: GROUND, bg: GROUND, ch: '\0', bold: false });
                }
            }
        } else {
            let fr = self.frame.as_ref().unwrap();
            blit(g, &fr.img, x0, 0);
        }
    }

    /// What the picture for the pointer depends on (the view, its size, the scene as it stands, what is shown); None: draw it
    /// every time (a tool, the edit mode, a story, a brush: they change it as the pointer moves).
    fn frame_key(&self, w: usize, h: usize) -> Option<u64> {
        use std::hash::{Hash, Hasher};
        if self.tool.is_some() || self.edit.is_some() || self.playing() || self.brush.is_some() || self.preview.is_some() || self.gg.as_ref().is_some_and(|g| g.drag.is_some()) {
            return None;
        }
        let mut s = std::collections::hash_map::DefaultHasher::new();
        for v in [self.cam.eye[0], self.cam.eye[1], self.cam.eye[2], self.cam.yaw, self.cam.pitch, self.cam.fov, self.cam.roll, self.scene.fog] {
            v.to_bits().hash(&mut s);
        }
        (w, h, &self.scene.name, self.scene.objects.len(), self.scene.face_count(), self.edits).hash(&mut s);
        (self.outline, self.scene.light, self.scene.glow, self.scene.background, self.solo, self.player.is_some(), self.sp_lens).hash(&mut s);
        // (what O makes see-through, and the materials as they stand: the palette's colours and surfaces)
        for (i, o) in self.scene.objects.iter().enumerate() {
            if o.ghost {
                i.hash(&mut s);
            }
        }
        for m in &self.scene.palette {
            (&m.name, &m.color, m.metal.to_bits(), m.rough.to_bits(), m.alpha.to_bits(), m.emit.to_bits(), m.soft.to_bits()).hash(&mut s);
            (m.thick.to_bits(), m.frame, m.organic, m.blend.to_bits(), m.curve.to_bits(), m.curve_res.to_bits()).hash(&mut s);
            if let Some(p) = m.proc() {
                (p.kind, p.seed, p.scale.to_bits(), p.amount.to_bits(), p.edge.to_bits()).hash(&mut s);
            }
        }
        Some(s.finish())
    }

    /// Where the overlays draw: the picture itself, or (a window, over_k > 1) a finer layer of their own, k × k pixels a
    /// picture pixel, so the cursor and the ticks are sharp; the picture stays where it is for the pointer.
    fn over_take(&mut self, k: usize) -> Frame {
        if k > 1 { self.over_frame.take().unwrap() } else { self.frame.take().unwrap() }
    }
    fn over_put(&mut self, fr: Frame, k: usize) {
        if k > 1 { self.over_frame = Some(fr) } else { self.frame = Some(fr) }
    }

    fn overlays(&mut self) {
        let k = if self.gpu && self.over_frame.is_some() { self.over_k.max(1) } else { 1 };
        let kf = k as f64;
        // (what needs the picture for the pointer, before the picture is taken to draw on)
        let blade = self.blade_pose();
        let mut fr = self.over_take(k);
        let cam = fr.cam;
        let img = &mut fr.img;
        // the entered group (yellow ticks round all of it), the selection (ONE purple box of ticks round all that is
        // selected: a box an object hid the model itself) and the target (blue ticks round its whole group)
        if !self.scope.is_empty() && self.edit.is_none() {
            let inside: Vec<usize> = (0..self.scene.objects.len()).filter(|&i| self.in_scope(i)).collect();
            if let Some((a, b, c, d)) = self.bounds_of(&inside).and_then(|bb| screen_box(&cam, &bb)) {
                ticks(img, a - 5.0 * kf, b - 5.0 * kf, c + 5.0 * kf, d + 5.0 * kf, SCOPE, kf);
            }
        }
        if let Some((a, b, c, d)) = self.bounds_of(&self.sel).and_then(|bb| screen_box(&cam, &bb)) {
            ticks(img, a - kf, b - kf, c + kf, d + kf, PURPLE, kf);
        }
        match self.target {
            Some(Tgt::Obj(i)) if self.edit.is_none() => {
                if let Some((a, b, c, d)) = self.unit_bounds(i).and_then(|bb| screen_box(&cam, &bb)) {
                    ticks(img, a - 3.0 * kf, b - 3.0 * kf, c + 3.0 * kf, d + 3.0 * kf, BLUE, kf);
                }
            }
            Some(t @ (Tgt::Sky(_) | Tgt::Pin)) => {
                if let Some(p) = self.tgt_pos(t) {
                    let (x, y, z) = cam.project(p);
                    if z > 0.0 {
                        ticks(img, x - 6.0 * kf, y - 6.0 * kf, x + 6.0 * kf, y + 6.0 * kf, BLUE, kf);
                    }
                }
            }
            _ => {}
        }
        // Q: the objects nearer to the eye than the edited one, as thin pale lines (their solids are not drawn)
        if self.edit.is_some() {
            let mut left = 60000usize;
            for i in self.fore_objects() {
                let m = &self.scene.objects[i].mesh;
                let ls = edit::lines(m);
                if ls.len() > left {
                    continue;
                }
                left -= ls.len();
                for l in &ls {
                    wline(img, &cam, m.positions[l.0 as usize], m.positions[l.1 as usize], [118, 124, 132], false);
                }
            }
        }
        // edges and points with a material and no thickness: thin lines and dots
        let pal = crate::thick::pal_of(&self.scene.palette);
        for (i, o) in self.scene.objects.iter().enumerate() {
            if (o.mesh.edges.is_empty() && o.mesh.points.is_empty()) || self.solo.is_some_and(|s| s != i) {
                continue;
            }
            let (ls, dots) = crate::thick::marks(&o.mesh, &pal);
            for (a, b, c) in ls {
                wline(img, &cam, a, b, c, true);
            }
            for (p, c) in dots {
                let (x, y, z) = cam.project(p);
                if z > cam.near {
                    put(img, x.floor() as i64, y.floor() as i64, c);
                }
            }
        }
        // the edit mode: points (1) and lines (2), the selected ones orange, the one under the pointer white
        if let Some(e) = &self.edit {
            if let Some(o) = self.scene.objects.get(e.obj) {
                let m = &o.mesh;
                let hover = self.mouse.and_then(|_| self.aim_px());
                match e.mode {
                    Mode::Points if m.positions.len() <= 40000 => {
                        for (i, p) in m.positions.iter().enumerate() {
                            let (x, y, z) = cam.project(*p);
                            if z <= cam.near {
                                continue;
                            }
                            let sel = e.sel.points.contains(&(i as u32));
                            let (xi, yi) = (x.floor() as i64, y.floor() as i64);
                            let seen = xi >= 0 && yi >= 0 && (xi as usize) < img.w && (yi as usize) < img.h && z as f32 <= img.depth[yi as usize * img.w + xi as usize] * 1.01 + 1e-4;
                            let ki = k as i64;
                            let near = hover.is_some_and(|(hx, hy)| (hx as i64 * ki + ki / 2 - xi).abs() <= ki && (hy as i64 * ki + ki / 2 - yi).abs() <= ki);
                            let c = if sel { ORANGE } else if near { [255, 255, 255] } else if seen { [190, 192, 186] } else { [90, 92, 88] };
                            put(img, xi, yi, c);
                            if sel {
                                put(img, xi + img.pen, yi, c);
                                put(img, xi, yi + img.pen, c);
                            }
                        }
                    }
                    Mode::Lines => {
                        let ls = edit::lines(m);
                        if ls.len() <= 60000 {
                            for l in &ls {
                                if !e.sel.lines.contains(l) {
                                    wline(img, &cam, m.positions[l.0 as usize], m.positions[l.1 as usize], [150, 156, 150], true);
                                }
                            }
                        }
                        // (the selected lines thicker in a window: the overlay layer is finer than the cells)
                        let pen = img.pen;
                        if k > 1 {
                            img.pen = (pen * 2).max(2);
                        }
                        for l in &e.sel.lines {
                            wline(img, &cam, m.positions[l.0 as usize], m.positions[l.1 as usize], ORANGE, false);
                        }
                        img.pen = pen;
                    }
                    // (3 on a mesh its materials make something else of: the mesh itself as thin lines, the picked faces' orange)
                    Mode::Faces if o.solid.is_some() && m.faces.len() <= 20000 => {
                        for l in edit::lines(m) {
                            wline(img, &cam, m.positions[l.0 as usize], m.positions[l.1 as usize], [112, 118, 114], false);
                        }
                        for l in edit::lines_of(m, e.mode, &e.sel) {
                            wline(img, &cam, m.positions[l.0 as usize], m.positions[l.1 as usize], ORANGE, false);
                        }
                    }
                    _ => {}
                }
            }
        }
        // VV: the sketch, the preview, the virtual sphere
        self.vv_marks(&mut fr.img, &cam);
        self.blade_marks(&mut fr.img, &cam, blade);
        let iw = fr.img.w;
        self.gg_marks(&mut fr.img, &cam, iw);
        self.over_put(fr, k);
        // a tool: the ring of a turn, the axis of a move or a sizing
        if let Some(t) = self.tool.clone() {
            let (xf, _) = self.tool_xf(0);
            let mut fr = self.over_take(k);
            let img = &mut fr.img;
            match (t.kind, xf) {
                (Kind::Turn, Xf::Turn(p, a, ang)) => {
                    let c = axis_rgb(t.axis.unwrap_or('v'));
                    let r = match t.scope {
                        Scope::Objects(_) => t.radius * 1.15,
                        Scope::Points(..) => t.radius.max(self.unit) * 1.3,
                    };
                    let e1 = norm(if a[1].abs() < 0.9 { cross(a, [0.0, 1.0, 0.0]) } else { cross(a, [1.0, 0.0, 0.0]) });
                    let e2 = cross(a, e1);
                    let at = |th: f64| add(p, add(mul(e1, r * th.cos()), mul(e2, r * th.sin())));
                    let dim = [c[0] / 2, c[1] / 2, c[2] / 2];
                    for k in 0..72 {
                        let (t0, t1) = (k as f64 / 72.0 * std::f64::consts::TAU, (k + 1) as f64 / 72.0 * std::f64::consts::TAU);
                        wline(img, &cam, at(t0), at(t1), dim, false);
                    }
                    // the swept arc, bright, and the spokes from where it started to where it is
                    let steps = ((ang.abs() / DEG) / 5.0).ceil().max(1.0) as usize;
                    for k in 0..steps {
                        let (t0, t1) = (ang * k as f64 / steps as f64, ang * (k + 1) as f64 / steps as f64);
                        wline(img, &cam, at(t0), at(t1), c, false);
                    }
                    wline(img, &cam, p, at(0.0), dim, false);
                    wline(img, &cam, p, at(ang), c, false);
                    wline(img, &cam, sub(p, mul(a, r * 0.3)), add(p, mul(a, r * 0.3)), c, false);
                }
                (Kind::Grab | Kind::Size, _) => {
                    if let Some(ch) = t.axis {
                        let a = self.axis_vec(ch);
                        let r = t.radius * 4.0 + self.unit * 10.0;
                        let p = match xf {
                            Xf::Move(d) => add(t.center, d),
                            Xf::Size(c, _) => c,
                            Xf::Turn(c, _, _) => c,
                        };
                        wline(img, &cam, sub(p, mul(a, r)), add(p, mul(a, r)), axis_rgb(ch), false);
                    }
                }
                _ => {}
            }
            self.over_put(fr, k);
        }
        // the cursor, as in spider-paint (3Draft's crosshair): a ring and a cross lying on the surface under the pointer (or
        // the middle), turned to the face; over nothing (or a star) a small cross on the screen
        // (not over a story's film while its camera drives the view)
        if !self.zen && !self.player.as_ref().is_some_and(|p| p.cam) {
            let on = self.aim_hit().filter(|h| h.0 >= 0).and_then(|(o, f, p)| {
                let ob = self.scene.objects.get(o as usize)?.shown();
                let face = ob.faces.get(f as usize)?;
                let world: Vec<V3> = ob.face_points(face);
                if world.len() < 3 {
                    return None;
                }
                let n = norm(crate::mesh::newell(&world));
                let t1 = norm(sub(world[1], world[0]));
                let t2 = norm(cross(n, t1));
                let away = len(sub(p, cam.eye));
                let own = ob.bounds().radius;
                let r = (self.scene.bounds().radius * 0.07).min(away * 0.03).min((own * 0.5).max(away * 0.004));
                // a terminal pixel is big: never smaller than 5 of them across the ring's radius, nor bigger than 14
                let depth = dot(sub(p, cam.eye), cam.f).max(1e-9);
                let pk = cam.k / kf; // (the picture's pixels, not the finer layer's)
                let r = r.clamp(5.0 * depth / pk, 14.0 * depth / pk);
                Some((p, t1, t2, r))
            });
            let plain = if self.mouse.is_none() { self.aim_px() } else { None };
            let mut fr = self.over_take(k);
            if let Some((p, t1, t2, r)) = on {
                let at = |a: f64, b: f64| add(p, add(mul(t1, a * r), mul(t2, b * r)));
                const CURSOR: [u8; 3] = [92, 200, 218];
                for (a, b) in [((-1.7, 0.0), (-0.4, 0.0)), ((0.4, 0.0), (1.7, 0.0)), ((0.0, -1.7), (0.0, -0.4)), ((0.0, 0.4), (0.0, 1.7))] {
                    wline(&mut fr.img, &cam, at(a.0, a.1), at(b.0, b.1), CURSOR, false);
                }
                for i in 0..32 {
                    let (u, v) = (i as f64 / 32.0 * std::f64::consts::TAU, (i + 1) as f64 / 32.0 * std::f64::consts::TAU);
                    wline(&mut fr.img, &cam, at(u.cos(), u.sin()), at(v.cos(), v.sin()), CURSOR, false);
                }
            } else if let Some((x, y)) = plain {
                let ki = k as i64;
                let (x, y) = (x as i64 * ki + ki / 2, y as i64 * ki + ki / 2);
                for d in ki..3 * ki {
                    for (dx, dy) in [(d, 0), (-d, 0), (0, d), (0, -d)] {
                        put(&mut fr.img, x + dx, y + dy, [200, 200, 196]);
                    }
                }
            }
            self.over_put(fr, k);
        }
    }

    /// A story's captions at the moment, under the picture (wrapped, the newest lines kept), large enough to read.
    fn captions(&self, g: &mut Grid, x0: usize, w: usize, bottom: usize) {
        let Some(p) = &self.player else { return };
        let width = w.saturating_sub(8).max(10);
        let mut lines: Vec<(String, bool)> = vec![];
        for c in p.story.cues_at(p.t) {
            let chapter = c.channel == "chapter";
            let mut line = String::new();
            for word in c.text.split_whitespace() {
                if !line.is_empty() && line.chars().count() + 1 + word.chars().count() > width {
                    lines.push((std::mem::take(&mut line), chapter));
                }
                if !line.is_empty() {
                    line.push(' ');
                }
                line.push_str(word);
            }
            if !line.is_empty() {
                lines.push((line, chapter));
            }
        }
        let keep = lines.len().saturating_sub(5);
        let lines = &lines[keep..];
        for (i, (l, chapter)) in lines.iter().enumerate() {
            let y = (bottom + i).saturating_sub(lines.len() + 1);
            let n = l.chars().count() + 2;
            let x = x0 + w.saturating_sub(n) / 2;
            g.text(x, y, &format!(" {l} "), if *chapter { [230, 196, 120] } else { TEXT }, [10, 12, 16], n);
        }
    }

    fn status_line(&self, g: &mut Grid, x0: usize, y: usize) {
        let w = g.w - x0;
        g.fill(x0, y, w, 1, BAR);
        let s = if let Some(t) = &self.tool {
            let axes = match t.kind { Kind::Turn => "X Y Z V axis", Kind::Bevel => "the width by the pointer", _ => "X Y Z axis" };
            let pivot = if matches!(t.scope, Scope::Objects(_)) && t.kind != Kind::Grab { " · C pivot" } else { "" };
            let keys = match t.kind {
                Kind::Turn => "← → 15° (⇧ 1°) · ↑ ↓ 90° · ⇧ drag snaps 15°",
                Kind::Size => "← → or ↑ ↓ 10 %",
                Kind::Grab => "arrows nudge",
                Kind::Bevel => "↑ ↓ or the wheel: segments · ← → widen",
            };
            let typed = if t.typed.is_empty() { "type a number".to_string() } else { format!("typed {}", t.typed) };
            format!("{} · {axes}{pivot} · {typed} · {keys} · Enter/click keep · Esc back", t.said)
        } else if let Some(e) = &self.edit {
            let name = self.scene.objects.get(e.obj).map(|o| o.name.as_str()).unwrap_or("");
            let mode = match e.mode {
                Mode::Points => "points",
                Mode::Lines => "lines",
                Mode::Faces => "faces",
            };
            format!("edit {name} · 1 2 3: {mode} · {} selected · A all · G move · R turn · S size · E push out · ^B bevel · ^D double · F fill · N flip · ⇧X delete · ↑↓←→ fly · Q leave", e.sel.count(e.mode))
        } else if let Some(p) = &self.player {
            let st = &p.story;
            let ch = st.chapter_at(p.t).map(|i| format!(" · {}", st.chapters[i].title)).unwrap_or_default();
            format!(
                "{} {:.1} / {:.1} s · {}×{ch} · /play [0.5–8] · ← → chapter · /seek s · {} · /leave",
                if p.playing { "▶" } else { "❚❚" },
                p.t / 1000.0,
                st.duration / 1000.0,
                p.speed,
                if p.cam { "story camera (/cam)" } else { "camera free (/cam)" }
            )
        } else if let Some(sh) = self.ship.as_ref().filter(|_| self.car.is_none()) {
            // the starship, as spider-paint's: the speed and the real motion in ly / AU / km a second, the levels
            let mut s = format!("🚀 {}/s · {}·{}·{} · v {}/s · ω {:.1}°/s", crate::ship::ly_text(sh.set), sh.f, sh.r, sh.u, crate::ship::ly_text(sh.speed), sh.omega);
            if let Some(t) = self.target {
                if let Some(b) = self.tgt_body(t) {
                    let d = (len(sub(b.at, self.cam.eye)) - b.size).max(0.0);
                    s += &format!(" · ◎ {} {}{}", self.tgt_name(t), crate::ship::ly_text(d), if sh.steer { " · turning to it" } else { "" });
                }
                s += " · W S speed · T Tab target · Esc let go · Space stop";
            } else {
                s += " · W S speed · A D R F side, up · T target · Tab next · Space stop";
            }
            s += &format!(" · {:.0} fps", self.fps);
            s
        } else {
            let v = self.flight();
            let vlen = len(v);
            // (a map scene, in metres: km/h and m / km)
            let map = self.scene.metric();
            let speed = |x: f64| if map { kmh(x) } else { format!("{} u/s", short(x)) };
            let dist = |x: f64| if map { metres(x) } else { short(x) };
            let mut s = format!("{} · |v| {}", speed(v[2]), speed(vlen));
            if let Some(t) = self.target {
                if let Some(p) = self.tgt_pos(t) {
                    let d = len(sub(p, self.cam.eye)).max(1e-12);
                    let l = self.levels();
                    let om = (crate::app::pace(l[0]).powi(2) + crate::app::pace(l[1]).powi(2)).sqrt() * crate::app::SWING / DEG;
                    s += &format!(" · ω {om:.0}°/s {} · ◎ {} · wasdrf orbit · Tab next · Esc free", dist(d), self.tgt_name(t));
                }
            } else {
                s += " · T target · Tab next · wasdrf fly · Space stop";
            }
            if !self.scope.is_empty() {
                s += &format!(" · in {} (Esc out)", self.scope.join("/"));
            }
            if !self.sel.is_empty() {
                s += &format!(" · {} selected (G R S , .)", self.selected_units());
            }
            if let Some(b) = self.brush.as_ref().and_then(|id| self.store.get(id)) {
                s += &format!(" · M: {}", b.name);
            }
            s += &format!(" · {:.0} fps", self.fps);
            s
        };
        g.text(x0, y, &fit(&s, w), [176, 180, 172], BAR, w);
    }

    fn bottom_line(&self, g: &mut Grid) {
        let y = g.h - 1;
        let w = g.w;
        g.fill(0, y, w, 1, [16, 17, 19]);
        match &self.line {
            Line::Prompt { text, .. } => {
                g.set(0, y, Cell { fg: TEAL, bg: BOX, ch: '›', bold: true });
                g.fill(1, y, w - 1, 1, BOX);
                let shown: String = {
                    let c: Vec<char> = text.chars().collect();
                    let room = w.saturating_sub(4);
                    c[c.len().saturating_sub(room)..].iter().collect()
                };
                let n = g.text(2, y, &shown, TEXT, BOX, w - 3);
                g.set(2 + n, y, Cell { fg: BOX, bg: [230, 196, 120], ch: ' ', bold: false });
            }
            _ if self.progress().is_some() => {
                let st = self.progress().unwrap();
                g.text(1, y, &crate::progress::line(&st, w - 1), [230, 196, 120], [16, 17, 19], w - 1);
            }
            Line::Note { text, until } if *until > Instant::now() => {
                g.text(1, y, text, [210, 206, 170], [16, 17, 19], w - 1);
            }
            _ => {
                let hint = if self.help_on { "Enter: find / commands · ← → sections · ↑ ↓ PgUp PgDn scroll · Esc back" } else { "Enter: find / commands (/l /w /store /rot /md /help …) · ? help · 7 store · P palette · Ctrl+C quit" };
                g.text(1, y, hint, DIM, [16, 17, 19], w - 1);
            }
        }
    }

    fn palette_panel(&self, g: &mut Grid, x0: usize, pw: usize, ph: usize) {
        let w = 30.min(pw);
        let px = x0 + pw - w;
        let pal = &self.scene.palette;
        g.fill(px, 0, w, ph, PANEL);
        g.text(px, 0, &fit(" materials · P closes", w), TEXT, [34, 37, 43], w);
        let props = crate::app::PROPS;
        let room = ph.saturating_sub(1 + props.len() + 3).max(1);
        let first = if pal.len() <= room { 0 } else { self.mat.saturating_sub(room / 2).min(pal.len() - room) };
        let mut y = 1;
        for (k, m) in pal.iter().enumerate().skip(first).take(room) {
            let on = k == self.mat;
            let (fg, bg) = if on { ([4, 20, 36], BLUE) } else { (TEXT, PANEL) };
            g.fill(px, y, w, 1, bg);
            let c = m.rgb();
            g.set(px + 1, y, Cell { fg: c, bg, ch: '█', bold: false });
            g.set(px + 2, y, Cell { fg: c, bg, ch: '█', bold: false });
            g.text(px + 4, y, &fit(&m.name, w - 5), fg, bg, w - 5);
            y += 1;
        }
        y += 1;
        let m = &pal[self.mat];
        let vals = [m.metal, m.rough, m.alpha, m.emit / 5.0, m.soft, crate::thick::thick_to_slider(m.thick), m.curve];
        let shown = [m.metal, m.rough, m.alpha, m.emit, m.soft, 0.0, m.curve];
        for (k, p) in props.iter().enumerate() {
            if y >= ph {
                break;
            }
            let on = k == self.prop;
            let bg = if on { [34, 37, 43] } else { PANEL };
            g.fill(px, y, w, 1, bg);
            g.text(px + 1, y, &format!("{p:<5}"), if on { TEXT } else { DIM }, bg, 6);
            let long = *p == "thick"; // (a length: "2.5 cm")
            let bw = w.saturating_sub(if long { 17 } else { 13 });
            let fill = (vals[k].clamp(0.0, 1.0) * bw as f64).round() as usize;
            for i in 0..bw {
                g.set(px + 7 + i, y, Cell { fg: if i < fill { [230, 196, 120] } else { [52, 55, 62] }, bg, ch: '▬', bold: false });
            }
            g.text(px + 8 + bw, y, &if long { crate::thick::length_text(m.thick) } else { format!("{:.2}", shown[k]) }, TEXT, bg, if long { 9 } else { 5 });
            y += 1;
        }
        if y + 1 < ph {
            g.text(px, ph - 2, &fit(" ↑↓ material · Tab value", w), DIM, PANEL, w);
            g.text(px, ph - 1, &fit(" ←→ change · Enter/Ctrl+click paint", w), DIM, PANEL, w);
        }
    }

    fn store_pane(&mut self, g: &mut Grid, w: usize, h: usize) {
        g.fill(0, 0, w, h, PANEL);
        let focus = self.store_focus;
        let head_bg = if focus { [24, 70, 74] } else { [34, 37, 43] };
        let list = self.store_list();
        g.text(0, 0, &fit(&format!(" store · {} models{}", list.len(), if focus { "  ◂ keys here" } else { "" }), w), TEXT, head_bg, w);
        let find = format!(" find: {}", self.store_q);
        g.text(0, 1, &fit(&find, w), if self.store_q.is_empty() { DIM } else { TEXT }, PANEL, w);
        if focus {
            g.set((find.chars().count()).min(w - 1), 1, Cell { fg: PANEL, bg: [230, 196, 120], ch: ' ', bold: false });
        }
        // the preview: the chosen model turning, under the list
        let prev_h = (h / 2).min(w / 2).max(4).min(h.saturating_sub(6));
        let info_y = h.saturating_sub(prev_h + 3);
        let list_h = info_y.saturating_sub(2);
        self.store_at = self.store_at.min(list.len().saturating_sub(1));
        if self.store_at < self.store_top {
            self.store_top = self.store_at;
        }
        if list_h > 0 && self.store_at >= self.store_top + list_h {
            self.store_top = self.store_at + 1 - list_h;
        }
        for row in 0..list_h {
            let Some(&k) = list.get(self.store_top + row) else { break };
            let it = &self.store.items[k];
            let on = self.store_top + row == self.store_at;
            let bg = if on {
                if focus {
                    BLUE
                } else {
                    [52, 56, 62]
                }
            } else {
                PANEL
            };
            let fg = if on && focus { [4, 20, 36] } else { TEXT };
            let brush = self.brush.as_deref() == Some(&it.id);
            let mark = if brush { "M " } else if it.stock { "· " } else { "  " };
            let tail = if it.id.starts_with("lib:") { "lib".to_string() } else { format!("{}f", it.faces) };
            let room = w.saturating_sub(tail.len() + 3);
            g.fill(0, 2 + row, w, 1, bg);
            g.text(0, 2 + row, &format!(" {mark}{}", fit(&it.name, room.saturating_sub(2))), fg, bg, w);
            g.text(w - tail.len() - 1, 2 + row, &tail, if on && focus { fg } else { DIM }, bg, tail.len());
        }
        // the chosen one: its size, tags, how often used; then the preview
        let chosen = self.store_item();
        if let Some(id) = &chosen {
            if let Some(it) = self.store.get(id) {
                let s = it.size;
                let info = if let Some(e) = self.store.library_entry(id) {
                    let here = crate::library::cached_text(e).is_some();
                    format!(" {} · library{}", e.label, if here { "" } else { " · Enter fetches it" })
                } else { format!(" {:.2} × {:.2} × {:.2} m{}{}", s[0], s[1], s[2], if it.tags.is_empty() { String::new() } else { format!(" · #{}", it.tags.join(" #")) }, if it.used > 0 { format!(" · used {}×", it.used) } else { String::new() }) };
                g.text(0, info_y, &fit(&info, w), DIM, PANEL, w);
            }
            if self.preview.as_ref().map(|p| &p.0) != Some(id) {
                self.preview = self.store.peek(id).ok().map(|(objs, pal)| {
                    let mut s = crate::scene::Scene::empty("preview");
                    for m in pal {
                        if let Some(e) = s.palette.iter_mut().find(|e| e.name == m.name) {
                            *e = m;
                        } else {
                            s.palette.push(m);
                        }
                    }
                    s.objects = objs;
                    s.derive(&[]);
                    (id.clone(), s)
                });
            }
            if let Some((_, sc)) = &self.preview {
                let (pw, ph) = (w, prev_h * 2);
                let b = sc.bounds();
                let yaw = self.started.elapsed().as_secs_f64() * 0.7;
                let pitch = -24.0 * DEG;
                let fov = 40.0 * DEG;
                let size = (pw.min(ph)) as f64;
                let aspect = size / ph as f64;
                let dist = b.radius.max(0.01) / (fov / 2.0).tan() / aspect.min(1.0) * 1.05;
                let eye = sub(b.center, mul(forward(yaw, pitch), dist));
                let cam = Camera::new(eye, yaw, pitch, fov, pw * SS, ph * SS, dist * 0.01);
                let mut big = Image::new(pw * SS, ph * SS, [16, 17, 19]);
                render::draw_scene(sc, &cam, &Look { outline: true, ..Default::default() }, &mut big);
                let img = render::downsample(&big, SS);
                blit(g, &img, 0, info_y + 1);
            }
        }
        let hint = if focus { " ↑↓ · Enter use · Del remove · type finds · 7 close" } else { " 7: keys here · K keeps the object under the cross" };
        g.text(0, h - 1, &fit(hint, w), DIM, [34, 37, 43], w);
    }
}
