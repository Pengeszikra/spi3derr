// /drive-car: the car of spider-paint in the terminal. 1 unit = 1 metre. It keeps to the ground (the highest not-steep surface
// under it, looked for from CAR_STEP above the car, so it climbs slopes and kerbs but not onto roofs), turns as a bicycle model
// (wheelbase BASE, the wheels turn less at speed: never more than GRIP sideways), the keys as racing games have them.
//
// A terminal tells when a key goes down and repeats it while held, but never when it is let go. So a key holds for a while after
// each press: the first press long enough to cover the keyboard's repeat delay (FIRST), each repeat a little (REPEAT). A terminal
// repeats only the last key pressed: a key already held (↑ gas) stays held while another one (← steer) keeps repeating.
use crate::math::*;
use crate::scene::Scene;

pub const EYE: f64 = 1.3;
pub const PITCH: f64 = -0.05; // rad: straight ahead, a little down at the road
const BASE: f64 = 2.7;
const STEER: f64 = 0.6; // rad, the front wheels at full lock
const ACCEL: f64 = 3.5;
const TOP: f64 = 50.0; // m/s (180 km/h)
const BRAKE: f64 = 9.0;
const STEP: f64 = 1.5;
const GRIP: f64 = 6.0; // m/s²
const KEY_STEER: f64 = 0.35; // s from the middle to full lock
const KEY_RETURN: f64 = 0.22; // s from full lock back to the middle
const KEY_GAS: f64 = 0.25; // s to full gas (or full brake)
const REV_TOP: f64 = 7.0; // m/s backwards
const REV_ACCEL: f64 = 2.5;
const HANDBRAKE: f64 = 12.0;
const ROLL: f64 = 0.35;
const AIR: f64 = 0.0009;
const FIRST: f64 = 0.55; // s a fresh press holds (the keyboard's repeat delay is ~0.5 s)
const REPEAT: f64 = 0.12; // s a repeat holds (repeats come every ~0.03–0.08 s)

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Pedal {
    Gas,
    Back,
    Left,
    Right,
    Hand,
}
const PEDALS: usize = 5;

/// The ground: the scene's not-steep triangles in a grid over x-z (a query looks only at one cell's triangles).
pub struct Ground {
    tris: Vec<[V3; 3]>,
    x0: f64,
    z0: f64,
    /// the far corner of the ground (x, z)
    end: (f64, f64),
    cell: f64,
    cells: std::collections::HashMap<(i64, i64), Vec<u32>>,
    big: Vec<u32>,
}

