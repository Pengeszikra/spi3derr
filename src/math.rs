// Vectors and turns: [f64; 3] with free functions (as the engine's vec.js), and a rotation about an axis.
pub type V3 = [f64; 3];

pub fn add(a: V3, b: V3) -> V3 {
    [a[0] + b[0], a[1] + b[1], a[2] + b[2]]
}
pub fn sub(a: V3, b: V3) -> V3 {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}
pub fn mul(a: V3, k: f64) -> V3 {
    [a[0] * k, a[1] * k, a[2] * k]
}
pub fn dot(a: V3, b: V3) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}
pub fn cross(a: V3, b: V3) -> V3 {
    [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]]
}
pub fn len(a: V3) -> f64 {
    dot(a, a).sqrt()
}
pub fn norm(a: V3) -> V3 {
    let l = len(a);
    if l < 1e-300 {
        [0.0, 0.0, 0.0]
    } else {
        mul(a, 1.0 / l)
    }
}
pub fn lerp(a: V3, b: V3, t: f64) -> V3 {
    add(a, mul(sub(b, a), t))
}

/// Rodrigues: `p` turned by `angle` (radians, right hand) about the unit `axis` through `pivot`.
pub fn rotate_about(p: V3, pivot: V3, axis: V3, angle: f64) -> V3 {
    let v = sub(p, pivot);
    let (s, c) = angle.sin_cos();
    let k = axis;
    let r = add(add(mul(v, c), mul(cross(k, v), s)), mul(k, dot(k, v) * (1.0 - c)));
    add(pivot, r)
}

/// The view direction of a camera with this yaw / pitch (yaw 0 looks along -z, positive yaw turns right, pitch up).
pub fn forward(yaw: f64, pitch: f64) -> V3 {
    let (sy, cy) = yaw.sin_cos();
    let (sp, cp) = pitch.sin_cos();
    [sy * cp, sp, -cy * cp]
}

/// The yaw / pitch that look along `d`.
pub fn angles_of(d: V3) -> (f64, f64) {
    let d = norm(d);
    (d[0].atan2(-d[2]), d[1].clamp(-1.0, 1.0).asin())
}

pub const DEG: f64 = std::f64::consts::PI / 180.0;

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn turns() {
        let p = rotate_about([1.0, 0.0, 0.0], [0.0; 3], [0.0, 1.0, 0.0], 90.0 * DEG);
        assert!((p[0]).abs() < 1e-12 && (p[2] + 1.0).abs() < 1e-12);
        let f = forward(0.3, -0.2);
        let (y, pi) = angles_of(f);
        assert!((y - 0.3).abs() < 1e-12 && (pi + 0.2).abs() < 1e-12);
    }
}
