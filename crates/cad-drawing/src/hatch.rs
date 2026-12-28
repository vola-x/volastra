//! Section hatching: parallel lines across a region (even-odd over its
//! rings), on the sheet, so spacing is paper millimetres whatever the
//! view's scale.

use crate::geom::{self, P2};

/// Hatch lines across `rings` at `angle` (radians, sheet frame) every
/// `spacing` millimetres; `phase` shifts them (0..1 of a spacing) so
/// neighbouring parts' hatches do not line up.
pub fn lines(rings: &[Vec<P2>], angle: f64, spacing: f64, phase: f64) -> Vec<[P2; 2]> {
    if spacing <= 1e-6 || rings.iter().all(|r| r.len() < 3) {
        return Vec::new();
    }
    // Turn the region so the hatch runs along x, scan, turn back.
    let rot: Vec<Vec<P2>> = rings
        .iter()
        .map(|r| r.iter().map(|p| geom::rotate(*p, -angle)).collect())
        .collect();
    let b = geom::Bounds::of(rot.iter().flatten().copied());
    let mut out = Vec::new();
    let first = ((b.min[1] / spacing).floor() + phase) * spacing;
    let mut y = first;
    let mut guard = 0;
    while y <= b.max[1] && guard < 20_000 {
        guard += 1;
        if y >= b.min[1] {
            let mut xs: Vec<f64> = Vec::new();
            for ring in &rot {
                let n = ring.len();
                for i in 0..n {
                    let a = ring[i];
                    let c = ring[(i + 1) % n];
                    if (a[1] > y) != (c[1] > y) {
                        xs.push(a[0] + (y - a[1]) * (c[0] - a[0]) / (c[1] - a[1]));
                    }
                }
            }
            xs.sort_by(|a, b| a.total_cmp(b));
            for pair in xs.chunks_exact(2) {
                if pair[1] - pair[0] > 1e-9 {
                    out.push([
                        geom::rotate([pair[0], y], angle),
                        geom::rotate([pair[1], y], angle),
                    ]);
                }
            }
        }
        y += spacing;
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hatch_skips_holes() {
        let outer = vec![[0.0, 0.0], [10.0, 0.0], [10.0, 10.0], [0.0, 10.0]];
        let hole = vec![[4.0, 4.0], [6.0, 4.0], [6.0, 6.0], [4.0, 6.0]];
        let l = lines(&[outer, hole], 0.0, 1.0, 0.5);
        assert_eq!(l.len(), 12); // 10 rows, two of them split by the hole
        let through = l.iter().filter(|s| (s[0][1] - 4.5).abs() < 1e-9).count();
        assert_eq!(through, 2);
        let diag = lines(
            &[vec![[0.0, 0.0], [10.0, 0.0], [10.0, 10.0], [0.0, 10.0]]],
            0.785,
            2.0,
            0.0,
        );
        assert!(!diag.is_empty());
        for s in diag {
            for p in s {
                assert!(p[0] > -1e-6 && p[0] < 10.0 + 1e-6 && p[1] > -1e-6 && p[1] < 10.0 + 1e-6);
            }
        }
    }
}
