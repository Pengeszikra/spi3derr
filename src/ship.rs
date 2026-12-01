// The starship (spider-paint's vehicle 'starship', the way its star maps fly): W S A D R F are speed levels (each level faster
// than the last: pace), and the speed scales with the distance to the nearest surface (spaceScale), so the same keys cross a
// planet's sky, the Solar System and the gap between galaxies. T turns the ship towards a target and keeps the speed; a braking
// program slows it down as it closes in and stops it at the target's surface (a galaxy only when it comes faster than
// 100 000 ly/s, and only once, so you can fly into it). 1 unit = 1 light year.
use crate::math::*;

pub const UNIT: f64 = 0.25; // ly/s per pace unit at scale 1
pub const SYSTEM_PACE: f64 = 0.2; // the scale per light year of distance
const STEER_RATE: f64 = 3.0;
const BRAKE_S: f64 = 2.0;
const BRAKE_MIN: f64 = 0.5;
const BRAKE_RATE: f64 = 4.0;
const BRAKE_HARD: f64 = 0.6;
const BRAKE_HOLD: f64 = 1.05;
const GALAXY_BRAKE_SPEED: f64 = 1e5;

/// The speed grows faster than the level: 1, 2.7, 5.6, 9.9, 16, … (times UNIT), forwards or backwards.
pub fn pace(l: i32) -> f64 {
    (l.signum() as f64) * (1.7f64.powi(l.abs()) - 1.0) / 0.7
}

/// A length as it reads best: ly, AU or km (spider-paint's lyText).
pub fn ly_text(x: f64) -> String {
    const LY_AU: f64 = 63241.077;
    const LY_KM: f64 = 9.4607304725808e12;
    let f = |v: f64| {
        if v >= 1e9 {
            format!("{:.1}G", v / 1e9)
        } else if v >= 1e6 {
            format!("{:.1}M", v / 1e6)
        } else if v >= 1e4 {
            format!("{:.1}k", v / 1e3)
        } else if v >= 100.0 {
            format!("{v:.0}")
        } else if v >= 1.0 {
            format!("{v:.1}")
        } else {
            format!("{v:.2}")
        }
    };
    if x >= 0.01 || x == 0.0 {
        format!("{} ly", f(x))
    } else if x * LY_AU >= 0.01 {
        format!("{} AU", f(x * LY_AU))
    } else {
        format!("{} km", f(x * LY_KM))
    }
}

#[derive(Clone, Copy, Debug)]
pub struct Body {
    pub at: V3,
    pub size: f64,
    /// a galaxy, a far black hole: not a surface to measure the pace by
    pub far: bool,
    pub galaxy: bool,
}

#[derive(Clone, Debug, Default)]
pub struct Ship {
    pub f: i32,
    pub r: i32,
    pub u: i32,
    pub throttle: f64,
    /// turning towards the target
    pub steer: bool,
    pub braking: bool,
    braked_once: bool,
    /// the last frame's real speed (ly/s) and turn (°/s)
    pub speed: f64,
    pub omega: f64,
    /// the speed the levels ask for (before the braking program)
    pub set: f64,
    pub scale: f64,
}

/// What the ship flies by: the eye and its axes, the bodies, the target (its body).
pub struct Ctx<'a> {
    pub bodies: &'a [Body],
    pub target: Option<Body>,
}

impl Ship {
    pub fn new() -> Ship {
        Ship { throttle: 1.0, braking: true, scale: 1.0, ..Default::default() }
    }
    pub fn moving(&self) -> bool {
        self.f != 0 || self.r != 0 || self.u != 0 || self.steer
    }
    pub fn stop(&mut self) {
        self.f = 0;
        self.r = 0;
        self.u = 0;
        self.throttle = 1.0;
    }
    /// a key: w s a d r f
    pub fn level(&mut self, c: char) {
        match c {
            'w' => self.f += 1,
            's' => self.f -= 1,
            'd' => self.r += 1,
            'a' => self.r -= 1,
            'r' => self.u += 1,
            'f' => self.u -= 1,
            _ => {}
        }
        self.throttle = 1.0;
        self.braked_once = false;
    }
    /// A new target: turn towards it, brake at it.
    pub fn aim(&mut self) {
        self.steer = true;
        self.braking = true;
        self.braked_once = false;
    }

    /// The distance to the nearest surface (and, flying to it, the target's middle): what the speed scales by.
    fn near(&self, eye: V3, c: &Ctx) -> f64 {
        let mut d = f64::INFINITY;
        for b in c.bodies.iter().filter(|b| !b.far) {
            d = d.min(len(sub(b.at, eye)) - b.size);
        }
        if let Some(t) = c.target.filter(|t| !t.far) {
            d = d.max(len(sub(t.at, eye)));
        }
        if d.is_finite() { d } else { 1.0 / SYSTEM_PACE }
    }