impl Ground {
    pub fn of(scene: &Scene) -> Ground {
        let mut tris = vec![];
        let (mut x0, mut z0, mut x1, mut z1) = (f64::INFINITY, f64::INFINITY, f64::NEG_INFINITY, f64::NEG_INFINITY);
        for o in &scene.objects {
            let o = o.shown();
            let p = &o.positions;
            for f in &o.faces {
                for k in 1..f.v.len().saturating_sub(1) {
                    let (Some(&a), Some(&b), Some(&c)) = (p.get(f.v[0] as usize), p.get(f.v[k] as usize), p.get(f.v[k + 1] as usize)) else { continue };
                    let n = cross(sub(b, a), sub(c, a));
                    if n[1].abs() < 0.1 * len(n) || len(n) == 0.0 {
                        continue; // a wall: not ground
                    }
                    for q in [a, b, c] {
                        x0 = x0.min(q[0]);
                        x1 = x1.max(q[0]);
                        z0 = z0.min(q[2]);
                        z1 = z1.max(q[2]);
                    }
                    tris.push([a, b, c]);
                }
            }
        }
        let n = tris.len().max(1) as f64;
        let cell = if tris.is_empty() { 1.0 } else { ((((x1 - x0) * (z1 - z0)) / n).sqrt() * 2.0).max(0.5) };
        let mut g = Ground { tris: vec![], x0, z0, end: (x1, z1), cell, cells: Default::default(), big: vec![] };
        for (t, tr) in tris.iter().enumerate() {
            let (ia, ib) = (g.ix(tr.iter().map(|q| q[0]).fold(f64::INFINITY, f64::min)), g.ix(tr.iter().map(|q| q[0]).fold(f64::NEG_INFINITY, f64::max)));
            let (ja, jb) = (g.iz(tr.iter().map(|q| q[2]).fold(f64::INFINITY, f64::min)), g.iz(tr.iter().map(|q| q[2]).fold(f64::NEG_INFINITY, f64::max)));
            if (ib - ia + 1) * (jb - ja + 1) > 1024 {
                g.big.push(t as u32);
                continue;
            }
            for i in ia..=ib {
                for j in ja..=jb {
                    g.cells.entry((i, j)).or_default().push(t as u32);
                }
            }
        }
        g.tris = tris;
        g
    }
    fn ix(&self, x: f64) -> i64 {
        ((x - self.x0) / self.cell).floor() as i64
    }
    fn iz(&self, z: f64) -> i64 {
        ((z - self.z0) / self.cell).floor() as i64
    }
    pub fn is_empty(&self) -> bool {
        self.tris.is_empty()
    }
    /// The highest surface at (x, z) below `y`.
    pub fn height(&self, x: f64, y: f64, z: f64) -> Option<f64> {
        let list = self.cells.get(&(self.ix(x), self.iz(z)));
        let mut best: Option<f64> = None;
        for &t in list.into_iter().flatten().chain(self.big.iter()) {
            let [a, b, c] = self.tris[t as usize];
            let d = (b[2] - c[2]) * (a[0] - c[0]) + (c[0] - b[0]) * (a[2] - c[2]);
            if d == 0.0 {
                continue;
            }
            let l1 = ((b[2] - c[2]) * (x - c[0]) + (c[0] - b[0]) * (z - c[2])) / d;
            let l2 = ((c[2] - a[2]) * (x - c[0]) + (a[0] - c[0]) * (z - c[2])) / d;
            let l3 = 1.0 - l1 - l2;
            if l1 < -1e-9 || l2 < -1e-9 || l3 < -1e-9 {
                continue;
            }
            let h = l1 * a[1] + l2 * b[1] + l3 * c[1];
            if h <= y && best.is_none_or(|b| h > b) {
                best = Some(h);
            }
        }
        best
    }
}

pub struct Car {
    /// where the wheels touch the ground
    pub p: V3,
    pub heading: f64,
    /// m/s, negative backwards
    pub v: f64,
    /// -1 … 1 (full lock left … right)
    pub steer: f64,
    /// -1 … 1 (full brake / reverse … full gas)
    pub throttle: f64,
    /// how long each key still holds (s)
    held: [f64; PEDALS],
    ground: Ground,
}

