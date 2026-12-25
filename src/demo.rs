// The demo mode and its spots, the stand and the orbit mode, from Spider Paint. A spot (`/spot name`) is a camera place kept in
// the scene file ("spots"): the eye, where it looks, its target or orbit, and the view settings. The demo (`/demo`) only moves
// round at them: their numbers or the bar go to them, Space plays them all; nothing is edited. A file with "demo": true opens
// in it, with "tour": true playing. The stand (`/stand`, ; ;): the eye stays, the view only turns and zooms. The orbit mode
// (0): the camera turns round the middle of what is in front of it.
//
// Spider Paint counts the pitch downwards (its angles tell where the eye is from the middle): the file keeps its numbers, here
// they are turned round (pose).
use crate::app::{App, Cam, Tgt};
use crate::json::Json;
use crate::math::*;
use crate::scene::hex_rgb;
use crate::term::{Cell, Grid, Key};
use std::time::{Duration, Instant};

/// how long the camera glides to a spot that does not say
pub const SPOT_MS: f64 = 1500.0;
pub const TOUR_WAIT: Duration = Duration::from_millis(2000);
/// Spider Paint's lens (across the picture's longer side): the spots are looked at with it
const LENS: f64 = 35.0 * DEG;
/// the stand: a press turns this much (at a lens of 60°), zooms by this
const STAND_TURN: f64 = 8.0 * DEG;
const STAND_ZOOM: f64 = 1.12;

#[derive(Clone, Debug, PartialEq)]
pub struct Spot {
    pub name: String,
    pub eye: V3,
    /// as the file has them (Spider Paint's)
    pub yaw: f64,
    pub pitch: f64,
    pub roll: f64,
    pub dist: Option<f64>,
    pub target: Option<String>,
    pub orbit: Option<(V3, f64)>,
    pub view: Json,
    pub ms: Option<f64>,
    /// spi3derr's own: the lens across the shorter side (°), when it was not Spider Paint's
    pub fov: Option<f64>,
}

fn fin(j: &Json) -> Option<f64> {
    j.num().filter(|v| v.is_finite())
}
fn vec3(j: &Json) -> Option<V3> {
    let a = j.arr();
    if a.len() != 3 {
        return None;
    }
    Some([fin(&a[0])?, fin(&a[1])?, fin(&a[2])?])
}
fn r6(v: f64) -> f64 {
    (v * 1e6).round() / 1e6
}

impl Spot {
    pub fn from_json(j: &Json) -> Option<Spot> {
        let orbit = match j.get("orbit") {
            Json::Null => None,
            o => Some((vec3(o.get("center"))?, fin(o.get("radius"))?)),
        };
        let ms = match j.get("ms") {
            Json::Null => None,
            m => Some(fin(m).filter(|v| *v >= 0.0)?),
        };
        Some(Spot {
            name: j.get("name").str()?.to_string(),
            eye: vec3(j.get("eye"))?,
            yaw: fin(j.get("yaw"))?,
            pitch: fin(j.get("pitch"))?,
            roll: fin(j.get("roll")).unwrap_or(0.0),
            dist: fin(j.get("dist")).filter(|d| *d > 0.0),
            target: j.get("target").str().map(String::from),
            orbit,
            view: j.get("view").clone(),
            ms,
            fov: fin(j.get("fov")).filter(|f| *f > 0.0 && *f < 180.0),
        })
    }
    pub fn to_json(&self) -> Json {
        let mut kv = vec![("name", Json::str_of(&self.name)), ("eye", Json::nums(&self.eye.map(r6))), ("yaw", Json::Num(r6(self.yaw))), ("pitch", Json::Num(r6(self.pitch)))];
        if self.roll != 0.0 {
            kv.push(("roll", Json::Num(r6(self.roll))));
        }
        if let Some(d) = self.dist {
            kv.push(("dist", Json::Num(r6(d))));
        }
        if let Some(t) = &self.target {
            kv.push(("target", Json::str_of(t)));
        }
        if let Some((c, r)) = self.orbit {
            kv.push(("orbit", Json::obj_from(vec![("center", Json::nums(&c.map(r6))), ("radius", Json::Num(r6(r)))])));
        }
        if let Json::Obj(_) = self.view {
            kv.push(("view", self.view.clone()));
        }
        if let Some(ms) = self.ms {
            kv.push(("ms", Json::Num(ms)));
        }
        if let Some(f) = self.fov {
            kv.push(("fov", Json::Num(r6(f))));
        }
        Json::obj_from(kv)
    }
    fn secs(&self) -> f64 {
        self.ms.unwrap_or(SPOT_MS) / 1000.0
    }
}

#[derive(Clone, Debug)]
struct Glide {
    to: usize,
    start: Instant,
    secs: f64,
    from: Cam,
    end: Cam,
    /// the background and the fog on their way (the fog by its density)
    bg: ([u8; 3], [u8; 3]),
    fog: (f64, f64),
}

/// What /demo is doing.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Demo {
    pub story: bool,
    fov: f64,
}

#[derive(Clone, Copy, Debug)]
pub struct Stand {
    pub eye: V3,
    /// the lens it came with (it comes back when the stand ends)
    fov: f64,
    pub by_spot: bool,
    /// what is still to turn, and to zoom (its logarithm)
    turn: f64,
    zoom: f64,
}

