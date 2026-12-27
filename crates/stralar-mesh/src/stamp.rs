//! Setzt Schrift und andere flache Formen auf die Oberfläche eines Teils.

use crate::paint::{Coat, Mark};
use crate::part::{cross3, dot};
use crate::patch::{Corner, patch};
use crate::wear::Coated;
use crate::{Join, JoinError, Part, Point, Triangle};

/// Wo etwas auf einem Teil sitzt, an seinem Platz auf der Druckplatte.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Spot {
    pub at: Point,
    /// Senkrecht aus der Fläche heraus, Länge 1.
    pub out: Point,
    /// Drehung in der Fläche in Grad, gegen den Uhrzeigersinn.
    pub angle: f32,
}

/// So tief steckt eine erhabene Form im Teil, damit beide sicher eins werden, in mm.
const ROOT: f32 = 0.2;
/// So weit ragt ein Abzug heraus, damit an der Oberfläche nichts stehen bleibt, in mm.
const OVER: f32 = 0.3;
/// Höchstens so viele Punkte tasten die Oberfläche ab.
const PROBES: usize = 64;

impl Spot {
    /// Rechts und oben in der Fläche. An Wänden ist oben oben, auf ebenen Flächen hinten.
    fn axes(&self) -> [Point; 2] {
        let n = self.out;
        let up = if n[2].abs() < 0.9 {
            [0.0, 0.0, 1.0]
        } else {
            [0.0, 1.0, 0.0]
        };
        let k = dot(up, n);
        let up: Point = std::array::from_fn(|i| up[i] - k * n[i]);
        let l = dot(up, up).sqrt();
        let up = up.map(|v| v / l);
        let right = cross3(up, n);
        let (s, c) = self.angle.to_radians().sin_cos();
        [
            std::array::from_fn(|i| right[i] * c + up[i] * s),
            std::array::from_fn(|i| up[i] * c - right[i] * s),
        ]
    }

    fn place(&self, [x, y]: [f64; 2], h: f32) -> Point {
        let [right, up] = self.axes();
        std::array::from_fn(|i| {
            self.at[i] + right[i] * x as f32 + up[i] * y as f32 + self.out[i] * h
        })
    }
}

impl Part {
    /// Der Körper, der an dieser Stelle dazukommt oder wegfällt. Auf gewölbten Flächen
    /// ist er überall mindestens `deep` hoch oder tief. Außenränder laufen gegen den
    /// Uhrzeigersinn, Löcher mit ihm, in mm um die Stelle herum.
    pub fn stamp(
        &self,
        rings: &[Vec<[f64; 2]>],
        spot: Spot,
        deep: f32,
        sunk: bool,
    ) -> Vec<Triangle> {
        let count: usize = rings.iter().map(Vec::len).sum();
        let wide = rings
            .iter()
            .flatten()
            .flatten()
            .fold(1.0, |a: f64, v| a.max(v.abs())) as f32;
        let probe = rings
            .iter()
            .flatten()
            .step_by(count.div_ceil(PROBES).max(1));
        // Neben dem Teil oder in einem Loch zählt nicht
        let ground = probe.filter_map(|p| {
            let h = wide - self.hit(spot.place(*p, wide), spot.out.map(|v| -v))?.far;
            (h.abs() < wide).then_some(h)
        });
        let (low, high) = ground.fold((0.0f32, 0.0f32), |(a, b), h| (a.min(h), b.max(h)));
        let (from, to) = if sunk {
            (low - deep, high + OVER)
        } else {
            (low - ROOT, high + deep)
        };
        solid(rings, |p, top| spot.place(p, if top { to } else { from }))
    }

    /// Schreibt die Form erhaben auf das Teil oder vertieft hinein, auf Wunsch aus einem
    /// eigenen Material.
    pub fn stamped(
        &self,
        rings: &[Vec<[f64; 2]>],
        spot: Spot,
        deep: f32,
        sunk: bool,
        color: Option<u8>,
    ) -> Result<Part, JoinError> {
        let how = if sunk { Join::Less } else { Join::Both };
        let body = self.stamp(rings, spot, deep, sunk);
        let mut old = self.coated(None);
        if let Some(c) = color {
            old.extend(body.iter().map(|[a, b, c2]| Coated {
                coat: Coat::Color,
                mark: Mark::Color(c),
                // Vertieft bleibt die Rückseite der Form stehen
                face: if sunk { [*a, *c2, *b] } else { [*a, *b, *c2] },
            }));
        }
        self.join_mesh(body, how, &old)
    }
}