impl Car {
    /// The car stands on the ground under the eye (or, when there is none below, the ground anywhere under it), facing `heading`.
    pub fn new(scene: &Scene, eye: V3, heading: f64) -> Car {
        let ground = Ground::of(scene);
        let g = ground.height(eye[0], eye[1], eye[2]).or_else(|| ground.height(eye[0], eye[1] + 1e5, eye[2]));
        // (no ground under the eye, the scene seen from outside: the car starts in the middle of the ground)
        let (x, z) = if g.is_some() || ground.is_empty() { (eye[0], eye[2]) } else { ((ground.x0 + ground.end.0) / 2.0, (ground.z0 + ground.end.1) / 2.0) };
        let g = g.or_else(|| ground.height(x, 1e9, z));
        Car { p: [x, g.unwrap_or(eye[1] - EYE), z], heading, v: 0.0, steer: 0.0, throttle: 0.0, held: [0.0; PEDALS], ground }
    }
    pub fn has_ground(&self) -> bool {
        !self.ground.is_empty()
    }
    pub fn eye(&self) -> V3 {
        [self.p[0], self.p[1] + EYE, self.p[2]]
    }
    pub fn kmh(&self) -> f64 {
        self.v * 3.6
    }
    fn on(&self, k: Pedal) -> bool {
        self.held[k as usize] > 0.0
    }
    /// A key went down (or repeats).
    pub fn press(&mut self, k: Pedal) {
        let i = k as usize;
        let fresh = self.held[i] <= 0.0;
        // the opposite key lets go at once (the terminal repeats only the last one)
        let other = match k {
            Pedal::Left => Some(Pedal::Right),
            Pedal::Right => Some(Pedal::Left),
            Pedal::Gas => Some(Pedal::Back),
            Pedal::Back => Some(Pedal::Gas),
            Pedal::Hand => None,
        };
        if let Some(o) = other {
            self.held[o as usize] = 0.0;
        }
        self.held[i] = if fresh { FIRST } else { REPEAT.max(self.held[i]) };
        // the others still held stay held while this one repeats
        for j in 0..PEDALS {
            if j != i && self.held[j] > 0.0 {
                self.held[j] = self.held[j].max(self.held[i]);
            }
        }
    }
    /// A key let go (only a desktop window can tell).
    pub fn lift(&mut self, k: Pedal) {
        self.held[k as usize] = 0.0;
    }
    /// Is anything still happening (the picture needs drawing)?
    pub fn moving(&self) -> bool {
        self.v != 0.0 || self.steer != 0.0 || self.throttle != 0.0 || self.held.iter().any(|h| *h > 0.0)
    }
    pub fn step(&mut self, dt: f64) {
        let towards = |x: f64, t: f64, s: f64| if x < t { (x + s).min(t) } else { (x - s).max(t) };
        let sx = self.on(Pedal::Right) as i32 - self.on(Pedal::Left) as i32;
        if sx != 0 {
            let counter = self.steer != 0.0 && self.steer.signum() as i32 != sx;
            self.steer = towards(self.steer, sx as f64, dt / KEY_STEER * if counter { 2.0 } else { 1.0 });
        } else {
            self.steer = towards(self.steer, 0.0, dt / KEY_RETURN);
        }
        let (up, down) = (self.on(Pedal::Gas), self.on(Pedal::Back));
        let want = if up && !down { 1.0 } else if down && !up { -1.0 } else { 0.0 };
        self.throttle = towards(self.throttle, want, dt / KEY_GAS);
        let (v, t, hand) = (self.v, self.throttle, self.on(Pedal::Hand));
        let a = if hand {
            -v.signum() * HANDBRAKE
        } else if t > 0.0 {
            if v < -0.05 { t * BRAKE } else { t * ACCEL * (1.0 - v / TOP).max(0.0) }
        } else if t < 0.0 {
            if v > 0.05 { t * BRAKE } else { t * REV_ACCEL * (1.0 + v / REV_TOP).max(0.0) }
        } else {
            -v.signum() * (ROLL + AIR * v * v)
        };
        let nv = v + a * dt;
        // braking (or rolling out) stops at zero, it does not push the car the other way
        let stops = t == 0.0 || hand || (t > 0.0 && v < 0.0) || (t < 0.0 && v > 0.0);
        self.v = if stops && v != 0.0 && nv.signum() != v.signum() { 0.0 } else { nv };
        if v == 0.0 && (t == 0.0 || hand) {
            self.v = 0.0;
        }
        let lock = STEER.min((GRIP * BASE / (self.v * self.v).max(1e-6)).atan());
        self.heading += self.v / BASE * (self.steer * lock).tan() * dt;
        let (nx, nz) = (self.p[0] + self.heading.sin() * self.v * dt, self.p[2] - self.heading.cos() * self.v * dt);
        let g = self.ground.height(nx, self.p[1] + STEP, nz);
        self.p = [nx, g.unwrap_or(self.p[1]), nz];
        for h in &mut self.held {
            *h = (*h - dt).max(0.0);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mesh::{Face, Mesh};
    use crate::scene::Object;

    fn slope() -> Scene {
        // a 200 m square road rising 1 m in every 10 m towards -z, and a wall standing on it
        let mut s = Scene::empty("slope");
        let road = Mesh { positions: vec![[-100.0, -10.0, 100.0], [100.0, -10.0, 100.0], [100.0, 10.0, -100.0], [-100.0, 10.0, -100.0]], faces: vec![Face { v: vec![0, 1, 2, 3], ..Default::default() }], ..Default::default() };
        let wall = Mesh { positions: vec![[-5.0, 0.0, -20.0], [5.0, 0.0, -20.0], [5.0, 30.0, -20.0], [-5.0, 30.0, -20.0]], faces: vec![Face { v: vec![0, 1, 2, 3], ..Default::default() }], ..Default::default() };
        s.objects.push(Object::new("road", road));
        s.objects.push(Object::new("wall", wall));
        s
    }

    #[test]
    fn the_ground_is_the_highest_surface_below_and_walls_are_not_ground() {
        let s = slope();
        let g = Ground::of(&s);
        assert_eq!(g.tris.len(), 2);
        let h = g.height(0.0, 50.0, -20.0).unwrap();
        assert!((h - 2.0).abs() < 1e-9, "{h}");
        assert_eq!(g.height(0.0, 1.0, -20.0), None); // the probe is under the road
        assert_eq!(g.height(500.0, 50.0, 0.0), None);
    }

    #[test]
    fn gas_drives_ahead_up_the_slope_and_steering_turns() {
        let s = slope();
        let mut c = Car::new(&s, [0.0, 3.0, 50.0], 0.0);
        assert!((c.p[1] + 5.0).abs() < 1e-9);
        for _ in 0..120 {
            c.press(Pedal::Gas);
            c.step(1.0 / 30.0);
        }
        assert!(c.v > 5.0 && c.p[2] < 50.0, "{} {:?}", c.v, c.p);
        assert!((c.p[1] - (-c.p[2] / 10.0)).abs() < 1e-6, "keeps to the road: {:?}", c.p);
        assert_eq!(c.heading, 0.0);
        // ← while the gas is held: the gas stays (the terminal repeats only the last key) and the car turns left
        let v = c.v;
        for _ in 0..30 {
            c.press(Pedal::Left);
            c.step(1.0 / 30.0);
        }
        assert!(c.heading < -0.05 && c.v > v, "{} {}", c.heading, c.v);
        // let go: the wheel comes back, the car rolls out slowly
        for _ in 0..60 {
            c.step(1.0 / 30.0);
        }
        assert_eq!(c.steer, 0.0);
        assert_eq!(c.throttle, 0.0);
        assert!(c.v > 0.0);
    }

    #[test]
    fn down_brakes_then_reverses_and_the_handbrake_stops() {
        let s = slope();
        let mut c = Car::new(&s, [0.0, 3.0, 50.0], 0.0);
        c.v = 10.0;
        let mut stopped = false;
        for _ in 0..300 {
            c.press(Pedal::Back);
            c.step(1.0 / 30.0);
            stopped |= c.v.abs() < 1e-9;
        }
        assert!(stopped);
        assert!(c.v < -5.0 && c.v >= -REV_TOP, "{}", c.v);
        for _ in 0..30 {
            c.press(Pedal::Hand);
            c.step(1.0 / 30.0);
        }
        assert_eq!(c.v, 0.0);
    }

    #[test]
    fn from_outside_the_car_starts_in_the_middle_of_the_ground() {
        let s = slope();
        let c = Car::new(&s, [500.0, 80.0, 500.0], 0.0);
        assert!(c.p[0].abs() < 1e-9 && c.p[2].abs() < 1e-9 && c.p[1].abs() < 1e-9, "{:?}", c.p);
    }

    #[test]
    fn a_first_press_holds_over_the_repeat_delay_and_then_lets_go() {
        let s = slope();
        let mut c = Car::new(&s, [0.0, 3.0, 50.0], 0.0);
        c.press(Pedal::Gas);
        for _ in 0..15 {
            c.step(1.0 / 30.0); // 0.5 s: no repeat yet, still held
        }
        assert!(c.throttle == 1.0);
        for _ in 0..30 {
            c.step(1.0 / 30.0);
        }
        assert_eq!(c.throttle, 0.0);
    }
}