#[derive(Default)]
pub struct Spots {
    pub list: Vec<Spot>,
    pub at: Option<usize>,
    pub on: Option<Demo>,
    pub tour: bool,
    wait: Option<Instant>,
    glide: Option<Glide>,
    max: f64,
    digits: Option<(usize, Instant)>,
    /// the bar as it was last drawn: (x from, x to, what a click does)
    bar: Vec<(usize, usize, Hit)>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Hit {
    Play,
    Go(usize),
}

fn ease(t: f64) -> f64 {
    t * t * (3.0 - 2.0 * t)
}
/// `to` as the angle nearest to `from`.
fn near_turn(from: f64, to: f64) -> f64 {
    let tau = std::f64::consts::TAU;
    from + (to - from + std::f64::consts::PI).rem_euclid(tau) - std::f64::consts::PI
}

impl App {
    /// The spots of the scene just loaded; the demo when the file asks for it.
    pub fn spots_loaded(&mut self) {
        self.stand = None;
        self.pin = None;
        self.spots_read();
        let take = |a: &mut App, key: &str| {
            let k = a.scene.extra.iter().position(|(k, _)| k == key)?;
            Some(a.scene.extra.remove(k).1)
        };
        let demo = take(self, "demo").and_then(|j| j.bool()).unwrap_or(false);
        let tour = take(self, "tour").and_then(|j| j.bool()).unwrap_or(false);
        if demo {
            self.zen = false;
            let said = self.demo_start(false);
            if tour && self.tour_start(true) {
                self.zen = true; // (it opens as a picture: Z or Esc brings the bar)
            } else {
                self.note(said);
            }
        }
    }

    /// The scene's spots as its file has them.
    pub(crate) fn spots_read(&mut self) {
        let list = self.scene.extra.iter().find(|(k, _)| k == "spots").map(|(_, j)| j.arr().iter().filter_map(Spot::from_json).collect());
        self.spots = Spots { list: list.unwrap_or_default(), ..Default::default() };
        self.spots_keep();
    }

    /// The spots into what is saved with the scene.
    fn spots_keep(&mut self) {
        self.scene.extra.retain(|(k, _)| k != "spots");
        if !self.spots.list.is_empty() {
            let j = Json::Arr(self.spots.list.iter().map(|s| s.to_json()).collect());
            self.scene.extra.push(("spots".into(), j));
        }
        self.dirty = true;
    }
    pub(crate) fn spots_set(&mut self, list: Vec<Spot>) {
        self.spots.list = list;
        self.spots.at = self.spots.at.filter(|i| *i < self.spots.list.len());
        self.spots_keep();
    }
    /// A merged scene's spots with new names come along.
    pub(crate) fn spots_merge(&mut self, extra: &[(String, Json)]) {
        let Some((_, j)) = extra.iter().find(|(k, _)| k == "spots") else { return };
        let mut list = self.spots.list.clone();
        for s in j.arr().iter().filter_map(Spot::from_json) {
            if !list.iter().any(|x| x.name == s.name) {
                list.push(s);
            }
        }
        self.spots_set(list);
    }

    pub fn in_demo(&self) -> bool {
        self.spots.on.is_some()
    }
    pub(crate) fn demo_moving(&self) -> bool {
        self.spots.glide.is_some() || self.stand.is_some_and(|s| s.turn != 0.0 || s.zoom != 0.0)
    }
    pub(crate) fn gliding(&self) -> bool {
        self.spots.glide.is_some()
    }

    // ---- a spot

    /// Spider Paint's lens as this picture counts it (across the longer side in a window, else across the shorter).
    fn spot_fov(&self, s: &Spot) -> f64 {
        let k = self.picture_aspect().max(1.0 / self.picture_aspect());
        match (s.fov, self.sp_lens) {
            (Some(f), true) => 2.0 * ((f * DEG / 2.0).tan() * k).atan(),
            (Some(f), false) => f * DEG,
            (None, true) => LENS,
            (None, false) => 2.0 * ((LENS / 2.0).tan() / k).atan(),
        }
    }
    fn spot_target(&self, s: &Spot) -> Option<Tgt> {
        let name = s.target.as_ref()?;
        self.scene.objects.iter().position(|o| &o.name == name).map(Tgt::Obj)
    }
    /// The camera at a spot, and how far from its middle it may go (0: a stand).
    fn spot_pose(&self, s: &Spot) -> (Cam, f64) {
        let mut cam = Cam { eye: s.eye, yaw: s.yaw, pitch: -s.pitch, fov: self.spot_fov(s), roll: s.roll };
        let ball = s.orbit.or_else(|| self.spot_target(s).and_then(|t| Some((self.tgt_pos(t)?, match t { Tgt::Obj(i) => self.unit_bounds(i)?.radius, _ => 0.0 }))));
        match ball {
            Some((c, r)) => {
                let d = s.dist.unwrap_or_else(|| len(sub(s.eye, c)));
                cam.eye = sub(c, mul(cam.f(), d));
                (cam, (d * 2.5).max(r * 3.0))
            }
            None => (cam, 0.0),
        }
    }