/// Zieht die Fläche zu einem Körper hoch.
fn solid(rings: &[Vec<[f64; 2]>], place: impl Fn([f64; 2], bool) -> Point) -> Vec<Triangle> {
    let flat: Vec<[f64; 2]> = rings.iter().flatten().copied().collect();
    let low: Vec<Point> = flat.iter().map(|p| place(*p, false)).collect();
    let top: Vec<Point> = flat.iter().map(|p| place(*p, true)).collect();
    let mut out = Vec::new();
    let mut from = 0;
    let mut corners: Vec<Vec<Corner>> = Vec::new();
    for ring in rings {
        let n = ring.len();
        for i in 0..n {
            let (a, b) = (from + i, from + (i + 1) % n);
            out.push([low[a], low[b], top[b]]);
            out.push([low[a], top[b], top[a]]);
        }
        corners.push((from..from + n).map(|i| (i, flat[i])).collect());
        from += n;
    }
    for [a, b, c] in patch(corners) {
        out.push([top[a], top[b], top[c]]);
        out.push([low[c], low[b], low[a]]);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn volume(p: &Part) -> f32 {
        p.placed().map(|[a, b, c]| dot(a, cross3(b, c)) / 6.0).sum()
    }

    /// Ein Vieleck mit so vielen Ecken, zur Säule hochgezogen.
    fn pillar(n: usize, r: f64, h: f32) -> Part {
        let ring = (0..n)
            .map(|i| {
                let a = (i as f64 + 0.5) / n as f64 * std::f64::consts::TAU;
                [r * a.cos(), r * a.sin()]
            })
            .collect();
        let place = |p: [f64; 2], top| [p[0] as f32, p[1] as f32, if top { h } else { 0.0 }];
        Part::new("Säule".into(), solid(&[ring], place))
    }

    /// Ein „O“: 6 breit, 8 hoch, Strich 1.
    fn letter() -> Vec<Vec<[f64; 2]>> {
        vec![
            vec![[-3.0, -4.0], [3.0, -4.0], [3.0, 4.0], [-3.0, 4.0]],
            vec![[-2.0, -3.0], [-2.0, 3.0], [2.0, 3.0], [2.0, -3.0]],
        ]
    }

    #[test]
    fn a_letter_stands_out_or_sinks_in_on_every_side() {
        let p = pillar(4, 20.0, 30.0);
        let (own, b) = (volume(&p), p.bounds());
        let area = 48.0 - 24.0;
        for (at, out) in [
            ([0.0, 0.0, 30.0], [0.0, 0.0, 1.0]),
            ([0.0, b.min[1], 15.0], [0.0, -1.0, 0.0]),
            ([b.max[0], 0.0, 15.0], [1.0, 0.0, 0.0]),
            ([0.0, 0.0, 0.0], [0.0, 0.0, -1.0]),
        ] {
            for angle in [0.0, 30.0, 90.0] {
                let spot = Spot { at, out, angle };
                let up = p.stamped(&letter(), spot, 1.5, false, None).unwrap();
                assert!((volume(&up) - own - 1.5 * area).abs() < 0.5, "{spot:?}");
                let down = p.stamped(&letter(), spot, 1.5, true, None).unwrap();
                assert!((own - volume(&down) - 1.5 * area).abs() < 0.5, "{spot:?}");
            }
        }
    }

    #[test]
    fn text_reads_upright_on_walls_and_from_above() {
        let see = |out| {
            Spot {
                at: [0.0; 3],
                out,
                angle: 0.0,
            }
            .axes()
        };
        assert_eq!(see([0.0, 0.0, 1.0]), [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0]]);
        assert_eq!(see([0.0, -1.0, 0.0]), [[1.0, 0.0, 0.0], [0.0, 0.0, 1.0]]);
    }

    #[test]
    fn on_a_round_wall_the_whole_letter_shows() {
        let p = pillar(64, 8.0, 30.0);
        let edge = p.bounds().min[1];
        let spot = Spot {
            at: [0.0, edge, 15.0],
            out: [0.0, -1.0, 0.0],
            angle: 0.0,
        };
        // Am Rand des Buchstabens weicht die Wand 0,6 mm zurück
        let up = p.stamped(&letter(), spot, 1.0, false, None).unwrap();
        assert!((up.size()[1] - p.size()[1] - 1.0).abs() < 0.05);
        assert!(volume(&up) - volume(&p) > 24.0);
        let down = p.stamped(&letter(), spot, 0.5, true, None).unwrap();
        assert!(volume(&p) - volume(&down) > 0.5 * 24.0);
    }
}
