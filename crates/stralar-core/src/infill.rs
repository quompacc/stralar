//! Füllt Flächen mit Bahnen.

use crate::params::Pattern;
use crate::region::{Region, Spot};
use crate::rows::Rows;
use crate::waves;

/// Eine offene Bahn. Bei Ringen ist der letzte Punkt wieder der erste.
pub type Line = Vec<Spot>;

pub(crate) fn turned(p: Spot, degrees: f64) -> Spot {
    let (s, c) = degrees.to_radians().sin_cos();
    [p[0] * c - p[1] * s, p[0] * s + p[1] * c]
}

/// Wie eine Fläche gefüllt wird. Längen in Millimetern, Winkel in Grad.
#[derive(Debug, Clone, Copy)]
pub struct Fill {
    pub pattern: Pattern,
    pub width: f64,
    /// 1 heißt voll.
    pub density: f64,
    pub angle: f64,
    /// Versatz des Rasters quer zu den Linien.
    pub shift: f64,
    /// Höhe der Schicht, zählt nur für Gyroid und Crosshatch.
    pub z: f64,
    /// Nachbarn werden am Rand verbunden, wenn der Weg dort höchstens so viele
    /// Linienabstände lang ist. 0 verbindet nichts.
    pub link: f64,
}

impl Fill {
    /// Geschlossene Fläche ohne Verbindungen.
    pub fn full(pattern: Pattern, width: f64, angle: f64) -> Self {
        Self {
            pattern,
            width,
            density: 1.0,
            angle,
            shift: 0.0,
            z: 0.0,
            link: 0.0,
        }
    }
}

/// Bei [`Pattern::Monotonic`] und [`Pattern::Strokes`] zählt die Reihenfolge der
/// Bahnen, sonst ist sie beliebig.
pub fn fill(region: &Region, f: &Fill) -> Vec<Line> {
    if region.is_empty() || f.width <= 0.0 || f.density <= 0.0 {
        return Vec::new();
    }
    let gap = f.width / f.density.min(1.0);
    // Mehrere Richtungen teilen sich die Menge
    let crossed = |n: usize| {
        let gap = gap * n as f64;
        let angles = (0..n).map(|i| f.angle + 180.0 / n as f64 * i as f64);
        Rows::new(region, gap, angles, f.shift).joined(f.link * gap)
    };
    let single = |link: f64| Rows::new(region, gap, [f.angle], f.shift).in_order(link * gap);
    match f.pattern {
        Pattern::Lines => crossed(1),
        Pattern::Grid => crossed(2),
        Pattern::Triangles => crossed(3),
        Pattern::Monotonic => single(f.link),
        Pattern::Strokes => single(0.0),
        Pattern::Concentric => rings(region, f.width, gap),
        Pattern::Gyroid => waves::gyroid(region, f.width, f.density, f.z),
        Pattern::Crosshatch => waves::crosshatch(region, f.width, f.density, f.angle, f.z),
        Pattern::Honeycomb => waves::honeycomb(region, f.width, f.density, f.angle),
    }
}

/// Ringe, die dem Rand folgen, von außen nach innen.
fn rings(region: &Region, width: f64, gap: f64) -> Vec<Line> {
    let mut out = Vec::new();
    let mut now = region.grown(-width / 2.0);
    while !now.is_empty() {
        out.extend(now.loops().map(|mut l| {
            l.push(l[0]);
            l
        }));
        now = now.grown(-gap);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::region::square;
    use crate::thin::far;

    fn length(l: &[Line]) -> f64 {
        l.iter()
            .flat_map(|l| l.windows(2))
            .map(|w| far(w[0], w[1]))
            .sum()
    }

    fn sparse(pattern: Pattern, density: f64, angle: f64, z: f64) -> Fill {
        Fill {
            density,
            z,
            ..Fill::full(pattern, 0.4, angle)
        }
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
            Pattern::Crosshatch,
            Pattern::Concentric,
        ] {
            // Manche schwanken mit der Höhe, deshalb über viele Schichten gemittelt
            let n = 40;
            let sum: f64 = (0..n)
                .map(|i| {
                    let z = 0.2 * f64::from(i);
                    length(&fill(&r, &sparse(pattern, 0.2, 30.0, z)))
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
            let l = fill(&r, &Fill::full(Pattern::Monotonic, 0.4, angle));
            assert!((length(&l) * 0.4 / r.area() - 1.0).abs() < 0.03, "{angle}");
        }
    }

    #[test]
    fn nothing_leaves_the_region() {
        let r = square(0.0, 0.0, 30.0).minus(&square(10.0, 10.0, 10.0));
        let (inner, outer) = (r.grown(-0.01), r.grown(0.01));
        for pattern in [
            Pattern::Grid,
            Pattern::Honeycomb,
            Pattern::Gyroid,
            Pattern::Crosshatch,
        ] {
            let l = fill(&r, &sparse(pattern, 0.3, 45.0, 1.3));
            let paths = l.clone();
            let kept: f64 = outer
                .clip_lines(&paths)
                .iter()
                .map(|p| length(std::slice::from_ref(p)))
                .sum();
            assert!((kept - length(&l)).abs() < 0.01 * length(&l), "{pattern:?}");
            assert!(!inner.clip_lines(&paths).is_empty());
        }
    }
}
