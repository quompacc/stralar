//! Punkte einer Bahn und was man mit ihnen machen kann.

use crate::region::Spot;
use crate::seam::Scarf;
use crate::thin::far;

/// Ein Punkt einer Bahn.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Bead {
    pub at: Spot,
    pub width: f64,
    /// Höhe der Düse in der Schicht: 0 unten, 1 oben. Sonst immer 1.
    pub rise: f64,
    /// Anteil des Materials einer vollen Bahn.
    pub flow: f64,
    /// Wie weit das Stück bis zum nächsten Punkt übersteht: 0 gar nicht, 1 bis 4 je ein
    /// Viertel der Breite mehr, 5 frei in der Luft. Nur bei Wänden gemessen.
    pub over: u8,
}

impl Bead {
    /// Ein Punkt einer ganz normalen Bahn.
    pub(crate) fn plain(at: Spot, width: f64) -> Self {
        Self {
            at,
            width,
            rise: 1.0,
            flow: 1.0,
            over: 0,
        }
    }
}

pub(crate) fn mix(a: &Bead, b: &Bead, t: f64) -> Bead {
    let m = |a: f64, b: f64| a + (b - a) * t;
    Bead {
        at: [m(a.at[0], b.at[0]), m(a.at[1], b.at[1])],
        width: m(a.width, b.width),
        rise: m(a.rise, b.rise),
        flow: m(a.flow, b.flow),
        over: a.over,
    }
}

/// Das Stück einer Bahn zwischen zwei Längen.
pub(crate) fn part(beads: &[Bead], from: f64, to: f64) -> Vec<Bead> {
    let mut out = Vec::new();
    let mut upto = 0.0;
    for w in beads.windows(2) {
        let d = far(w[0].at, w[1].at);
        let next = upto + d;
        if next > from && upto < to && d > 0.0 {
            if out.is_empty() {
                out.push(mix(&w[0], &w[1], ((from - upto) / d).max(0.0)));
            }
            out.push(mix(&w[0], &w[1], ((to - upto) / d).min(1.0)));
        }
        upto = next;
    }
    out
}

/// Anfang steigt an, das Ende läuft darüber aus. Zusammen ergibt das überall genau
/// eine volle Bahn.
pub(crate) fn scarf(beads: &[Bead], s: &Scarf) -> Vec<Bead> {
    let length: f64 = beads.windows(2).map(|w| far(w[0].at, w[1].at)).sum();
    let ramp = s.length.min(0.45 * length);
    let mut upto = 0.0;
    let mut last = beads[0].at;
    let up: Vec<Bead> = part(beads, 0.0, ramp)
        .into_iter()
        .map(|b| {
            upto += far(last, b.at);
            last = b.at;
            let high = s.from + (1.0 - s.from) * (upto / ramp).min(1.0);
            Bead {
                rise: high,
                flow: high,
                ..b
            }
        })
        .collect();
    let down = up.iter().map(|b| Bead {
        rise: 1.0,
        flow: 1.0 - b.flow,
        ..*b
    });
    let flat = part(beads, ramp, length);
    up.iter().copied().chain(flat).chain(down).collect()
}