    fn spot_here(&self, name: &str) -> Spot {
        let target = match self.target {
            Some(Tgt::Obj(i)) => self.scene.objects.get(i).map(|o| o.name.clone()),
            _ => None,
        };
        let orbit = if self.target == Some(Tgt::Pin) { self.pin } else { None };
        let middle = self.target.and_then(|t| self.tgt_pos(t)).filter(|_| target.is_some() || orbit.is_some());
        let mut view = vec![("edges", Json::Bool(self.outline)), ("light", Json::Bool(self.scene.light)), ("glow", Json::Bool(self.scene.glow))];
        if let Some(c) = self.scene.background {
            view.push(("background", Json::str_of(&crate::scene::rgb_hex(c))));
        }
        if self.scene.fog > 0.0 {
            view.push(("fog", Json::Num(self.scene.fog)));
        }
        let own = self.spot_fov(&Spot { name: String::new(), eye: [0.0; 3], yaw: 0.0, pitch: 0.0, roll: 0.0, dist: None, target: None, orbit: None, view: Json::Null, ms: None, fov: None });
        let fov = if (own - self.cam.fov).abs() < 0.2 * DEG {
            None
        } else {
            let k = self.picture_aspect().max(1.0 / self.picture_aspect());
            Some(if self.sp_lens { 2.0 * ((self.cam.fov / 2.0).tan() / k).atan() } else { self.cam.fov } / DEG)
        };
        Spot { name: name.into(), eye: self.cam.eye, yaw: self.cam.yaw, pitch: -self.cam.pitch, roll: self.cam.roll, dist: middle.map(|m| len(sub(m, self.cam.eye))), target, orbit, view: Json::obj_from(view), ms: None, fov }
    }

    fn spot_view(&mut self, v: &Json) {
        if !matches!(v, Json::Obj(_)) {
            return;
        }
        if let Some(e) = v.get("edges").bool() {
            self.outline = e;
        }
        if let Some(l) = v.get("light").bool() {
            self.scene.light = l;
        }
        if let Some(g) = v.get("glow").bool() {
            self.scene.glow = g;
        }
        if let Some(h) = v.get("background").str().filter(|h| h.len() == 7 && h.starts_with('#') && h[1..].bytes().all(|c| c.is_ascii_hexdigit())) {
            self.scene.background = Some(hex_rgb(h));
        }
        self.scene.fog = fin(v.get("fog")).filter(|f| *f > 0.0).unwrap_or(0.0);
    }

    /// Off to a spot: the camera glides there, or (cut) is there at once.
    pub(crate) fn go_spot(&mut self, i: usize, cut: bool) {
        let Some(s) = self.spots.list.get(i).cloned() else { return };
        // (a glide that is cut short: its colours are where they were going)
        if let Some(g) = self.spots.glide.take() {
            self.scene.background = Some(g.bg.1);
            self.scene.fog = g.fog.1;
        }
        self.spots.wait = None;
        let was = (self.backdrop(), self.scene.fog);
        self.spot_view(&s.view);
        let cut = cut || s.secs() <= 0.0 || self.scene.sky.is_some() || self.car.is_some() || self.walk.is_some();
        self.walk = None;
        self.car = None;
        self.vel = [0.0; 3];
        self.spots.at = Some(i);
        self.dirty = true;
        if cut {
            return self.land_spot(i);
        }
        let mut end = self.spot_pose(&s).0;
        end.yaw = near_turn(self.cam.yaw, end.yaw);
        end.roll = near_turn(self.cam.roll, end.roll);
        self.target = None;
        self.stand = None;
        let bg = (was.0, self.backdrop());
        let fog = (was.1, self.scene.fog);
        self.spots.glide = Some(Glide { to: i, start: Instant::now(), secs: s.secs(), from: self.cam, end, bg, fog });
        self.glide_to(0.0);
    }

    fn glide_to(&mut self, t: f64) {
        let Some(g) = self.spots.glide.clone() else { return };
        let k = ease(t.clamp(0.0, 1.0));
        let mix = |a: f64, b: f64| a + (b - a) * k;
        self.cam = Cam { eye: lerp(g.from.eye, g.end.eye, k), yaw: mix(g.from.yaw, g.end.yaw), pitch: mix(g.from.pitch, g.end.pitch), fov: mix(g.from.fov, g.end.fov), roll: mix(g.from.roll, g.end.roll) };
        if g.bg.0 != g.bg.1 {
            self.scene.background = Some(std::array::from_fn(|i| mix(g.bg.0[i] as f64, g.bg.1[i] as f64).round() as u8));
        }
        if g.fog.0 != g.fog.1 {
            let d = |f: f64| if f > 0.0 { 1.0 / f } else { 0.0 };
            let density = mix(d(g.fog.0), d(g.fog.1));
            self.scene.fog = if density > 0.0 { 1.0 / density } else { 0.0 };
        }
    }

    fn land_spot(&mut self, i: usize) {
        self.spots.glide = None;
        let Some(s) = self.spots.list.get(i).cloned() else { return };
        self.spot_view(&s.view);
        let (cam, max) = self.spot_pose(&s);
        self.cam = cam;
        self.spots.max = max;
        self.spots.at = Some(i);
        self.stand = None;
        self.vel = [0.0; 3];
        self.pin = s.orbit;
        self.target = if s.orbit.is_some() { Some(Tgt::Pin) } else { self.spot_target(&s) };
        if self.target.is_none() && self.scene.sky.is_none() {
            self.stand_on(self.in_demo());
        }
        if self.spots.tour {
            self.spots.wait = Some(Instant::now() + TOUR_WAIT);
        }
        self.dirty = true;
    }

    // ---- the demo

