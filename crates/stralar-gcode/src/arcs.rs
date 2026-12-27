//! Macht aus vielen kurzen Stücken auf einem Kreis einen Bogen. Die Datei wird kleiner, und
//! der Drucker fährt runder.

use crate::write::Act;

/// So viele Stücke braucht ein Bogen mindestens.
const LEAST: usize = 4;
/// Größere Kreise sind fast gerade und ungenau zu beschreiben, in Millimetern.
const LARGEST: f64 = 500.0;
/// So weit darf der Materialfluss innerhalb eines Bogens schwanken, als Anteil.
const EVEN: f64 = 0.03;

type Spot = [f64; 2];

#[derive(Debug, Clone, PartialEq)]
pub enum Piece {
    Line(Act),
    Arc {
        /// Ende und ganzes Material des Bogens.
        act: Act,
        /// Mitte, vom Anfang des Bogens aus.
        centre: Spot,
        clockwise: bool,
    },
}

fn far(a: Spot, b: Spot) -> f64 {
    (a[0] - b[0]).hypot(a[1] - b[1])
}

fn flat(p: [f64; 3]) -> Spot {
    [p[0], p[1]]
}

/// Kreis durch drei Punkte.
fn circle([a, b, c]: [Spot; 3]) -> Option<(Spot, f64)> {
    let (u, v) = ([b[0] - a[0], b[1] - a[1]], [c[0] - a[0], c[1] - a[1]]);
    let double = 2.0 * (u[0] * v[1] - u[1] * v[0]);
    if double.abs() < 1e-9 {
        return None;
    }
    let (uu, vv) = (u[0] * u[0] + u[1] * u[1], v[0] * v[0] + v[1] * v[1]);
    let d = [
        (v[1] * uu - u[1] * vv) / double,
        (u[0] * vv - v[0] * uu) / double,
    ];
    let radius = d[0].hypot(d[1]);
    (radius <= LARGEST).then_some(([a[0] + d[0], a[1] + d[1]], radius))
}

/// Mitte und Drehsinn, wenn der ganze Zug auf einem Kreis liegt und höchstens halb herum geht.
fn arc(points: &[Spot], tolerance: f64) -> Option<(Spot, bool)> {
    let last = points[points.len() - 1];
    let (c, radius) = circle([points[0], points[points.len() / 2], last])?;
    let mut sweep = 0.0;
    let mut sense = 0.0;
    for w in points.windows(2) {
        let (a, b) = (
            [w[0][0] - c[0], w[0][1] - c[1]],
            [w[1][0] - c[0], w[1][1] - c[1]],
        );
        let middle = [(w[0][0] + w[1][0]) / 2.0, (w[0][1] + w[1][1]) / 2.0];
        if (far(w[1], c) - radius).abs() > tolerance || radius - far(middle, c) > tolerance {
            return None;
        }
        let turn = (a[0] * b[1] - a[1] * b[0]).atan2(a[0] * b[0] + a[1] * b[1]);
        if turn * sense < 0.0 {
            return None;
        }
        sense = turn;
        sweep += turn.abs();
    }
    (sweep <= std::f64::consts::PI + 1e-6).then_some((c, sense < 0.0))
}

/// Ob `b` nach `a` im selben Bogen liegen kann.
fn alike(a: &Act, b: &Act, first: f64, flow: f64) -> bool {
    b.e > 0.0
        && a.kind == b.kind
        && (a.speed - b.speed).abs() < 1e-6
        && (a.accel - b.accel).abs() < 0.5
        && (a.fan - b.fan).abs() < 1e-6
        && (a.to[2] - b.to[2]).abs() < 1e-6
        && (flow - first).abs() <= EVEN * first
}

