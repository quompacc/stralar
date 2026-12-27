//! Parallele Linien quer durch eine Fläche und ihre Verbindungen am Rand.

use crate::infill::{Line, turned};
use crate::region::{Region, Spot};
use crate::thin::far;

/// Ein Ende einer Linie. Es liegt immer auf einem Rand.
#[derive(Debug, Clone, Copy)]
struct End {
    at: Spot,
    ring: usize,
    /// Weg entlang des Randes bis hierher.
    along: f64,
}

struct Span {
    row: i64,
    /// Lage in Richtung der Linie, zum Vergleich mit den Nachbarn.
    reach: [f64; 2],
    ends: [End; 2],
}

/// Ein Rand mit dem Weg bis zu jeder Ecke.
struct Ring {
    points: Vec<Spot>,
    upto: Vec<f64>,
    length: f64,
}

impl Ring {
    fn new(points: Vec<Spot>) -> Self {
        let mut length = 0.0;
        let upto = (0..points.len())
            .map(|i| {
                let here = length;
                length += far(points[i], points[(i + 1) % points.len()]);
                here
            })
            .collect();
        Self {
            points,
            upto,
            length,
        }
    }

    /// Die Ecken zwischen zwei Stellen, auf dem kürzeren Weg.
    fn between(&self, a: f64, b: f64) -> Vec<Spot> {
        let ahead = (b - a).rem_euclid(self.length);
        if ahead > self.length / 2.0 {
            let mut back = self.between(b, a);
            back.reverse();
            return back;
        }
        let n = self.points.len();
        let first = self.upto.partition_point(|u| *u <= a);
        (0..n)
            .map(|k| (first + k) % n)
            .take_while(|k| (self.upto[*k] - a).rem_euclid(self.length) < ahead)
            .map(|k| self.points[k])
            .collect()
    }

    fn apart(&self, a: f64, b: f64) -> f64 {
        let ahead = (b - a).rem_euclid(self.length);
        ahead.min(self.length - ahead)
    }
}

/// Alle Linien einer Fläche.
pub struct Rows {
    rings: Vec<Ring>,
    spans: Vec<Span>,
}

impl Rows {
    /// Die Linien liegen auf einem festen Raster über der ganzen Platte, damit sie in
    /// jeder Schicht an derselben Stelle liegen.
    pub fn new(
        region: &Region,
        gap: f64,
        angles: impl IntoIterator<Item = f64>,
        shift: f64,
    ) -> Self {
        let mut rows = Self {
            rings: region.loops().map(Ring::new).collect(),
            spans: Vec::new(),
        };
        for angle in angles {
            rows.sweep(gap, angle, shift.rem_euclid(gap));
        }
        rows
    }

    fn sweep(&mut self, gap: f64, angle: f64, shift: f64) {
        let row = |y: f64| ((y - shift) / gap).ceil() as i64;
        let mut hits: Vec<(i64, f64, End)> = Vec::new();
        for (ring, r) in self.rings.iter().enumerate() {
            let points: Vec<Spot> = r.points.iter().map(|p| turned(*p, -angle)).collect();
            for (i, a) in points.iter().enumerate() {
                let b = points[(i + 1) % points.len()];
                for row in row(a[1].min(b[1]))..row(a[1].max(b[1])) {
                    let y = row as f64 * gap + shift;
                    let share = (y - a[1]) / (b[1] - a[1]);
                    let x = a[0] + (b[0] - a[0]) * share;
                    let end = End {
                        at: turned([x, y], angle),
                        ring,
                        along: r.upto[i] + far(*a, b) * share,
                    };
                    hits.push((row, x, end));
                }
            }
        }
        hits.sort_by(|a, b| a.0.cmp(&b.0).then(a.1.total_cmp(&b.1)));
        for [a, b] in hits.as_chunks::<2>().0 {
            if b.1 - a.1 > 1e-6 {
                self.spans.push(Span {
                    row: a.0,
                    reach: [a.1, b.1],
                    ends: [a.2, b.2],
                });
            }
        }
    }