    pub(crate) fn demo_start(&mut self, story: bool) -> String {
        self.demo_end();
        if self.edit.is_some() {
            self.key(Key::Char('q'));
        }
        self.tool = None;
        self.sel.clear();
        self.gg = None;
        self.blade = None;
        self.palette_open = false;
        self.store_open = false;
        self.spots.on = Some(Demo { story, fov: self.cam.fov });
        let n = self.spots.list.len();
        if story {
            self.story_seek(0.0);
            if let Some(p) = self.player.as_mut() {
                p.playing = true;
            }
            return "demo: the story plays (/demo off: back)".into();
        }
        if n == 0 {
            return "demo: only moving round (/demo off: back)".into();
        }
        self.go_spot(self.spots.at.unwrap_or(0).min(n - 1), true);
        format!("demo: {n} spot{} (1-{n} or the bar{}; /demo off: back)", if n == 1 { "" } else { "s" }, if n > 1 { ", Space plays them all" } else { "" })
    }

    pub(crate) fn demo_end(&mut self) -> bool {
        let Some(d) = self.spots.on.take() else { return false };
        self.tour_stop();
        if let Some(g) = self.spots.glide.as_ref().map(|g| g.to) {
            self.land_spot(g);
        }
        self.stand = None;
        self.cam.fov = d.fov;
        self.cam.roll = 0.0;
        self.dirty = true;
        true
    }

    pub(crate) fn tour_start(&mut self, first: bool) -> bool {
        if self.spots.list.len() < 2 {
            return false;
        }
        self.spots.tour = true;
        if first {
            self.go_spot(0, true);
        } else if self.spots.glide.is_none() {
            self.tour_go();
        }
        self.dirty = true;
        true
    }
    fn tour_go(&mut self) {
        let n = self.spots.list.len();
        if n >= 2 {
            self.go_spot(self.spots.at.map(|i| (i + 1) % n).unwrap_or(0), false);
        }
    }
    fn tour_stop(&mut self) {
        self.spots.tour = false;
        self.spots.wait = None;
        self.dirty = true;
    }

    /// Each frame, before the camera's own flight: the glide, the tour, the story's round. True: the picture changed.
    pub(crate) fn demo_tick(&mut self, dt: f64) -> bool {
        if let Some(g) = &self.spots.glide {
            let (t, to) = (g.start.elapsed().as_secs_f64() / g.secs, g.to);
            if t >= 1.0 {
                self.land_spot(to);
            } else {
                self.glide_to(t);
            }
            return true;
        }
        if self.spots.wait.is_some_and(|w| w <= Instant::now()) {
            self.spots.wait = None;
            if self.spots.tour && self.in_demo() {
                self.tour_go();
                return true;
            }
        }
        if self.spots.on.is_some_and(|d| d.story) {
            if let Some(p) = self.player.as_mut() {
                if !p.playing && p.t >= p.story.duration {
                    p.t = 0.0;
                    p.playing = true;
                }
            }
        }
        self.stand_tick(dt)
    }
    /// After it: at a spot of the demo the camera stays near the middle.
    pub(crate) fn demo_hold(&mut self) {
        if !self.in_demo() || self.spots.at.is_none() || self.spots.max <= 0.0 {
            return;
        }
        if let Some(c) = self.target.and_then(|t| self.tgt_pos(t)) {
            let d = sub(self.cam.eye, c);
            if len(d) > self.spots.max {
                self.cam.eye = add(c, mul(norm(d), self.spots.max));
            }
        }
    }

    /// The keys in the demo: true lets the key through to the program.
    pub(crate) fn demo_key(&mut self, k: Key) -> bool {
        let story = self.spots.on.is_some_and(|d| d.story);
        let n = self.spots.list.len();
        if matches!(k, Key::Enter | Key::Char('?' | 'z')) {
            return true;
        }
        if story {
            if k == Key::Esc {
                self.zen = false;
            }
            return false;
        }
        match k {
            Key::Char(c @ '0'..='9') if n > 0 => {
                // 1-9 go at once; a second digit soon after goes on to 10, 11, …
                let d = c as usize - '0' as usize;
                let two = self.spots.digits.filter(|(_, t)| t.elapsed().as_millis() < 700).map(|(v, _)| v * 10 + d).filter(|v| (1..=n).contains(v)).unwrap_or(d);
                self.spots.digits = Some((two, Instant::now()));
                if (1..=n).contains(&two) {
                    self.tour_stop();
                    self.go_spot(two - 1, false);
                }
                false
            }
            Key::Esc if self.zen => {
                self.zen = false;
                false
            }
            Key::Char(' ') if n > 1 => {
                if self.spots.tour {
                    self.tour_stop();
                } else {
                    self.tour_start(false);
                }
                false
            }
            _ if self.spots.glide.is_some() => false,
            Key::Char('w' | 'a' | 's' | 'd' | 'r' | 'f' | 'W' | 'A' | 'S' | 'D' | 'R' | 'F' | '[' | ']') => true,
            Key::Up | Key::Down | Key::Left | Key::Right | Key::ShiftUp | Key::ShiftDown | Key::ShiftLeft | Key::ShiftRight => true,
            Key::Esc | Key::Char(' ' | 't' | '0') | Key::Tab | Key::BackTab => n == 0,
            _ => false,
        }
    }
    /// Only these commands in the demo.
    pub(crate) fn demo_command(&self, cmd: &str) -> bool {
        !self.in_demo() || matches!(cmd, "" | "demo" | "spot-go" | "spots" | "help" | "h" | "keys" | "ver" | "play" | "seek" | "q" | "quit" | "exit" | "zen")
    }

