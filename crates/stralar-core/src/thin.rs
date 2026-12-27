//! Findet die Mitte und die Dicke schmaler Stellen.
//!
//! Von einem Randpunkt aus wird der Kreis gesucht, der den Rand dort und auf der
//! gegenüberliegenden Seite berührt. Sein Mittelpunkt liegt auf der Mittellinie,
//! sein Durchmesser ist die Dicke. Ein vollständiges Voronoi-Diagramm braucht es
//! dafür nicht, weil nur Stellen bis zu einer bekannten Dicke zählen.

use crate::region::{Region, Spot};
use std::collections::HashMap;

pub fn minus(a: Spot, b: Spot) -> Spot {
    [a[0] - b[0], a[1] - b[1]]
}

pub fn dot(a: Spot, b: Spot) -> f64 {
    a[0] * b[0] + a[1] * b[1]
}

pub fn far(a: Spot, b: Spot) -> f64 {
    (a[0] - b[0]).hypot(a[1] - b[1])
}

/// Von `p` um `by` in Richtung `n`.
pub fn along(p: Spot, n: Spot, by: f64) -> Spot {
    [p[0] + n[0] * by, p[1] + n[1] * by]
}

/// Ein Randpunkt an einer schmalen Stelle.
#[derive(Debug, Clone, Copy)]
pub struct Probe {
    pub at: Spot,
    /// Richtung nach innen, Länge 1, an Ecken etwas mehr.
    pub inward: Spot,
    pub thickness: f64,
}

impl Probe {
    pub fn middle(&self) -> Spot {
        along(self.at, self.inward, self.thickness / 2.0)
    }
}

/// Ein Stück Rand. Das Material liegt links davon.
#[derive(Clone, Copy)]
struct Edge {
    a: Spot,
    b: Spot,
    inward: Spot,
}

/// Berühren sich die beiden Seiten in einem flacheren Winkel, ist es eine Ecke
/// und keine schmale Stelle. 0,5 entspricht einer Spitze von 60°.
const OPPOSITE: f64 = 0.5;
/// So weit darf ein anderer Rand in den Kreis ragen, als Anteil des Radius.
/// Etwas Spielraum braucht es, weil Rundungen aus geraden Stücken bestehen.
const INTRUSION: f64 = 0.08;
/// Flacher als etwa 25° ist ein Knick Teil einer Rundung.
const BEND: f64 = 0.9;
/// So lang darf eine Lücke an einer Abzweigung sein, als Vielfaches der größten Dicke.
const CROSSING: f64 = 2.0;

/// Alle Ränder, nach Ort sortiert abgelegt.
struct Edges {
    all: Vec<Edge>,
    cells: HashMap<(i64, i64), Vec<u32>>,
    cell: f64,
}

impl Edges {
    fn new(region: &Region, cell: f64) -> (Self, Vec<Vec<usize>>) {
        let (mut all, mut loops) = (Vec::new(), Vec::new());
        for l in region.loops() {
            let mut mine = Vec::with_capacity(l.len());
            for (i, a) in l.iter().enumerate() {
                let b = l[(i + 1) % l.len()];
                let length = far(*a, b);
                if length > 1e-9 {
                    let d = minus(b, *a);
                    mine.push(all.len());
                    all.push(Edge {
                        a: *a,
                        b,
                        inward: [-d[1] / length, d[0] / length],
                    });
                }
            }
            loops.push(mine);
        }
        let mut cells: HashMap<(i64, i64), Vec<u32>> = HashMap::new();
        for (i, e) in all.iter().enumerate() {
            // Lange Ränder in kurzen Schritten eintragen statt über ihr ganzes Rechteck
            let steps = (far(e.a, e.b) / cell).ceil().max(1.0) as usize * 2;
            for k in 0..=steps {
                let p = along(e.a, minus(e.b, e.a), k as f64 / steps as f64);
                let list = cells.entry(Self::key(p, cell)).or_default();
                if list.last() != Some(&(i as u32)) {
                    list.push(i as u32);
                }
            }
        }
        (Self { all, cells, cell }, loops)
    }

    fn key(p: Spot, cell: f64) -> (i64, i64) {
        ((p[0] / cell).floor() as i64, (p[1] / cell).floor() as i64)
    }

    /// Ränder, die höchstens eine Zellenbreite entfernt sein können.
    fn near(&self, p: Spot, out: &mut Vec<u32>) {
        out.clear();
        let (x, y) = Self::key(p, self.cell);
        // Eine Zelle mehr, weil Ränder nur an Stützpunkten eingetragen sind
        for i in x - 2..=x + 2 {
            for j in y - 2..=y + 2 {
                out.extend(self.cells.get(&(i, j)).into_iter().flatten());
            }
        }
        out.sort_unstable();
        out.dedup();
    }