    /// Der Weg am Rand, falls er höchstens `longest` lang ist.
    fn link(&self, a: End, b: End, longest: f64) -> Option<Vec<Spot>> {
        let ring = &self.rings[a.ring];
        (a.ring == b.ring && ring.apart(a.along, b.along) <= longest)
            .then(|| ring.between(a.along, b.along))
    }

    /// Verbindet Enden, die am Rand nebeneinanderliegen, zu möglichst langen Zügen.
    /// Jedes Stück Rand wird höchstens einmal benutzt.
    pub fn joined(&self, longest: f64) -> Vec<Line> {
        let end = |e: usize| self.spans[e / 2].ends[e % 2];
        let mut order: Vec<usize> = (0..self.spans.len() * 2).collect();
        order.sort_by(|a, b| {
            let (a, b) = (end(*a), end(*b));
            a.ring.cmp(&b.ring).then(a.along.total_cmp(&b.along))
        });
        // Die beiden Nachbarn jedes Endes auf seinem Rand
        let mut beside = vec![[0; 2]; order.len()];
        for on_ring in order.chunk_by(|a, b| end(*a).ring == end(*b).ring) {
            for (i, a) in on_ring.iter().enumerate() {
                let b = on_ring[(i + 1) % on_ring.len()];
                beside[*a][1] = b;
                beside[b][0] = *a;
            }
        }
        let mut used = vec![false; self.spans.len()];
        let mut out = Vec::new();
        for first in 0..self.spans.len() {
            if std::mem::replace(&mut used[first], true) {
                continue;
            }
            let mut line = vec![end(2 * first).at, end(2 * first + 1).at];
            // Erst am Ende weiter, dann umgedreht am Anfang
            for mut at in [2 * first + 1, 2 * first] {
                while let Some((next, way)) = beside[at]
                    .into_iter()
                    .filter(|e| !used[e / 2])
                    .filter_map(|e| Some((e, self.link(end(at), end(e), longest)?)))
                    .min_by(|a, b| {
                        let far =
                            |e: usize| self.rings[end(at).ring].apart(end(at).along, end(e).along);
                        far(a.0).total_cmp(&far(b.0))
                    })
                {
                    used[next / 2] = true;
                    line.extend(way);
                    at = next ^ 1;
                    line.extend([end(next).at, end(at).at]);
                }
                line.reverse();
            }
            out.push(line);
        }
        out
    }