    // ---- the bar

    /// The demo's bar on the top row: ▶ 1 name → 2 name → …
    pub(crate) fn spot_bar(&mut self, g: &mut Grid, x0: usize) {
        self.spots.bar.clear();
        if self.zen || self.spots.on.is_none_or(|d| d.story) || self.spots.list.is_empty() {
            return;
        }
        let w = g.w.saturating_sub(x0);
        const BAR: [u8; 3] = [24, 26, 30];
        let n = self.spots.list.len();
        let lead = if n > 1 { 3 } else { 1 };
        g.fill(x0, 0, w, 1, BAR);
        if n > 1 {
            g.text(x0 + 1, 0, if self.spots.tour { "❚" } else { "▶" }, [230, 196, 120], BAR, 1);
            self.spots.bar.push((x0, x0 + 3, Hit::Play));
        }
        let names: Vec<String> = self.spots.list.iter().enumerate().map(|(i, s)| format!(" {} {} ", i + 1, s.name)).collect();
        // the spot it is at stays in sight
        let at = self.spots.at.unwrap_or(0).min(n - 1);
        let width = |i: usize| names[i].chars().count() + 1;
        let room = w.saturating_sub(lead + 1);
        let mut from = 0;
        while from < at && (from..=at).map(width).sum::<usize>() + (if at + 1 < n { width(at + 1) } else { 0 }) > room {
            from += 1;
        }
        let mut x = x0 + lead;
        for (i, s) in names.iter().enumerate().skip(from) {
            if x >= g.w {
                break;
            }
            let on = Some(i) == self.spots.at;
            let due = self.spots.glide.is_some();
            let (fg, bg) = if on && !due { ([17, 17, 17], [230, 196, 120]) } else if on { ([230, 196, 120], BAR) } else { ([176, 180, 172], BAR) };
            let c = s.chars().count();
            g.text(x, 0, s, fg, bg, g.w - x);
            self.spots.bar.push((x, x + c, Hit::Go(i)));
            x += c;
            if i + 1 < n && x < g.w {
                g.set(x, 0, Cell { fg: [130, 134, 140], bg: BAR, ch: '→', bold: false });
            }
            x += 1;
        }
    }
    /// The pointer in the demo. True: nothing else gets it.
    pub(crate) fn demo_mouse(&mut self, b: u32, x: usize, y: usize, release: bool) -> bool {
        let (motion, wheel) = (b & 32 != 0, b & 64 != 0);
        if !motion && !wheel && !release && b & 3 == 0 {
            if let Some(h) = self.spots.bar.iter().find(|(a, z, _)| y == 0 && x >= *a && x < *z).map(|h| h.2) {
                match h {
                    Hit::Play => {
                        self.key(Key::Char(' '));
                    }
                    Hit::Go(i) => {
                        self.tour_stop();
                        self.go_spot(i, false);
                    }
                }
                self.dirty = true;
                return true;
            }
        }
        if self.spots.glide.is_some() || self.spots.on.is_some_and(|d| d.story) {
            self.drag = None;
            return true;
        }
        if release {
            self.drag = None; // (a click picks nothing here)
            return true;
        }
        b & 3 != 0 && !motion && !wheel
    }

    // ---- the stand

