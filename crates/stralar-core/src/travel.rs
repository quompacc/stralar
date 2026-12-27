//! Leerfahrten: ob sie eine Wand kreuzen, und wie sie drumherum kommen.

use crate::plan::LayerPlan;
use crate::region::{Region, Spot};
use crate::thin::{far, minus};
use std::collections::BTreeMap;

/// Kantenlänge der Felder, in denen Ränder abgelegt sind.
const FIELD: f64 = 4.0;

/// Ränder einer Fläche, schnell nach Kreuzungen zu durchsuchen.
struct Edges {
    rings: Vec<Vec<Spot>>,
    fields: BTreeMap<[i64; 2], Vec<(u32, u32)>>,
}

/// Wo eine Strecke einen Rand kreuzt.
struct Hit {
    /// Anteil der Strecke bis dahin.
    share: f64,
    ring: u32,
    edge: u32,
}

fn field(p: Spot) -> [i64; 2] {
    p.map(|v| (v / FIELD).floor() as i64)
}

/// Alle Felder, durch die eine Strecke läuft.
fn fields(a: Spot, b: Spot) -> impl Iterator<Item = [i64; 2]> {
    let (a, b) = if a[0] <= b[0] { (a, b) } else { (b, a) };
    let (from, to) = (field(a)[0], field(b)[0]);
    (from..=to).flat_map(move |x| {
        let y = |x: i64| {
            let t = (x as f64 * FIELD - a[0]) / (b[0] - a[0]);
            a[1] + (b[1] - a[1]) * t.clamp(0.0, 1.0)
        };
        let (y0, y1) = if from == to {
            (a[1], b[1])
        } else {
            (y(x), y(x + 1))
        };
        let row = |y: f64| (y / FIELD).floor() as i64;
        (row(y0.min(y1) - 1e-6)..=row(y0.max(y1) + 1e-6)).map(move |y| [x, y])
    })
}

impl Edges {
    fn new(region: &Region) -> Self {
        let rings: Vec<Vec<Spot>> = region.loops().collect();
        let mut into: BTreeMap<_, Vec<_>> = BTreeMap::new();
        for (r, l) in rings.iter().enumerate() {
            for (i, a) in l.iter().enumerate() {
                for f in fields(*a, l[(i + 1) % l.len()]) {
                    into.entry(f).or_default().push((r as u32, i as u32));
                }
            }
        }
        Self {
            rings,
            fields: into,
        }
    }

    /// Alle Kreuzungen der Strecke, nach Weg sortiert.
    fn hits(&self, a: Spot, b: Spot) -> Vec<Hit> {
        let mut out: Vec<Hit> = Vec::new();
        for f in fields(a, b) {
            for (ring, edge) in self.fields.get(&f).into_iter().flatten() {
                let l = &self.rings[*ring as usize];
                let c = l[*edge as usize];
                let d = l[(*edge as usize + 1) % l.len()];
                let (r, s, q) = (minus(b, a), minus(d, c), minus(c, a));
                let across = r[0] * s[1] - r[1] * s[0];
                if across.abs() < 1e-12 {
                    continue;
                }
                let share = (q[0] * s[1] - q[1] * s[0]) / across;
                let on_edge = (q[0] * r[1] - q[1] * r[0]) / across;
                // Eine Kante liegt in mehreren Feldern, zählt aber nur einmal
                if (0.0..=1.0).contains(&share)
                    && (0.0..1.0).contains(&on_edge)
                    && !out.iter().any(|h| (h.ring, h.edge) == (*ring, *edge))
                {
                    out.push(Hit {
                        share,
                        ring: *ring,
                        edge: *edge,
                    });
                }
            }
        }
        out.sort_by(|a, b| a.share.total_cmp(&b.share));
        out
    }

    fn free(&self, a: Spot, b: Spot) -> bool {
        self.hits(a, b).is_empty()
    }
}

/// Eine Fläche mit ihren Rändern.
pub struct Zone {
    region: Region,
    edges: Edges,
}

impl Zone {
    pub fn new(region: &Region) -> Self {
        Self {
            region: region.clone(),
            edges: Edges::new(region),
        }
    }

    pub fn contains(&self, p: Spot) -> bool {
        self.region.contains(p)
    }

    /// Wo eine Strecke den Rand kreuzt, als Anteil ihrer Länge, der Reihe nach.
    pub fn crossings(&self, a: Spot, b: Spot) -> impl Iterator<Item = f64> {
        self.edges.hits(a, b).into_iter().map(|h| h.share)
    }

    /// Ob die ganze Strecke darin liegt.
    fn holds(&self, a: Spot, b: Spot) -> bool {
        self.edges.free(a, b) && self.region.contains(a)
    }

    fn touches(&self, a: Spot, b: Spot) -> bool {
        !self.edges.free(a, b) || self.region.contains(a)
    }
}

/// Fahrwege in einer Schicht.
pub struct Ways {
    part: Zone,
    support: Zone,
    visible: Zone,
    /// Ein Stück innerhalb der Wand, für Umwege. Nur wenn gewünscht.
    inner: Option<Edges>,
    longest_detour: f64,
}

impl Ways {
    /// `detour` ist der längste Umweg um Wände herum, 0 ohne Grenze.
    pub fn new(l: &LayerPlan, width: f64, detour: Option<f64>) -> Self {
        Self {
            part: Zone::new(&l.outline),
            support: Zone::new(&l.support.area),
            visible: Zone::new(&l.visible),
            inner: detour.map(|_| Edges::new(&l.outline.grown(-width))),
            longest_detour: detour.filter(|d| *d > 0.0).unwrap_or(f64::MAX),
        }
    }

