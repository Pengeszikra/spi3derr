// Stand and walk, from Spider Paint / Spider-Diorama: `/stand` (or `. .`, two quick dots) brings the eye down onto the
// surface below it, at a person's eye height, looking ahead level (on a small planet: down by the horizon's dip); the
// flight stops and the target lets go. Then it walks: W S forward and back, A D sideways, a level a press as the flight
// (one: a steady 1.4 m/s, two: a run of 4.2 m/s), the feet on the ground, up and over steps up to 0.6 m, falling off
// higher edges. The view turns as always (a drag, the arrows' Shift). Space stops; Esc ends it (the eye stays).
use crate::app::{App, Tgt};
use crate::gizmo::{perp, ray_scene};
use crate::math::*;
use crate::term::Key;

pub const STAND_EYE: f64 = 1.62;
pub const WALK_SPEED: f64 = 1.4;
pub const RUN_SPEED: f64 = 4.2;
pub const WALK_STEP: f64 = 0.6;

#[derive(Clone, Debug)]
pub struct Walk {
    /// the feet, gravity's up there, how fast it falls
    pub p: V3,
    pub up: V3,
    pub fall: f64,
    /// the walking levels: forward (-2…2), sideways (-2…2)
    pub fwd: i32,
    pub side: i32,
}

fn pace(level: i32) -> f64 {
    match level.abs() {
        0 => 0.0,
        1 => WALK_SPEED,
        _ => RUN_SPEED,
    }
    .copysign(level as f64)
}

impl App {
    /// A planet under the eye: the biggest roundish object much bigger than a person (its middle and radius).
    fn walk_planet(&self) -> Option<(V3, f64)> {
        self.scene
            .objects
            .iter()
            .filter(|o| !o.shown().faces.is_empty())
            .map(|o| o.shown().bounds())
            .filter(|b| {
                let s = b.size();
                let (lo, hi) = (s[0].min(s[1]).min(s[2]), s[0].max(s[1]).max(s[2]));
                b.radius > 20.0 * STAND_EYE && lo > 0.8 * hi
            })
            .max_by(|a, b| a.radius.partial_cmp(&b.radius).unwrap())
            .map(|b| (b.center, b.size()[0].max(b.size()[1]).max(b.size()[2]) / 2.0))
    }

    /// Gravity's down at a point: toward the planet's middle, else straight down.
    fn walk_down(&self, p: V3) -> V3 {
        match self.walk_planet() {
            Some((c, _)) if len(sub(c, p)) > 1e-9 => norm(sub(c, p)),
            _ => [0.0, -1.0, 0.0],
        }
    }

    /// The eye at a person's eyes over the feet, looking along `d` (yaw and pitch; the picture keeps its own up).
    fn stand_cam(&mut self, feet: V3, d: V3, up: V3) {
        self.cam.eye = add(feet, mul(up, STAND_EYE));
        let (yaw, pitch) = angles_of(d);
        self.cam.yaw = yaw;
        self.cam.pitch = pitch.clamp(-89.0 * DEG, 89.0 * DEG);
    }

    /// `/walk`, `. .`: down onto the surface below the eye, walking on from there.
    pub fn stand(&mut self) {
        if let Some((p, up, planet)) = self.stand_down() {
            self.walk = Some(Walk { p, up, fall: 0.0, fwd: 0, side: 0 });
            let on = if planet { "planet" } else { "ground" };
            self.note(format!("walk: on the {on}, eyes {STAND_EYE} m up · W S A D walk (twice: run), Space stops · Esc ends it"));
        }
    }

    /// `/stand`: down onto the surface below the eye to look round from there; the keys go on flying.
    pub fn stand_look(&mut self) {
        if self.stand_down().is_some() {
            self.walk = None;
            self.note(format!("stand: eyes {STAND_EYE} m up · /walk (. .) walks on from here"));
        }
    }

