//! Raue Oberfläche: Die Wand zittert zufällig hin und her.

use crate::bead::{Bead, mix};
use crate::order::Kind;
use crate::region::Spot;
use crate::thin::far;

/// Längen in Millimetern.
#[derive(Debug, Clone, PartialEq)]
pub struct Fuzzy {
    /// Auch die inneren Wände.
    pub all: bool,
    /// So weit weicht die Wand höchstens zu jeder Seite ab.
    pub depth: f64,
    /// Mittlerer Abstand der Zacken.
    pub spacing: f64,
}

impl Fuzzy {
    pub(crate) fn wants(&self, kind: Kind) -> bool {
        kind == Kind::OuterWall || self.all && kind == Kind::InnerWall
    }
}

/// Zufall, der bei gleicher Eingabe immer gleich ausfällt.
struct Dice(u64);

impl Dice {
    /// 0 bis 1.
    fn roll(&mut self) -> f64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut v = self.0;
        v = (v ^ (v >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        v = (v ^ (v >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        (v >> 11) as f64 / (1u64 << 53) as f64
    }
}

/// Ersetzt die Punkte durch zufällig versetzte. Anfang und Ende bleiben, damit die Wege
/// dorthin stimmen. `seed` sind Schicht und Nummer der Bahn.
pub fn roughen(beads: &mut Vec<Bead>, f: &Fuzzy, seed: [usize; 2]) {
    let mut dice = Dice((seed[0] as u64) << 32 ^ seed[1] as u64);
    let spacing = f.spacing.max(0.05);
    // Abstände zwischen drei und fünf Vierteln der Vorgabe
    let step = |d: &mut Dice| spacing * (0.75 + 0.5 * d.roll());
    let mut next = step(&mut dice);
    let mut out = vec![beads[0]];
    for w in beads.windows(2) {
        let length = far(w[0].at, w[1].at);
        while next < length {
            let mut b = mix(&w[0], &w[1], next / length);
            let across: Spot = [
                (w[0].at[1] - w[1].at[1]) / length,
                (w[1].at[0] - w[0].at[0]) / length,
            ];
            let by = f.depth * (2.0 * dice.roll() - 1.0);
            b.at = [0, 1].map(|k| b.at[k] + across[k] * by);
            out.push(b);
            next += step(&mut dice);
        }
        next -= length;
    }
    out.extend(beads.last());
    *beads = out;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_wall_shakes_within_its_depth_and_always_the_same_way() {
        let ring = [
            [0.0, 0.0],
            [30.0, 0.0],
            [30.0, 30.0],
            [0.0, 30.0],
            [0.0, 0.0],
        ];
        let f = Fuzzy {
            all: false,
            depth: 0.3,
            spacing: 0.8,
        };
        let make = |seed| {
            let mut b: Vec<Bead> = ring.iter().map(|p| Bead::plain(*p, 0.4)).collect();
            roughen(&mut b, &f, seed);
            b
        };
        let b = make([3, 1]);
        assert_eq!(b, make([3, 1]));
        assert_ne!(b, make([4, 1]));
        assert!((130..170).contains(&b.len()), "{}", b.len());
        assert!(b[0].at == ring[0] && b[b.len() - 1].at == ring[4]);
        let away = |[x, y]: Spot| {
            x.abs()
                .min(y.abs())
                .min((x - 30.0).abs())
                .min((y - 30.0).abs())
        };
        let most = b.iter().map(|b| away(b.at)).fold(0.0, f64::max);
        assert!(most > 0.25 && most <= 0.3 + 1e-9, "{most}");
    }
}