    /// Der Weg nach `b`, ohne `a`, und ob er durch Luft oder über Sichtbares führt.
    pub fn go(&self, a: Spot, b: Spot) -> (Vec<Spot>, bool) {
        if self.support.holds(a, b) {
            return (vec![b], false);
        }
        let way = if self.part.edges.free(a, b) {
            self.part.region.contains(a).then(|| vec![b])
        } else {
            self.inner
                .as_ref()
                .and_then(|inner| self.around(inner, a, b))
        };
        let Some(way) = way else {
            return (vec![b], true);
        };
        let mut here = a;
        let seen = way
            .iter()
            .any(|p| self.visible.touches(std::mem::replace(&mut here, *p), *p));
        (way, seen)
    }

    /// Am Rand entlang statt quer hinüber, danach so gerade wie möglich.
    fn around(&self, inner: &Edges, a: Spot, b: Spot) -> Option<Vec<Spot>> {
        let hits = inner.hits(a, b);
        let spot = |h: &Hit| [0, 1].map(|k| a[k] + (b[k] - a[k]) * h.share);
        let mut way = vec![a];
        let mut i = 0;
        while i < hits.len() {
            let from = &hits[i];
            let last = hits.iter().rposition(|h| h.ring == from.ring)?;
            if last > i {
                let to = &hits[last];
                way.push(spot(from));
                way.extend(shorter(&inner.rings[from.ring as usize], from, to, spot));
                way.push(spot(to));
            }
            i = last + 1;
        }
        way.push(b);
        // Von jedem Punkt gleich zum fernsten, den man ohne Kreuzung erreicht
        let mut out = Vec::new();
        let mut at = 0;
        while at + 1 < way.len() {
            let next = (at + 1..way.len())
                .rev()
                .find(|n| self.part.edges.free(way[at], way[*n]))?;
            out.push(way[next]);
            at = next;
        }
        let mut length = 0.0;
        let mut here = a;
        for p in &out {
            length += far(here, *p);
            here = *p;
        }
        (length - far(a, b) <= self.longest_detour).then_some(out)
    }
}

/// Die Ecken eines Randes zwischen zwei Kreuzungen, auf dem kürzeren Weg.
fn shorter(ring: &[Spot], from: &Hit, to: &Hit, spot: impl Fn(&Hit) -> Spot) -> Vec<Spot> {
    let n = ring.len();
    let ahead = |from: &Hit, to: &Hit| -> Vec<Spot> {
        let mut out = Vec::new();
        let mut i = from.edge as usize;
        while i != to.edge as usize {
            i = (i + 1) % n;
            out.push(ring[i]);
        }
        out
    };
    let length = |way: &[Spot]| {
        let mut here = spot(from);
        let mut sum = 0.0;
        for p in way.iter().copied().chain([spot(to)]) {
            sum += far(here, p);
            here = p;
        }
        sum
    };
    let forth = ahead(from, to);
    let mut back = ahead(to, from);
    back.reverse();
    if length(&forth) <= length(&back) {
        forth
    } else {
        back
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::region::square;

    /// Ein U, oben offen.
    fn cup() -> Region {
        square(0.0, 0.0, 30.0).minus(&Region::new([vec![
            [10.0, 10.0],
            [20.0, 10.0],
            [20.0, 40.0],
            [10.0, 40.0],
        ]]))
    }

    fn ways(outline: &Region, detour: Option<f64>) -> Ways {
        let l = LayerPlan {
            outline: outline.clone(),
            ..LayerPlan::default()
        };
        Ways::new(&l, 0.4, detour)
    }

    #[test]
    fn only_visible_faces_make_a_straight_way_open() {
        let mut l = LayerPlan {
            outline: square(0.0, 0.0, 30.0),
            visible: square(10.0, 10.0, 10.0),
            ..LayerPlan::default()
        };
        l.support.area = square(40.0, 0.0, 10.0);
        let w = Ways::new(&l, 0.4, None);
        assert_eq!(w.go([2.0, 2.0], [28.0, 3.0]), (vec![[28.0, 3.0]], false));
        assert!(w.go([5.0, 15.0], [28.0, 15.0]).1);
        assert!(!w.go([42.0, 5.0], [48.0, 5.0]).1, "inside the support");
        assert!(w.go([28.0, 5.0], [42.0, 5.0]).1);
    }

    #[test]
    fn it_goes_around_the_gap() {
        let r = cup();
        let (a, b) = ([5.0, 25.0], [25.0, 25.0]);
        assert!(ways(&r, None).go(a, b).1);
        assert!(ways(&r, Some(5.0)).go(a, b).1, "too far around");
        let (way, air) = ways(&r, Some(0.0)).go(a, b);
        assert!(!air && way.len() == 3, "{way:?}");
        let mut here = a;
        for p in way {
            let inside = r.clip_lines(&[vec![here, p]]);
            assert!((far(here, p) - far(inside[0][0], inside[0][1])).abs() < 1e-3);
            here = p;
        }
    }

    #[test]
    fn a_hole_is_passed_on_the_shorter_side() {
        let r = square(0.0, 0.0, 30.0).minus(&square(10.0, 10.0, 10.0));
        let w = ways(&r, Some(0.0));
        let (way, air) = w.go([5.0, 18.0], [25.0, 18.0]);
        assert!(!air && way.iter().all(|p| p[1] >= 18.0), "{way:?}");
    }

    #[test]
    fn another_piece_is_only_reached_through_the_air() {
        let r = square(0.0, 0.0, 10.0).plus(&square(20.0, 0.0, 10.0));
        let w = ways(&r, Some(0.0));
        assert!(w.go([5.0, 5.0], [25.0, 5.0]).1);
        assert!(w.go([12.0, 5.0], [18.0, 5.0]).1);
    }
}