    /// The eye down at a person's height over the surface below it: the feet, their up, and whether it is a planet.
    fn stand_down(&mut self) -> Option<(V3, V3, bool)> {
        if self.car.is_some() {
            self.note("stand: you are in the car (Esc gets out)");
            return None;
        }
        if self.edit.is_some() {
            self.note("stand: Q leaves the edit mode first");
            return None;
        }
        let eye = self.cam.eye;
        let down = self.walk_down(eye);
        let planet = self.walk_planet();
        let Some((_, p, hn, _)) = ray_scene(&self.scene.objects, eye, down, &[], 1e9) else {
            self.note(if planet.is_some() { "stand: no surface toward the planet below the eye" } else { "stand: no ground below the eye" });
            return None;
        };
        let face_up = if dot(hn, down) < 0.0 { hn } else { mul(down, -1.0) };
        let up = if planet.is_some() { mul(down, -1.0) } else if face_up[1] > 0.5 { [0.0, 1.0, 0.0] } else { face_up };
        let f = perp(up, self.cam.f());
        // on a little planet the horizon lies below level: the view looks down onto it
        let dip = match planet {
            Some((c, _)) => {
                let r = len(sub(p, c));
                if r > STAND_EYE { (r / (r + STAND_EYE)).acos() } else { 0.0 }
            }
            None => 0.0,
        };
        let d = norm(sub(mul(f, dip.cos()), mul(up, dip.sin())));
        self.vel = [0.0; 3];
        if let Some(sh) = self.ship.as_mut() {
            sh.stop();
        }
        self.target = None;
        self.stand_cam(p, d, up);
        Some((p, up, planet.is_some()))
    }

    pub fn walk_end(&mut self, note: bool) {
        if self.walk.take().is_some() && note {
            self.note("walk: off (the eye stays here)");
        }
    }

    /// The keys while walking; true when used.
    pub fn walk_key(&mut self, k: Key) -> bool {
        let Some(w) = self.walk.as_mut() else { return false };
        match k {
            Key::Char('w' | 'W') => w.fwd = (w.fwd + 1).min(2),
            Key::Char('s' | 'S') => w.fwd = (w.fwd - 1).max(-2),
            Key::Char('d' | 'D') => w.side = (w.side + 1).min(2),
            Key::Char('a' | 'A') => w.side = (w.side - 1).max(-2),
            Key::Char('r' | 'R' | 'f' | 'F') => {}
            Key::Char(' ') => {
                w.fwd = 0;
                w.side = 0;
            }
            Key::Esc => self.walk_end(true),
            _ => return false,
        }
        self.dirty = true;
        true
    }

    /// One step of the walk: true when the eye moved.
    pub fn walk_tick(&mut self, dt: f64) -> bool {
        let Some(w) = self.walk.clone() else { return false };
        if self.edit.is_some() || self.car.is_some() || matches!(self.target, Some(Tgt::Obj(_))) {
            self.walk_end(false);
            return false;
        }
        let fwd = perp(w.up, self.cam.f());
        let right = norm(cross(fwd, w.up));
        let mut p = add(w.p, mul(add(mul(fwd, pace(w.fwd)), mul(right, pace(w.side))), dt));
        let mut fall = w.fall;
        let down = self.walk_down(p);
        let near = ray_scene(&self.scene.objects, sub(p, mul(down, WALK_STEP)), down, &[], WALK_STEP * 2.0);
        match near {
            Some((_, hp, _, _)) if fall == 0.0 => p = hp,
            _ => match ray_scene(&self.scene.objects, sub(p, mul(down, WALK_STEP)), down, &[], 1e7) {
                // nothing below at all: the feet stay where they were
                None if fall == 0.0 => p = w.p,
                None => {}
                Some((_, hp, _, t)) => {
                    fall += 9.81 * dt;
                    let drop = fall * dt;
                    if t - WALK_STEP <= drop {
                        p = hp;
                        fall = 0.0;
                    } else {
                        p = add(p, mul(down, drop));
                    }
                }
            },
        }
        let up = mul(self.walk_down(p), -1.0);
        // the view carried with the feet round a planet: the turn taking the old up to the new turns the view too
        let mut d = self.cam.f();
        let c = dot(w.up, up).clamp(-1.0, 1.0);
        let ax = cross(w.up, up);
        if c < 1.0 - 1e-12 && len(ax) > 1e-12 {
            d = norm(rotate_about(d, [0.0; 3], norm(ax), c.acos()));
        }
        let moved = len(sub(p, w.p)) > 1e-9;
        if let Some(wm) = self.walk.as_mut() {
            wm.p = p;
            wm.up = up;
            wm.fall = fall;
        }
        if moved {
            self.stand_cam(p, d, up);
        }
        moved || fall > 0.0
    }
}