/// Fasst Bewegungen ab `from` zusammen. Der Weg weicht höchstens `tolerance` Millimeter ab.
pub fn arcs(from: [f64; 3], acts: &[Act], tolerance: f64) -> Vec<Piece> {
    let mut out = Vec::with_capacity(acts.len());
    let mut at = from;
    let mut i = 0;
    while i < acts.len() {
        let start = &acts[i];
        let mut points = vec![flat(at), flat(start.to)];
        let mut found = None;
        let level = (at[2] - start.to[2]).abs() < 1e-6;
        if start.e > 0.0 && level && far(points[0], points[1]) > 1e-6 {
            let first = start.e / far(points[0], points[1]);
            for (n, a) in acts[i + 1..].iter().enumerate() {
                let d = far(points[points.len() - 1], flat(a.to));
                if d < 1e-6 || !alike(start, a, first, a.e / d) {
                    break;
                }
                points.push(flat(a.to));
                if points.len() == 3 {
                    continue; // drei Punkte liegen immer auf einem Kreis
                }
                match arc(&points, tolerance) {
                    Some(hit) => found = Some((n + 2, hit)),
                    None => break,
                }
            }
        }
        let n = match found.filter(|(n, _)| *n >= LEAST) {
            Some((n, (centre, clockwise))) => {
                let centre = [centre[0] - at[0], centre[1] - at[1]];
                let part = &acts[i..i + n];
                let act = Act {
                    e: part.iter().map(|a| a.e).sum(),
                    ..part[n - 1]
                };
                out.push(Piece::Arc {
                    act,
                    centre,
                    clockwise,
                });
                n
            }
            None => {
                out.push(Piece::Line(*start));
                1
            }
        };
        i += n;
        at = acts[i - 1].to;
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Kind, Writer, read};

    fn act(to: [f64; 3], e: f64) -> Act {
        Act {
            to,
            e,
            speed: 50.0,
            accel: 5000.0,
            kind: Kind::OuterWall,
            fan: 0.5,
        }
    }

    #[test]
    fn a_ring_becomes_arcs_and_keeps_its_shape_and_material() {
        let at = |i: usize| {
            let a = i as f64 / 100.0 * std::f64::consts::TAU;
            [100.0 + 10.0 * a.cos(), 100.0 - 10.0 * a.sin(), 0.2]
        };
        let mut acts: Vec<Act> = (1..=100).map(|i| act(at(i), 0.02)).collect();
        // Danach eine Ecke mit geraden Stücken
        acts.push(act([115.0, 100.0, 0.2], 0.1));
        acts.push(act([115.0, 110.0, 0.2], 0.2));
        let made = arcs(at(0), &acts, 0.01);
        assert_eq!(made.len(), 4, "{made:?}");
        let mut w = Writer::default();
        w.raw(";LAYER:0\nM83\nG1 X110 Y100 Z0.2 F600");
        for p in &made {
            w.piece(p);
        }
        let text = w.finish();
        assert!(text.contains("G2 X90 Y100 Z0.2 I-10 J0 E1"), "{text}");
        let p = read(&text);
        let printed: Vec<_> = p.moves.iter().filter(|m| m.prints()).collect();
        let sum: f32 = printed.iter().map(|m| m.extruded).sum();
        assert!((sum - 2.3).abs() < 1e-3);
        for m in &printed[..printed.len() - 2] {
            let r = (m.to[0] - 100.0).hypot(m.to[1] - 100.0);
            assert!((r - 10.0).abs() < 0.011, "{r}");
        }
    }

    #[test]
    fn a_square_and_a_wild_line_stay_as_they_are() {
        let square = [[10.0, 0.0], [10.0, 10.0], [0.0, 10.0], [0.0, 0.0]];
        let acts: Vec<Act> = square.iter().map(|p| act([p[0], p[1], 0.2], 0.5)).collect();
        assert_eq!(arcs([0.0, 0.0, 0.2], &acts, 0.01).len(), 4);
        let wild: Vec<Act> = (1..40)
            .map(|i| act([f64::from(i), f64::from(i * i % 7) * 0.1, 0.2], 0.05))
            .collect();
        assert_eq!(arcs([0.0, 0.0, 0.2], &wild, 0.01).len(), 39);
    }
}