    pub(crate) fn stand_on(&mut self, by_spot: bool) {
        self.target = None;
        self.pin = None;
        self.vel = [0.0; 3];
        if let Some(sh) = self.ship.as_mut() {
            sh.stop();
        }
        self.stand = Some(Stand { eye: self.cam.eye, fov: self.cam.fov, by_spot, turn: 0.0, zoom: 0.0 });
        self.dirty = true;
    }
    pub(crate) fn stand_off(&mut self) -> bool {
        let Some(s) = self.stand.take() else { return false };
        self.cam.fov = s.fov;
        self.dirty = true;
        true
    }
    pub(crate) fn stand_command(&mut self, arg: &str) {
        match arg.trim() {
            "off" | "" if self.stand.is_some() || arg.trim() == "off" => {
                if self.stand.is_some_and(|s| s.by_spot) {
                    self.note("a spot of the demo: the stand stays (/demo off)");
                } else {
                    let was = self.stand_off();
                    self.note(if was { "stand: off" } else { "no stand is on" });
                }
            }
            "" | "on" => {
                if self.car.is_some() || self.walk.is_some() {
                    return self.note("stand: Esc ends the walk or the drive first");
                }
                if self.edit.is_some() {
                    return self.note("stand: Q leaves the edit mode first");
                }
                self.stand_on(false);
                self.note("stand: only looking round from here (A D: turn · W S, the wheel: zoom · Esc, ;; : away)");
            }
            _ => self.note("/stand or /stand off"),
        }
    }
    pub(crate) fn stand_key(&mut self, k: Key) -> bool {
        let Some(s) = self.stand.as_mut() else { return false };
        let step = STAND_TURN * self.cam.fov / (60.0 * DEG);
        match k {
            Key::Char('a' | 'A') => s.turn -= step,
            Key::Char('d' | 'D') => s.turn += step,
            Key::Char('w' | 'W') => s.zoom += STAND_ZOOM.ln(),
            Key::Char('s' | 'S') => s.zoom -= STAND_ZOOM.ln(),
            Key::Char('r' | 'R' | 'f' | 'F' | ' ') => {}
            Key::Esc if !s.by_spot => {
                self.stand_off();
                self.note("stand: off");
            }
            _ => return false,
        }
        if let Some(s) = self.stand.as_mut() {
            s.turn = s.turn.clamp(-1.0, 1.0);
        }
        self.dirty = true;
        true
    }
    pub(crate) fn stand_zoom(&mut self, up: bool) -> bool {
        let Some(s) = self.stand.as_mut() else { return false };
        s.zoom += if up { STAND_ZOOM.ln() } else { -STAND_ZOOM.ln() };
        self.dirty = true;
        true
    }
    fn stand_tick(&mut self, dt: f64) -> bool {
        let Some(mut s) = self.stand else { return false };
        if !s.by_spot && (self.target.is_some() || self.car.is_some() || self.walk.is_some()) {
            self.stand_off();
            return true;
        }
        // (the HUD's left stick: sideways turns, up zooms)
        let [sx, sy] = self.hud.stick[0];
        if sx != 0.0 || sy != 0.0 {
            s.turn += sx * 1.4 * dt * self.cam.fov / (60.0 * DEG);
            s.zoom += sy * 1.3 * dt;
        }
        self.vel = [0.0; 3];
        let moved = s.turn != 0.0 || s.zoom != 0.0 || self.cam.eye != s.eye;
        let k = 1.0 - (-dt * 12.0).exp();
        let part = |v: &mut f64| {
            let d = if v.abs() < 1e-4 { *v } else { *v * k };
            *v -= d;
            d
        };
        let (dt_, dz) = (part(&mut s.turn), part(&mut s.zoom));
        self.cam.yaw += dt_;
        self.cam.eye = s.eye;
        // the lens: from half to 12 times of its own
        let lens = |f: f64| (f / 2.0).tan();
        let z = (lens(s.fov) / lens(self.cam.fov) * dz.exp()).clamp(0.5, 12.0);
        self.cam.fov = 2.0 * (lens(s.fov) / z).atan();
        self.stand = Some(s);
        moved
    }

    // ---- the orbit mode

    /// 0: round the middle of the objects in front (again: off).
    pub(crate) fn orbit_key(&mut self) {
        if self.scene.sky.is_some() {
            return self.note("the orbit mode is not for a star map (T: a target)");
        }
        if self.target == Some(Tgt::Pin) {
            self.target = None;
            self.pin = None;
            return self.note("orbit mode off");
        }
        let (f, half) = (self.cam.f(), (self.cam.fov / 2.0).cos().min(0.95));
        let front = self
            .scene
            .objects
            .iter()
            .filter(|o| !o.mesh.positions.is_empty())
            .map(|o| o.shown().bounds())
            .filter(|b| dot(norm(sub(b.center, self.cam.eye)), f) > half)
            .reduce(|a, b| crate::mesh::Bounds::union(&a, &b));
        let b = front.unwrap_or_else(|| self.scene.bounds());
        if !b.radius.is_finite() {
            return self.note("nothing to go round");
        }
        // the middle, on the line the camera looks along when it passes through it: the view does not jump
        let d = dot(sub(b.center, self.cam.eye), f);
        let on = add(self.cam.eye, mul(f, d));
        let c = if d > 0.0 && len(sub(on, b.center)) < b.radius { on } else { b.center };
        self.pin = Some((c, b.radius));
        self.set_target(Some(Tgt::Pin));
        self.note("orbit mode: the camera goes round what is in front (0, Esc: off)");
    }

    // ---- the commands

    fn spot_names(&self) -> String {
        self.spots.list.iter().map(|s| s.name.clone()).collect::<Vec<_>>().join(", ")
    }

