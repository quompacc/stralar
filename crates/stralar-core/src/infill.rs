use crate::params::Pattern;
use crate::region::{Region, Spot};
use crate::waves;

pub type Line = [Spot; 2];

pub(crate) fn turned(p: Spot, degrees: f64) -> Spot {
    let (s, c) = degrees.to_radians().sin_cos();
    [p[0] * c - p[1] * s, p[0] * s + p[1] * c]
}

/// Füllt eine Fläche. `density` 1 heißt voll, `z` zählt nur für Gyroid.
pub fn fill(
    region: &Region,
    pattern: Pattern,
    width: f64,
    density: f64,
    angle: f64,
    shift: f64,
    z: f64,
) -> Vec<Line> {
    if region.is_empty() || width <= 0.0 || density <= 0.0 {
        return Vec::new();
    }
    let gap = width / density.min(1.0);
    // Mehrere Richtungen teilen sich die Menge
    let passes = |n: usize| {
        (0..n)
            .flat_map(|i| {
                let a = angle + 180.0 / n as f64 * i as f64;
                hatch(region, gap * n as f64, a, shift)
            })
            .collect()
    };
    match pattern {
        Pattern::Lines => passes(1),
        Pattern::Grid => passes(2),
        Pattern::Triangles => passes(3),
        Pattern::Concentric => rings(region, width, gap),
        Pattern::Gyroid => waves::gyroid(region, width, density, z),
        Pattern::Honeycomb => waves::honeycomb(region, width, density, angle),
    }
}

/// Parallele Linien. Sie liegen auf einem festen Raster über der ganzen Platte,
/// damit sie in jeder Schicht an derselben Stelle liegen.
fn hatch(region: &Region, gap: f64, angle: f64, shift: f64) -> Vec<Line> {
    let mut edges: Vec<(Spot, Spot)> = Vec::new();
    for l in region.loops() {
        let l: Vec<Spot> = l.into_iter().map(|p| turned(p, -angle)).collect();
        for (i, a) in l.iter().enumerate() {
            let b = l[(i + 1) % l.len()];
            if a[1] != b[1] {
                edges.push(if a[1] < b[1] { (*a, b) } else { (b, *a) });
            }
        }
    }
    let shift = shift.rem_euclid(gap);
    let row = |y: f64| ((y - shift) / gap).ceil() as i64;
    let Some(first) = edges.iter().map(|e| row(e.0[1])).min() else {
        return Vec::new();
    };
    let last = edges.iter().map(|e| row(e.1[1])).max().unwrap_or(first);
    let mut hits: Vec<Vec<f64>> = vec![Vec::new(); (last - first + 1).max(0) as usize];
    for (a, b) in &edges {
        for r in row(a[1])..row(b[1]) {
            let y = r as f64 * gap + shift;
            let k = (y - a[1]) / (b[1] - a[1]);
            hits[(r - first) as usize].push(a[0] + (b[0] - a[0]) * k);
        }
    }
    let mut out = Vec::new();
    for (r, mut xs) in hits.into_iter().enumerate() {
        xs.sort_by(f64::total_cmp);
        let y = (first + r as i64) as f64 * gap + shift;
        for [a, b] in xs.as_chunks::<2>().0 {
            if b - a > 1e-6 {
                out.push([turned([*a, y], angle), turned([*b, y], angle)]);
            }
        }
    }
    out
}

/// Ringe, die dem Rand folgen.
fn rings(region: &Region, width: f64, gap: f64) -> Vec<Line> {
    let mut out = Vec::new();
    let mut now = region.grown(-width / 2.0);
    while !now.is_empty() {
        for l in now.loops() {
            out.extend((0..l.len()).map(|i| [l[i], l[(i + 1) % l.len()]]));
        }
        now = now.grown(-gap);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::region::square;

    fn length(l: &[Line]) -> f64 {
        l.iter()
            .map(|[a, b]| (a[0] - b[0]).hypot(a[1] - b[1]))
            .sum()
    }

    #[test]
    fn every_pattern_uses_the_asked_amount() {
        let r = square(0.0, 0.0, 60.0);
        for pattern in [
            Pattern::Lines,
            Pattern::Grid,
            Pattern::Triangles,
            Pattern::Honeycomb,
            Pattern::Gyroid,
            Pattern::Concentric,
        ] {
            // Gyroid schwankt mit der Höhe, deshalb über viele Schichten gemittelt
            let n = 40;
            let sum: f64 = (0..n)
                .map(|i| {
                    let z = 0.2 * f64::from(i);
                    length(&fill(&r, pattern, 0.4, 0.2, 30.0, 0.0, z))
                })
                .sum();
            let share = sum / f64::from(n) * 0.4 / r.area();
            println!("{pattern:?} {share:.3}");
            assert!((share - 0.2).abs() < 0.03, "{pattern:?}: {share}");
        }
    }

    #[test]
    fn full_lines_leave_nothing_out() {
        let r = square(3.0, 4.0, 20.0).minus(&square(8.0, 8.0, 5.0));
        for angle in [0.0, 45.0, 90.0, 133.0] {
            let l = fill(&r, Pattern::Lines, 0.4, 1.0, angle, 0.0, 0.0);
            assert!((length(&l) * 0.4 / r.area() - 1.0).abs() < 0.03, "{angle}");
        }
    }

    #[test]
    fn nothing_leaves_the_region() {
        let r = square(0.0, 0.0, 30.0).minus(&square(10.0, 10.0, 10.0));
        let (inner, outer) = (r.grown(-0.01), r.grown(0.01));
        for pattern in [Pattern::Grid, Pattern::Honeycomb, Pattern::Gyroid] {
            let l = fill(&r, pattern, 0.4, 0.3, 45.0, 0.0, 1.3);
            let paths: Vec<Vec<Spot>> = l.iter().map(|l| l.to_vec()).collect();
            let kept: f64 = outer
                .clip_lines(&paths)
                .iter()
                .map(|p| length(&[[p[0], p[1]]]))
                .sum();
            assert!((kept - length(&l)).abs() < 0.01 * length(&l), "{pattern:?}");
            assert!(!inner.clip_lines(&paths).is_empty());
        }
    }
}