    /// Dicke an der Stelle `p`, wenn sie unter `most` liegt.
    fn thickness(&self, p: Spot, inward: Spot, most: f64, near: &[u32]) -> Option<f64> {
        let mut radius = f64::MAX;
        for e in near.iter().map(|i| &self.all[*i as usize]) {
            // Kreis, der auch die Gerade durch diesen Rand berührt
            let r = dot(e.inward, minus(p, e.a)) / (1.0 - dot(e.inward, inward)).max(1e-9);
            let touch = along(along(p, inward, r), e.inward, -r);
            let share = dot(minus(touch, e.a), minus(e.b, e.a)) / far(e.a, e.b).powi(2);
            if r > 1e-6 && (0.0..=1.0).contains(&share) {
                if -dot(e.inward, inward) > OPPOSITE {
                    radius = radius.min(r);
                }
                continue;
            }
            // Oder nur eine seiner Ecken
            for q in [e.a, e.b] {
                let d = minus(q, p);
                let ahead = dot(inward, d);
                if ahead > 1e-6 {
                    let r = dot(d, d) / (2.0 * ahead);
                    let towards = minus(q, along(p, inward, r));
                    if dot(towards, inward) / r > OPPOSITE {
                        radius = radius.min(r);
                    }
                }
            }
        }
        if 2.0 * radius >= most {
            return None;
        }
        // Am Ende einer Rippe ragt die Stirnseite in den Kreis: Dort ist Schluss
        let middle = along(p, inward, radius);
        let clear = near
            .iter()
            .all(|i| self.distance(*i, middle) >= radius * (1.0 - INTRUSION));
        clear.then_some(2.0 * radius)
    }

    fn distance(&self, i: u32, p: Spot) -> f64 {
        let e = &self.all[i as usize];
        let d = minus(e.b, e.a);
        let share = (dot(minus(p, e.a), d) / dot(d, d)).clamp(0.0, 1.0);
        far(p, along(e.a, d, share))
    }
}

/// Ein Messpunkt, mit Dicke nur an einer schmalen Stelle.
#[derive(Clone, Copy)]
struct Sample {
    at: Spot,
    inward: Spot,
    /// Nummer des Rands, auf dem er liegt.
    edge: usize,
    thickness: Option<f64>,
}

/// Zusammenhängende schmale Stellen entlang der Ränder, dünner als `most`.
/// `step` ist der Abstand der Messpunkte.
///
/// Jede Rippe kommt zweimal vor, einmal von jeder Seite. Läuft eine Stelle ganz
/// herum, ist `true` dabei.
pub fn probe(region: &Region, most: f64, step: f64) -> Vec<(Vec<Probe>, bool)> {
    let (edges, loops) = Edges::new(region, most);
    let mut near = Vec::new();
    let mut out: Vec<(Vec<Probe>, bool)> = Vec::new();
    for l in loops {
        let mut ring: Vec<Sample> = Vec::new();
        for i in l {
            let e = edges.all[i];
            let n = (far(e.a, e.b) / step).ceil().max(1.0) as usize;
            for k in 0..n {
                let share = (k as f64 + 0.5) / n as f64;
                let at = along(e.a, minus(e.b, e.a), share);
                edges.near(at, &mut near);
                ring.push(Sample {
                    at,
                    inward: e.inward,
                    edge: i,
                    thickness: edges.thickness(at, e.inward, most, &near),
                });
            }
        }
        after_a_break(&mut ring);
        let mut ring = cross(ring, &edges, most);
        after_a_break(&mut ring);
        let whole = ring.iter().all(|s| s.thickness.is_some());
        let mut run = Vec::new();
        for s in ring {
            match s.thickness {
                Some(thickness) => run.push(Probe {
                    at: s.at,
                    inward: s.inward,
                    thickness,
                }),
                None => out.push((std::mem::take(&mut run), false)),
            }
        }
        out.push((run, whole));
    }
    out.retain(|r| r.0.len() > 1);
    out
}

/// Dreht den Ring so, dass er gleich hinter einer dicken Stelle beginnt. Der Anfang des
/// Randes liegt beliebig und soll keine Strecke zerteilen.
fn after_a_break(ring: &mut [Sample]) {
    let n = ring.len();
    let starts =
        |i: &usize| ring[*i].thickness.is_some() && ring[(i + n - 1) % n].thickness.is_none();
    if let Some(k) = (0..n).find(starts) {
        ring.rotate_left(k);
    }
}

