//! The examiner's signature, "S. Morse": port of Main._examiner_signature.
//! The capital S, a dot, then "Morse" in one stroke, and a flourish
//! underneath. Key points smoothed with a Catmull-Rom spline; each span
//! gets the same time, so long spans are fast (and scratch louder).
//! Units: the x-height, baseline at 0, up < 0; SIGN_WIDTH across.

pub const SIGN_WIDTH: f32 = 4.5;
pub const SIGN_SECONDS: f64 = 1.8;
pub const SIGN_HOLD: f64 = 0.6;
const SIGN_SPAN_SAMPLES: usize = 6;
const SIGN_LIFT_SAMPLES: usize = 10;

#[rustfmt::skip]
const SIGN_STROKES: &[&[[f32; 2]]] = &[
    &[
        [0.6, -1.8], [0.35, -2.05], [0.08, -1.8], [0.15, -1.3], [0.45, -0.95],
        [0.62, -0.45], [0.42, 0.0], [0.12, -0.05], [0.0, -0.3],
    ], // S
    &[[0.78, -0.06], [0.8, -0.02]], // dot
    &[
        [1.05, 0.0], [1.15, -1.0], [1.27, -2.0], [1.37, -1.2], [1.5, -0.45],
        [1.65, -1.2], [1.82, -2.0], [1.87, -1.0], [1.92, 0.0], [2.05, -0.45],
        [2.25, -0.92], [2.42, -0.8], [2.4, -0.2], [2.25, 0.0], [2.12, -0.35],
        [2.25, -0.85], [2.52, -0.85], [2.62, -1.02], [2.78, -0.85], [2.84, -0.4],
        [2.88, 0.0], [3.0, -0.35], [3.15, -1.0], [3.3, -0.5], [3.2, -0.02],
        [3.05, -0.12], [3.32, -0.15], [3.5, -0.35], [3.78, -0.6], [3.68, -0.95],
        [3.48, -0.8], [3.45, -0.3], [3.62, 0.0], [3.88, -0.12], [4.15, -0.55],
    ], // Morse
    &[[1.0, 0.55], [2.2, 0.82], [3.3, 0.72], [4.4, 0.3]], // flourish
];

/// Godot Vector2.cubic_interpolate (Catmull-Rom): from `b` to `c` with `a`
/// before and `d` after.
fn cubic_interpolate(b: [f32; 2], c: [f32; 2], a: [f32; 2], d: [f32; 2], t: f32) -> [f32; 2] {
    let t2 = t * t;
    let t3 = t2 * t;
    let mut out = [0.0; 2];
    for i in 0..2 {
        out[i] = (b[i] * 2.0
            + (-a[i] + c[i]) * t
            + (a[i] * 2.0 - b[i] * 5.0 + c[i] * 4.0 - d[i]) * t2
            + (-a[i] + b[i] * 3.0 - c[i] * 3.0 + d[i]) * t3)
            * 0.5;
    }
    out
}

/// The signature path: (x, y, pen_down) samples.
pub fn examiner_signature() -> Vec<[f32; 3]> {
    let mut out = Vec::new();
    for stroke in SIGN_STROKES {
        let p = stroke;
        for i in 0..p.len() - 1 {
            let a = p[i.saturating_sub(1)];
            let b = p[i];
            let c = p[i + 1];
            let d = p[(i + 2).min(p.len() - 1)];
            for j in 0..SIGN_SPAN_SAMPLES {
                let q = cubic_interpolate(b, c, a, d, j as f32 / SIGN_SPAN_SAMPLES as f32);
                out.push([q[0] / SIGN_WIDTH, q[1], 1.0]);
            }
        }
        let last = p[p.len() - 1];
        out.push([last[0] / SIGN_WIDTH, last[1], 1.0]);
        for _ in 0..SIGN_LIFT_SAMPLES {
            out.push([0.0, 0.0, 0.0]); // pen lifted
        }
    }
    out
}

/// How fast the pen moves at each sample (0 while lifted), for the scratch.
pub fn sign_speeds(path: &[[f32; 3]]) -> Vec<f32> {
    let mut out = vec![0.0; path.len()];
    for i in 1..path.len() {
        let (a, b) = (path[i - 1], path[i]);
        if a[2] > 0.0 && b[2] > 0.0 {
            out[i] = ((b[0] - a[0]) * SIGN_WIDTH).hypot(b[1] - a[1]);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn signature_path_is_sane() {
        let path = examiner_signature();
        assert!(path.len() > 100);
        assert!(path.iter().all(|p| p[0] >= -0.2 && p[0] <= 1.2));
        let speeds = sign_speeds(&path);
        assert_eq!(speeds.len(), path.len());
        assert!(speeds.iter().any(|&s| s > 0.0));
        // lifts produce zero speed
        assert!(speeds.contains(&0.0));
    }
}