    /// /spot …, /demo …: true when it was one of them.
    pub(crate) fn demo_commands(&mut self, cmd: &str, arg: &str) -> bool {
        let arg = arg.trim();
        let n = self.spots.list.len();
        let none = "no spots yet (/spot name keeps one)";
        match cmd {
            "spot" => {
                let name = if arg.is_empty() { (n + 1..).map(|k| format!("spot {k}")).find(|s| !self.spots.list.iter().any(|x| &x.name == s)).unwrap() } else { arg.to_string() };
                let mut s = self.spot_here(&name);
                self.push_undo();
                let what = if s.orbit.is_some() { "with the orbit".to_string() } else if let Some(t) = &s.target { format!("with the target {t}") } else { "free".into() };
                let mut list = self.spots.list.clone();
                let old = list.iter().position(|x| x.name == name);
                match old {
                    Some(i) => {
                        s.ms = list[i].ms;
                        list[i] = s;
                    }
                    None => list.push(s),
                }
                let n = list.len();
                self.spots_set(list);
                self.note(format!("{}: {name} ({what}); {n} spot{} · /demo shows them", if old.is_some() { "replaced" } else { "kept" }, if n == 1 { "" } else { "s" }));
            }
            "spot-delete" | "spot-del" => match self.spots.list.iter().position(|s| s.name == arg) {
                Some(i) => {
                    self.push_undo();
                    let mut list = self.spots.list.clone();
                    list.remove(i);
                    let n = list.len();
                    self.spots_set(list);
                    self.note(format!("deleted: {arg}; {n} spot{} left", if n == 1 { "" } else { "s" }));
                }
                None => self.note(if n > 0 { format!("which spot? {}", self.spot_names()) } else { none.into() }),
            },
            "spot-go" | "spots" => {
                let i = self.spots.list.iter().position(|s| s.name == arg).or_else(|| arg.parse::<usize>().ok().filter(|k| (1..=n).contains(k)).map(|k| k - 1));
                match i {
                    Some(i) => {
                        self.tour_stop();
                        self.go_spot(i, false);
                        self.note(format!("at {}", self.spots.list[i].name));
                    }
                    None if n == 0 => self.note(none),
                    None => self.note(format!("the spots: {}", self.spots.list.iter().enumerate().map(|(i, s)| format!("{} {}", i + 1, s.name)).collect::<Vec<_>>().join(" · "))),
                }
            }
            "spot-time" => {
                if n == 0 {
                    self.note(none);
                    return true;
                }
                let times = |l: &[Spot]| l.iter().map(|s| format!("{} {} s", s.name, s.secs())).collect::<Vec<_>>().join(" · ");
                // (a name may end in a number: spot 1)
                let whole: Vec<Spot> = self.spots.list.iter().filter(|s| arg.is_empty() || s.name == arg).cloned().collect();
                if !whole.is_empty() {
                    self.note(times(&whole));
                    return true;
                }
                let (name, sec) = arg.rsplit_once(' ').map(|(a, b)| (a.trim(), b)).unwrap_or(("", arg));
                let sec = sec.trim_end_matches('s').replace(',', ".").parse::<f64>().ok().filter(|s| s.is_finite() && *s >= 0.0);
                match sec {
                    None => self.note("/spot-time name 3 (seconds), or /spot-time 2 for all"),
                    Some(s) if s > 60.0 => self.note("at most 60 seconds"),
                    Some(_) if !name.is_empty() && !self.spots.list.iter().any(|s| s.name == name) => self.note(format!("which spot? {}", self.spot_names())),
                    Some(sec) => {
                        self.push_undo();
                        let mut list = self.spots.list.clone();
                        list.iter_mut().filter(|s| name.is_empty() || s.name == name).for_each(|s| s.ms = Some((sec * 1000.0).round()));
                        let t = times(&list.iter().filter(|s| name.is_empty() || s.name == name).cloned().collect::<Vec<_>>());
                        self.spots_set(list);
                        self.note(t);
                    }
                }
            }
            "demo" => match arg.to_lowercase().as_str() {
                "off" => {
                    let was = self.demo_end();
                    self.note(if was { "demo: off" } else { "no demo is on" });
                }
                "" if self.in_demo() => {
                    self.demo_end();
                    self.note("demo: off");
                }
                "tour" if n < 2 => self.note("keep at least two spots first (/spot name), then /demo tour"),
                "tour" => {
                    if self.spots.on.is_none_or(|d| d.story) {
                        self.demo_start(false);
                    }
                    self.tour_start(true);
                    self.note(format!("demo: all {n} spots, again and again (Space: pause; /demo off: back)"));
                }
                "story" if self.player.is_none() => self.note("open a story first (/l its name), then /demo story"),
                w @ ("" | "on" | "story") => {
                    let s = self.demo_start(w == "story");
                    self.note(s);
                }
                _ => self.note("/demo, /demo tour, /demo story or /demo off"),
            },
            "demo-save" | "tour-save" => {
                let tour = cmd == "tour-save";
                if tour && n < 2 {
                    self.note("keep at least two spots first (/spot name), then /tour-save");
                    return true;
                }
                if self.scene.objects.is_empty() {
                    self.note("nothing to save: the scene is empty");
                    return true;
                }
                let stem = if arg.is_empty() { self.scene.name.replace([' ', '/'], "-") } else { arg.trim_end_matches(".3draft").replace(' ', "-") };
                let path = if stem.ends_with("-demo") { format!("{stem}.3draft") } else { format!("{stem}-demo.3draft") };
                // (only for the file: the scene here stays as it is)
                let keep = self.scene.extra.len();
                self.scene.extra.push(("demo".into(), Json::Bool(true)));
                if tour {
                    self.scene.extra.push(("tour".into(), Json::Bool(true)));
                }
                let r = self.scene.save(&path);
                self.scene.extra.truncate(keep);
                match r {
                    Ok(_) if tour => self.note(format!("{path}: a demo file that plays its {n} spots by itself")),
                    Ok(_) if n == 0 => self.note(format!("{path}: a demo file with no spots (it starts free; /spot name keeps one)")),
                    Ok(_) => self.note(format!("{path}: a demo file with {n} spot{}", if n == 1 { "" } else { "s" })),
                    Err(e) => self.note(e),
                }
            }
            _ => return false,
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::load_scene;
    use crate::scene::Scene;
    use crate::store::Store;

    fn app() -> App {
        let mut a = App::new(load_scene("globe").unwrap(), Store::open(None));
        a.draw(100, 30);
        a
    }
    fn typed(a: &App) -> String {
        match &a.line {
            crate::app::Line::Note { text, .. } => text.clone(),
            _ => String::new(),
        }
    }
    fn ready(a: &mut App) {
        if let Some(g) = a.spots.glide.as_mut() {
            g.start = Instant::now() - Duration::from_secs(100);
        }
        a.tick(0.016);
    }

    #[test]
    fn spots_are_kept_in_the_file_and_undone() {
        let mut a = app();
        a.command("/spot first");
        let eye = a.cam.eye;
        a.cam.eye = [9.0, 8.0, 7.0];
        a.command("/spot");
        assert_eq!(a.spots.list.iter().map(|s| s.name.as_str()).collect::<Vec<_>>(), ["first", "spot 2"]);
        let j = crate::json::parse(&crate::json::stringify(&a.scene.to_json(), false)).unwrap();
        let mut b = App::new(Scene::from_json(&j, "x.3draft").unwrap(), Store::open(None));
        let s = b.scene.clone();
        b.set_scene(s);
        assert_eq!(b.spots.list.len(), 2);
        assert!(len(sub(b.spots.list[0].eye, eye)) < 1e-5);
        assert!(!b.in_demo());
        a.command("/spot-time first 3");
        assert_eq!(a.spots.list[0].ms, Some(3000.0));
        a.command("/spot-delete first");
        assert_eq!(a.spots.list.len(), 1);
        a.undo();
        assert_eq!(a.spots.list.len(), 2);
    }

    #[test]
    fn a_spot_brings_the_same_view_back() {
        let mut a = app();
        a.cam = Cam { eye: [3.0, 1.0, 5.0], yaw: 0.4, pitch: -0.2, fov: a.cam.fov, roll: 0.1 };
        let was = a.cam;
        a.command("/spot here");
        assert_eq!(a.spots.list[0].pitch, 0.2);
        a.cam.eye = [0.0, 0.0, 30.0];
        a.cam.yaw = 3.0;
        a.command("/spot-go here");
        assert!(a.gliding());
        ready(&mut a);
        assert!(!a.gliding());
        assert!(len(sub(a.cam.eye, was.eye)) < 1e-5 && (a.cam.yaw - was.yaw).abs() < 1e-5 && (a.cam.fov - was.fov).abs() < 1e-3 && (a.cam.roll - 0.1).abs() < 1e-5);
        assert!(a.stand.is_some(), "a free spot is a stand");
    }

    #[test]
    fn the_demo_only_moves_round() {
        let mut a = app();
        a.command("/spot a");
        a.cam.eye[2] += 5.0;
        a.command("/spot b");
        a.command("/demo");
        assert!(a.in_demo() && a.spots.at == Some(0));
        let n = a.scene.objects.len();
        a.key(Key::Char('X'));
        a.key(Key::Char('q'));
        a.command("/new");
        assert!(typed(&a).contains("only moves round"));
        assert!(a.edit.is_none() && a.scene.objects.len() == n);
        a.key(Key::Char('2'));
        assert!(a.gliding() && a.spots.at == Some(1));
        ready(&mut a);
        a.key(Key::Char(' '));
        assert!(a.spots.tour && a.gliding() && a.spots.at == Some(0));
        ready(&mut a);
        a.spots.wait = Some(Instant::now());
        a.tick(0.016);
        assert_eq!(a.spots.at, Some(1));
        a.command("/demo off");
        assert!(!a.in_demo() && !a.spots.tour && a.stand.is_none());
    }

    #[test]
    fn a_demo_file_opens_in_the_demo() {
        let mut a = app();
        a.command("/spot a");
        a.command("/spot b");
        a.scene.extra.push(("demo".into(), Json::Bool(true)));
        a.scene.extra.push(("tour".into(), Json::Bool(true)));
        let s = a.scene.clone();
        a.set_scene(s);
        assert!(a.in_demo() && a.zen && a.spots.tour);
        assert!(!a.scene.extra.iter().any(|(k, _)| k == "demo"), "a plain save is no demo file");
        a.key(Key::Esc);
        assert!(!a.zen && a.in_demo());
        let g = a.draw(100, 30);
        let top: String = (0..100).map(|x| g.get(x, 0).ch).collect();
        assert!(top.contains("1 a") && top.contains("2 b"), "{top}");
        a.event(crate::term::Ev::Mouse { b: 0, x: 14, y: 1, release: false });
        assert_eq!(a.spots.at, Some(1));
    }

    #[test]
    fn the_stand_turns_and_zooms_in_its_place() {
        let mut a = app();
        let (eye, fov, yaw) = (a.cam.eye, a.cam.fov, a.cam.yaw);
        a.key(Key::Char(';'));
        a.key(Key::Char(';'));
        assert!(a.stand.is_some());
        a.key(Key::Char('d'));
        a.key(Key::Char('w'));
        for _ in 0..80 {
            a.tick(0.016);
        }
        assert!(a.cam.yaw > yaw && a.cam.fov < fov && a.cam.eye == eye && !a.in_motion());
        a.key(Key::Esc);
        assert!(a.stand.is_none() && a.cam.fov == fov);
    }

    #[test]
    fn the_orbit_mode_goes_round() {
        let mut a = app();
        let eye = a.cam.eye;
        a.key(Key::Char('0'));
        assert_eq!(a.target, Some(Tgt::Pin));
        let c = a.pin.unwrap().0;
        a.key(Key::Char('d'));
        for _ in 0..30 {
            a.tick(0.05);
        }
        assert!((len(sub(a.cam.eye, c)) - len(sub(eye, c))).abs() < 1e-6 && len(sub(a.cam.eye, eye)) > 1e-3);
        a.command("/spot round");
        assert!(a.spots.list[0].orbit.is_some());
        a.key(Key::Char('0'));
        assert_eq!(a.target, None);
    }
}