/// Wo eine Rippe abzweigt oder abknickt, liegt dem Rand nichts gegenüber. Solche kurzen
/// Lücken bekommen die Dicke von davor und danach, damit die Bahn durchläuft.
fn cross(ring: Vec<Sample>, edges: &Edges, most: f64) -> Vec<Sample> {
    let n = ring.len();
    let mut out = Vec::with_capacity(n);
    let mut near = Vec::new();
    let mut i = 0;
    while i < n {
        let from = i;
        while i < n && ring[i].thickness.is_none() {
            i += 1;
        }
        if i == from {
            let (a, b) = (&ring[(i + n - 1) % n], &ring[i]);
            // Ohne die Ecke selbst schnitte die Bahn sie ab
            if a.edge != b.edge && dot(a.inward, b.inward) < BEND && a.thickness.is_some() {
                out.extend(corner(edges, a, b).map(|c| Sample {
                    thickness: b.thickness,
                    ..c
                }));
            }
            out.push(ring[i]);
            i += 1;
            continue;
        }
        let (a, b) = (&ring[(from + n - 1) % n], &ring[i % n]);
        let way: f64 = (from..=i)
            .map(|k| far(ring[(k + n - 1) % n].at, ring[k % n].at))
            .sum();
        let ends = a.thickness.zip(b.thickness);
        // Zeigen beide Seiten gegeneinander, ist es das Ende einer Rippe
        let end = way > CROSSING * most || dot(a.inward, b.inward) < -OPPOSITE;
        let Some((first, last)) = ends.filter(|_| !end) else {
            out.extend_from_slice(&ring[from..i]);
            continue;
        };
        let mut upto = 0.0;
        let mut before = *a;
        for k in from..=i {
            let s = ring[k % n];
            let corner = (s.edge != before.edge)
                .then(|| corner(edges, &before, &s))
                .flatten();
            for s in corner.into_iter().chain((k < i).then_some(s)) {
                upto += far(before.at, s.at);
                before = s;
                let thickness = first + (last - first) * (upto / way).min(1.0);
                let quarter = along(s.at, s.inward, thickness / 4.0);
                edges.near(s.at, &mut near);
                // An einer Ecke liefen die Punkte sonst übereinander
                let free = |e: &u32| edges.distance(*e, quarter) >= 0.23 * thickness;
                if near.iter().all(free) {
                    out.push(Sample {
                        thickness: Some(thickness),
                        ..s
                    });
                }
            }
        }
    }
    out
}

/// Die Ecke zwischen zwei Rändern. `inward` zeigt auf der Winkelhalbierenden so weit nach
/// innen, dass jeder Abstand davon zu beiden Rändern passt.
fn corner(edges: &Edges, a: &Sample, b: &Sample) -> Option<Sample> {
    let share = 1.0 + dot(a.inward, b.inward);
    (share > OPPOSITE).then(|| Sample {
        at: edges.all[b.edge].a,
        inward: [
            (a.inward[0] + b.inward[0]) / share,
            (a.inward[1] + b.inward[1]) / share,
        ],
        edge: b.edge,
        thickness: None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::region::square;

    fn bar(length: f64, height: f64) -> Region {
        Region::new([vec![
            [0.0, 0.0],
            [length, 0.0],
            [length, height],
            [0.0, height],
        ]])
    }

    #[test]
    fn a_bar_is_measured_from_both_sides_and_ends_before_its_face() {
        let runs = probe(&bar(20.0, 0.8), 1.0, 0.2);
        assert_eq!(runs.len(), 2);
        for (run, closed) in &runs {
            assert!(!closed);
            for p in run {
                assert!((p.thickness - 0.8).abs() < 1e-3);
                assert!((p.middle()[1] - 0.4).abs() < 1e-3);
                assert!((0.3..19.7).contains(&p.middle()[0]), "{:?}", p.middle());
            }
        }
    }

    #[test]
    fn corners_of_thick_parts_are_not_thin() {
        assert!(probe(&square(0.0, 0.0, 10.0), 1.0, 0.2).is_empty());
        let spike = Region::new([vec![[0.0, 0.0], [20.0, 0.0], [0.0, 3.0]]]);
        assert!(!probe(&spike, 1.0, 0.2).is_empty(), "a long tip is thin");
    }

    #[test]
    fn a_ring_runs_all_the_way_round() {
        let circle = |r: f64| {
            (0..90)
                .map(|i| (f64::from(i) * 4.0).to_radians())
                .map(|a| [r * a.cos(), r * a.sin()])
                .collect::<Vec<_>>()
        };
        let mut hole = circle(5.0);
        hole.reverse();
        let runs = probe(&Region::new([circle(5.7), hole]), 1.0, 0.2);
        assert_eq!(runs.len(), 2);
        for (run, closed) in runs {
            assert!(closed);
            assert!(run.iter().all(|p| (p.thickness - 0.7).abs() < 0.02));
        }
    }
}
