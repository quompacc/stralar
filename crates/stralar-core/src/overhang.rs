//! Misst an jeder Stelle einer Wand, wie viel von der Bahn in der Luft liegt.

use crate::order::{Bead, mix};
use crate::region::{Region, Spot};
use crate::thin::far;
use crate::travel::Zone;
use std::cell::OnceCell;

/// Grenzen der Stufen: So viel der Bahnbreite darf überstehen. Die erste hat etwas
/// Spielraum, sonst zählte schon eine senkrechte Wand.
const STEPS: [f64; 5] = [0.1, 0.25, 0.5, 0.75, 1.0];
/// Kürzere Stücke lohnen kein eigenes Tempo, in Millimetern.
const SHORT: f64 = 0.1;

/// Die Schicht darunter, um die Stufen erweitert. Gerechnet wird nur, was gebraucht wird.
pub struct Below<'a> {
    outline: &'a Region,
    width: f64,
    zones: [OnceCell<Zone>; 5],
}

impl<'a> Below<'a> {
    pub fn new(outline: &'a Region, width: f64) -> Self {
        Self {
            outline,
            width,
            zones: Default::default(),
        }
    }

    fn zone(&self, step: usize) -> &Zone {
        self.zones[step].get_or_init(|| {
            let by = (STEPS[step] - 0.5) * self.width;
            Zone::new(&self.outline.grown(by))
        })
    }

    /// Teilt eine Bahn an den Grenzen und trägt die Stufe ein, 0 bis 5.
    pub fn mark(&self, beads: &mut Vec<Bead>) {
        for step in 0..STEPS.len() {
            let zone = self.zone(step);
            let mut out: Vec<Bead> = Vec::with_capacity(beads.len());
            let mut beyond = false;
            for w in beads.windows(2) {
                let (a, b) = (w[0], w[1]);
                // Nur was schon eine Stufe höher liegt, kann noch höher liegen
                if usize::from(a.over) < step {
                    out.push(a);
                    continue;
                }
                let length = far(a.at, b.at);
                let mut cuts = vec![0.0];
                for t in zone.crossings(a.at, b.at) {
                    if (t - cuts[cuts.len() - 1]) * length > SHORT && (1.0 - t) * length > SHORT {
                        cuts.push(t);
                    }
                }
                for (i, t) in cuts.iter().enumerate() {
                    let end = cuts.get(i + 1).copied().unwrap_or(1.0);
                    let middle: Spot = mix(&a, &b, (t + end) / 2.0).at;
                    let mut bead = mix(&a, &b, *t);
                    if !zone.contains(middle) {
                        bead.over = step as u8 + 1;
                        beyond = true;
                    }
                    out.push(bead);
                }
            }
            out.extend(beads.last());
            *beads = out;
            if !beyond {
                return;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::region::square;

    fn path(points: &[Spot]) -> Vec<Bead> {
        points.iter().map(|p| Bead::plain(*p, 0.4)).collect()
    }

    fn overs(below: &Region, points: &[Spot]) -> Vec<(u8, f64)> {
        let mut b = path(points);
        Below::new(below, 0.4).mark(&mut b);
        b.windows(2)
            .map(|w| (w[0].over, far(w[0].at, w[1].at)))
            .collect()
    }

    #[test]
    fn a_wall_above_a_wall_is_held() {
        let below = square(0.0, 0.0, 20.0);
        assert_eq!(overs(&below, &[[0.2, 1.0], [0.2, 19.0]]), [(0, 18.0)]);
    }

    #[test]
    fn the_step_grows_with_the_distance() {
        let below = square(0.0, 0.0, 20.0);
        for (x, step) in [(0.15, 1), (0.05, 2), (-0.05, 3), (-0.15, 4), (-0.3, 5)] {
            let o = overs(&below, &[[x, 1.0], [x, 19.0]]);
            assert_eq!(o, [(step, 18.0)], "{x}");
        }
    }

    #[test]
    fn a_line_out_into_the_air_is_split() {
        let o = overs(&square(0.0, 0.0, 20.0), &[[10.0, 10.0], [30.0, 10.0]]);
        assert_eq!(o.first().unwrap().0, 0);
        assert_eq!(o.last().unwrap().0, 5);
        assert!((o.first().unwrap().1 - 9.84).abs() < 0.2);
        assert!((o.iter().map(|o| o.1).sum::<f64>() - 20.0).abs() < 1e-9);
    }
}