    /// One step: turns the camera (yaw, pitch: spi3derr's) towards the target, moves the eye. Returns the new eye and
    /// angles; `None` for the target means it was let go (flown past).
    pub fn step(&mut self, dt: f64, eye: V3, yaw: f64, pitch: f64, c: &Ctx) -> (V3, f64, f64, bool) {
        self.scale = (self.near(eye, c) * SYSTEM_PACE).clamp(1e-14, 1.0);
        let (mut yaw, mut pitch) = (yaw, pitch);
        let mut keep = true;
        let (y0, p0) = (yaw, pitch);
        if let Some(t) = c.target {
            let d = sub(t.at, eye);
            let l = len(d).max(1e-300);
            let fw = forward(yaw, pitch);
            if !self.steer && self.f > 0 && dot(d, fw) < 0.0 {
                keep = false; // flown past it: the flight goes on
            } else if self.steer {
                let (wy, wp) = angles_of(d);
                let k = 1.0 - (-dt * STEER_RATE).exp();
                let mut dy = wy - yaw;
                while dy > std::f64::consts::PI {
                    dy -= std::f64::consts::TAU;
                }
                while dy < -std::f64::consts::PI {
                    dy += std::f64::consts::TAU;
                }
                yaw += dy * k;
                pitch += (wp - pitch) * k;
                let off = (dot(d, forward(yaw, pitch)) / l).clamp(-1.0, 1.0).acos();
                if off < 0.01 {
                    self.steer = false;
                }
            }
        }
        let f = forward(yaw, pitch);
        let r0 = norm(cross(f, [0.0, 1.0, 0.0]));
        let r = if len(r0) < 0.5 { [yaw.cos(), 0.0, yaw.sin()] } else { r0 };
        let u = cross(r, f);
        let unit = UNIT * self.scale;
        let pv = add(add(mul(f, pace(self.f)), mul(r, pace(self.r))), mul(u, pace(self.u)));
        self.set = len(pv) * unit;
        if keep && self.braking {
            if let Some(t) = c.target {
                self.brake(pv, unit, eye, t, dt);
            }
        }
        let v = mul(add(add(mul(f, pace(self.f)), mul(r, pace(self.r))), mul(u, pace(self.u))), unit * self.throttle);
        self.speed = len(v);
        self.omega = ((yaw - y0).powi(2) + (pitch - p0).powi(2)).sqrt() / dt.max(1e-6) / DEG;
        (add(eye, mul(v, dt)), yaw, pitch, keep)
    }

    fn brake(&mut self, v: V3, unit: f64, eye: V3, t: Body, dt: f64) {
        let full = len(v) * unit;
        if full == 0.0 {
            return;
        }
        let d = sub(t.at, eye);
        let l = len(d).max(1e-300);
        if dot(d, v) <= 0.0 {
            return; // not closing in
        }
        if t.galaxy {
            if l <= t.size * BRAKE_HOLD {
                return;
            }
            if !self.braked_once {
                if full * self.throttle < GALAXY_BRAKE_SPEED {
                    return;
                }
                self.braked_once = true;
            }
        }
        let rest = l - (t.size * BRAKE_HOLD).max(1e-13);
        if rest <= (t.size * 0.02).max(1e-14) {
            if t.galaxy {
                self.braking = false;
            }
            self.stop(); // arrived: the ship stands
            return;
        }
        let floor = BRAKE_MIN.min(rest * 4.0);
        let want = (floor.max(rest / BRAKE_S) / full).min(1.0);
        if want < self.throttle {
            self.throttle += (want - self.throttle) * (1.0 - (-dt * BRAKE_RATE).exp());
        }
        self.throttle = self.throttle.min((rest / BRAKE_HARD) / full);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pace_and_lengths_read_as_spider_paint() {
        assert_eq!(pace(0), 0.0);
        assert!((pace(1) - 1.0).abs() < 1e-12 && (pace(2) - 2.7).abs() < 1e-9 && pace(-1) == -1.0);
        assert_eq!(ly_text(4.2), "4.2 ly");
        assert_eq!(ly_text(1.0 / 63241.077), "1.0 AU");
        assert!(ly_text(1e-12).ends_with(" km"));
    }

    #[test]
    fn a_target_is_turned_to_and_the_ship_stops_at_its_surface() {
        let sun = Body { at: [0.0, 0.0, -1e-4], size: 1e-6, far: false, galaxy: false };
        let ctx = Ctx { bodies: &[sun], target: Some(sun) };
        let mut s = Ship::new();
        s.aim();
        // looking away (yaw 90°): first it turns
        let (mut eye, mut yaw, mut pitch) = ([0.0; 3], 90.0 * DEG, 0.0);
        for _ in 0..200 {
            (eye, yaw, pitch, _) = s.step(1.0 / 60.0, eye, yaw, pitch, &ctx);
        }
        assert!(!s.steer && yaw.abs() < 0.02, "{yaw}");
        for _ in 0..3 {
            s.level('w');
        }
        let mut t = 0.0;
        while s.f > 0 && t < 120.0 {
            (eye, yaw, pitch, _) = s.step(1.0 / 60.0, eye, yaw, pitch, &ctx);
            t += 1.0 / 60.0;
        }
        let d = len(sub(sun.at, eye));
        assert!(s.f == 0 && d > sun.size && d < sun.size * 1.2, "stopped at {d} after {t} s");
    }
}