    /// Nur für eine Richtung: Jede Linie kommt erst dran, wenn alle vor ihr liegen, die
    /// sie berührt. So sieht eine Fläche überall gleich aus.
    pub fn in_order(&self, longest: f64) -> Vec<Line> {
        let n = self.spans.len();
        let (mut above, mut below) = (vec![Vec::new(); n], vec![0usize; n]);
        let rows: Vec<&[Span]> = self.spans.chunk_by(|a, b| a.row == b.row).collect();
        let mut start = 0;
        for pair in rows.windows(2) {
            let next = start + pair[0].len();
            let (mut i, mut j) = (0, 0);
            while pair[1][0].row == pair[0][0].row + 1 && i < pair[0].len() && j < pair[1].len() {
                let (a, b) = (pair[0][i].reach, pair[1][j].reach);
                if a[0] < b[1] && b[0] < a[1] {
                    above[start + i].push(next + j);
                    below[next + j] += 1;
                }
                if a[1] < b[1] { i += 1 } else { j += 1 }
            }
            start = next;
        }
        // Züge aus Linien mit genau einem Nachbarn
        let single = |i: usize| match above[i][..] {
            [up] if below[up] == 1 => Some(up),
            _ => None,
        };
        let mut waits = below.clone();
        let mut ready: Vec<usize> = (0..n).filter(|i| waits[*i] == 0).collect();
        let mut out: Vec<Line> = Vec::new();
        let mut at: Option<End> = None;
        while !ready.is_empty() {
            let reach = |i: usize| {
                let away = |e: End| at.map_or(0.0, |a| far(a.at, e.at));
                away(self.spans[i].ends[0]).min(away(self.spans[i].ends[1]))
            };
            let best = (0..ready.len())
                .min_by(|a, b| reach(ready[*a]).total_cmp(&reach(ready[*b])))
                .unwrap_or(0);
            let mut now = Some(ready.swap_remove(best));
            let mut fresh = true;
            while let Some(i) = now {
                let [mut a, mut b] = self.spans[i].ends;
                if at.is_some_and(|p| far(p.at, b.at) < far(p.at, a.at)) {
                    (a, b) = (b, a);
                }
                let way = at.filter(|_| !fresh).and_then(|p| self.link(p, a, longest));
                match (way, out.last_mut()) {
                    (Some(way), Some(line)) => line.extend(way.into_iter().chain([a.at, b.at])),
                    _ => out.push(vec![a.at, b.at]),
                }
                (at, fresh, now) = (Some(b), false, single(i));
                if now.is_none() {
                    for up in &above[i] {
                        waits[*up] -= 1;
                        if waits[*up] == 0 {
                            ready.push(*up);
                        }
                    }
                }
            }
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::region::square;

    fn length(l: &[Line]) -> f64 {
        l.iter()
            .flat_map(|l| l.windows(2))
            .map(|w| far(w[0], w[1]))
            .sum()
    }

    fn holed() -> Region {
        square(0.0, 0.0, 30.0).minus(&square(10.0, 10.0, 10.0))
    }

    #[test]
    fn a_plain_square_is_one_line() {
        let r = square(0.0, 0.0, 20.0);
        for angle in [0.0, 30.0, 45.0] {
            let rows = Rows::new(&r, 0.4, [angle], 0.0);
            assert_eq!(rows.in_order(1.5).len(), 1, "{angle}");
            assert_eq!(rows.in_order(0.0).len(), rows.spans.len());
            let joined = rows.joined(1.5);
            assert!(joined.len() < 4, "{angle}: {}", joined.len());
        }
    }

    #[test]
    fn links_stay_at_the_edge_and_are_used_once() {
        let r = holed();
        let edge: f64 = r.loops().map(|l| Ring::new(l).length).sum();
        for angles in [vec![40.0], vec![40.0, 130.0], vec![5.0, 65.0, 125.0]] {
            let rows = Rows::new(&r, 4.0, angles, 0.3);
            let (loose, tied) = (rows.joined(0.0), rows.joined(10.0));
            assert_eq!(loose.len(), rows.spans.len());
            assert!(tied.len() * 3 < loose.len(), "{}", tied.len());
            let more = length(&tied) - length(&loose);
            assert!(more > 0.0 && more < edge, "{more} of {edge}");
            let kept = length(&r.grown(0.01).clip_lines(&tied));
            assert!((kept - length(&tied)).abs() < 0.01);
        }
    }

    #[test]
    fn neighbours_are_always_laid_from_the_same_side() {
        let rows = Rows::new(&holed(), 0.5, [0.0], 0.0);
        let lines = rows.in_order(0.0);
        assert_eq!(lines.len(), rows.spans.len());
        let place = |y: f64, x: f64| {
            lines
                .iter()
                .position(|l| {
                    let (a, b) = (l[0][0].min(l[1][0]), l[0][0].max(l[1][0]));
                    (l[0][1] - y).abs() < 1e-6 && a <= x && x <= b
                })
                .unwrap()
        };
        for x in [5.0, 15.0, 25.0] {
            let mut last = None;
            for k in 1..59 {
                let y = f64::from(k) * 0.5;
                if (10.0..20.0).contains(&x) && (9.9..20.1).contains(&y) {
                    last = None;
                    continue;
                }
                let now = place(y, x);
                assert!(last.is_none_or(|l| l < now), "x {x} y {y}");
                last = Some(now);
            }
        }
    }
}
