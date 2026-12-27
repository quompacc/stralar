//! Runde Löcher werden beim Drucken enger, weil sich das Material nach innen zieht.

use crate::region::{Region, Spot};
use crate::thin::far;

/// Mit weniger Ecken ist es kein Kreis.
const CORNERS: usize = 10;
/// So weit darf der Rand vom Kreis abweichen, als Anteil des Radius. Ein Kreis aus zwölf
/// geraden Stücken liegt gerade noch darunter, ein Sechseck nicht.
const OFF: f64 = 0.04;

/// Mitte und Radius, wenn der Rand ein Kreis ist.
fn circle(l: &[Spot]) -> Option<(Spot, f64)> {
    if l.len() < CORNERS {
        return None;
    }
    let (mut double, mut sum) = (0.0, [0.0; 2]);
    for (i, a) in l.iter().enumerate() {
        let b = l[(i + 1) % l.len()];
        let cross = a[0] * b[1] - b[0] * a[1];
        double += cross;
        for k in 0..2 {
            sum[k] += (a[k] + b[k]) * cross;
        }
    }
    let c = sum.map(|v| v / (3.0 * double));
    let radius = l.iter().map(|p| far(*p, c)).fold(0.0, f64::max);
    let round = l.iter().enumerate().all(|(i, a)| {
        let b = l[(i + 1) % l.len()];
        let middle = [0, 1].map(|k| (a[k] + b[k]) / 2.0);
        [*a, middle]
            .iter()
            .all(|p| radius - far(*p, c) <= OFF * radius)
    });
    round.then_some((c, radius))
}

/// Macht den Radius runder Löcher um `by` Millimeter größer. Alles andere bleibt.
pub fn wider_holes(region: &Region, by: f64) -> Region {
    let area = |l: &[Spot]| -> f64 {
        let next = l.iter().cycle().skip(1);
        l.iter()
            .zip(next)
            .map(|(a, b)| a[0] * b[1] - b[0] * a[1])
            .sum()
    };
    let mut changed = false;
    let loops: Vec<Vec<Spot>> = region
        .loops()
        .map(
            |l| match circle(&l).filter(|c| area(&l) < 0.0 && c.1 + by > 0.05) {
                Some((c, radius)) => {
                    changed = true;
                    let share = (radius + by) / radius;
                    let moved = l
                        .iter()
                        .map(|p| [0, 1].map(|k| c[k] + (p[k] - c[k]) * share));
                    moved.collect()
                }
                None => l,
            },
        )
        .collect();
    if changed {
        Region::new(loops)
    } else {
        region.clone()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::region::{disk, square};

    #[test]
    fn only_round_holes_change() {
        let plate = square(0.0, 0.0, 40.0).plus(&disk([60.0, 20.0], 8.0));
        let hexagon = Region::new([(0..12)
            .map(|i| {
                // Ein Sechseck mit einem zusätzlichen Punkt auf jeder Seite
                let a = f64::from(i) * std::f64::consts::TAU / 12.0;
                let r = if i % 2 == 0 { 4.0 } else { 4.0 * 0.866 };
                [10.0 + r * a.cos(), 10.0 + r * a.sin()]
            })
            .collect()]);
        let without = plate.minus(&hexagon);
        let made = wider_holes(&without.minus(&disk([28.0, 28.0], 5.0)), 0.1);
        let want = without.minus(&disk([28.0, 28.0], 5.1));
        assert!((made.area() - want.area()).abs() < 0.02);
        assert_eq!(wider_holes(&without, 0.1), without);
    }
}
