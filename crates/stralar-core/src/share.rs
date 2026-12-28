//! Was jedes Material in einer Schicht vom Teil druckt.

use crate::infill::{Fill, Line, fill};
use crate::iron::iron;
use crate::order::Kind;
use crate::params::{Params, Pattern};
use crate::region::Region;
use crate::sparse::Filling;
use crate::strips::strips;
use crate::surfaces::Surfaces;
use crate::tint::Tint;
use crate::walls::Wall;

/// Die Bahnen eines Materials.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Share {
    pub tool: usize,
    pub walls: Vec<Wall>,
    pub sparse: Vec<Filling>,
    /// Boden und volle Schichten innen. Je Fläche eine Liste, deren Reihenfolge zählt.
    pub solid: Vec<Vec<Line>>,
    /// Schmale volle Stücke, längs gefüllt.
    pub strips: Vec<Wall>,
    /// Ebenso an der Oberseite.
    pub top_strips: Vec<Wall>,
    /// Oberseite, je Fläche eine Liste.
    pub top: Vec<Vec<Line>>,
    /// Wege zum Glätten, je Fläche eine Liste.
    pub ironed: Vec<Vec<Line>>,
    pub bridge: Vec<Line>,
    /// Über Füllung gespannt.
    pub inner: Vec<Line>,
    pub gaps: Vec<Line>,
}

impl Share {
    pub fn is_empty(&self) -> bool {
        self.walls.is_empty()
            && self.sparse.is_empty()
            && self.solid.is_empty()
            && self.strips.is_empty()
            && self.top_strips.is_empty()
            && self.top.is_empty()
            && self.ironed.is_empty()
            && self.bridge.is_empty()
            && self.inner.is_empty()
            && self.gaps.is_empty()
    }
}

/// Eine Schicht, deren Bahnen verteilt werden.
pub(crate) struct Layer<'a> {
    pub p: &'a Params,
    pub outline: &'a Region,
    /// Umriss der Schicht darüber.
    pub above: Option<&'a Region>,
    /// Und der darunter.
    pub below: Option<&'a Region>,
    /// Nummer ab dem Teil und ab dem Druckbett.
    pub index: usize,
    pub number: usize,
    pub tint: Option<&'a Tint>,
}

impl Layer<'_> {
    /// Ob über oder unter einer kurzen Raupe nichts liegt.
    pub fn sees(&self, w: &Wall) -> bool {
        let middle = middle(&w.points);
        [self.above, self.below]
            .iter()
            .any(|r| r.is_none_or(|r| !r.contains(middle)))
    }

    /// Verteilt alles, was in der Schicht gedruckt wird. `s` ist das Innere.
    pub fn shares(
        &self,
        walls: Vec<Wall>,
        s: &Surfaces,
        sparse: Vec<Filling>,
        gaps: Vec<Line>,
    ) -> Vec<Share> {
        let Some(tint) = self.tint else {
            return vec![Share {
                walls,
                sparse,
                gaps,
                ..self.filled(self.p.tools.model, s)
            }];
        };
        let homes: Vec<(usize, Region)> = self.outline.islands().into_iter().fold(
            Vec::new(),
            |mut out: Vec<(usize, Region)>, r| {
                let tool = tint.inside(&r);
                match out.iter_mut().find(|h| h.0 == tool) {
                    // Die Stücke einer Schicht berühren sich nicht
                    Some(h) => h.1 = h.1.plus(&r),
                    None => out.push((tool, r)),
                }
                out
            },
        );
        let width = self.p.line_width;
        let deep: Vec<(usize, Region)> = tint
            .deep
            .iter()
            .map(|(t, r)| (*t, r.without_narrow(width)))
            .collect();
        let mut out: Vec<Share> = Vec::new();
        for (tool, s) in divide(s, &homes, &deep) {
            *share(&mut out, tool) = self.filled(tool, &s);
        }
        // Innen liegen die Grenzen versetzt, jede zweite Schicht andersherum: So greifen die
        // Materialien ineinander
        let inner = if self.index.is_multiple_of(2) {
            width
        } else {
            -width
        };
        for w in &walls {
            let shift = if w.index == 0 { 0.0 } else { inner };
            for (tool, w) in tint.divide(w, shift) {
                share(&mut out, tool).walls.push(w);
            }
        }
        for f in sparse {
            for l in f.lines {
                let tool = home(&homes, &l);
                let list = &mut share(&mut out, tool).sparse;
                let same = |o: &&mut Filling| o.width == f.width && o.flow == f.flow;
                match list.iter_mut().find(same) {
                    Some(o) => o.lines.push(l),
                    None => list.push(Filling {
                        lines: vec![l],
                        ..f
                    }),
                }
            }
        }
        for l in gaps {
            let tool = tint.at(middle(&l), true);
            share(&mut out, tool).gaps.push(l);
        }
        out.retain(|s| !s.is_empty());
        out.sort_by_key(|s| s.tool);
        out
    }

    /// Füllt Flächen mit einem Material, noch ohne Wände und lockere Füllung.
    fn filled(&self, tool: usize, s: &Surfaces) -> Share {
        let p = self.p;
        let width = |kind: Kind| p.width(kind, self.number);
        let straight = p.angle_in(p.solid_angle, self.index);
        let link = p.link;
        let full = |r: &Region, pattern: Pattern, kind: Kind| -> Vec<Vec<Line>> {
            let f = Fill::full(pattern, width(kind), straight);
            if pattern == Pattern::Lines {
                let lines = fill(r, &Fill { link, ..f });
                return lines.into_iter().map(|l| vec![l]).collect();
            }
            let sheets = r.islands().into_iter();
            sheets
                .map(|r| fill(&r, &Fill { link, ..f }))
                .filter(|l| !l.is_empty())
                .collect()
        };
        let mut narrow = Vec::new();
        let mut wide = |r: &Region| {
            let (rest, found) = strips(r, p.narrow, width(Kind::Solid), |w| self.sees(w));
            narrow.extend(found);
            rest
        };
        let solid = if s.bottom.is_empty() {
            // Sieht niemand, also zählt nur der kürzeste Weg
            full(&wide(&s.solid), Pattern::Lines, Kind::Solid)
        } else if p.bottom_pattern == Pattern::Monotonic {
            // Gleich gefüllte Flächen zusammen, dann gibt es an ihren Grenzen keine Naht
            full(
                &wide(&s.solid.plus(&s.bottom)),
                Pattern::Monotonic,
                Kind::Solid,
            )
        } else {
            let mut solid = full(&s.bottom, p.bottom_pattern, Kind::Solid);
            solid.extend(full(&wide(&s.solid), Pattern::Lines, Kind::Solid));
            solid
        };
        // Sichtbares behält sein Muster, solange es als Fläche zu erkennen ist
        let least = p.narrow.min(3.0 * width(Kind::Top));
        let (top, top_strips) = strips(&s.top, least, width(Kind::Top), |_| true);
        // Quer zu den Linien darunter, auf die es sich legt
        let inner = Fill {
            link,
            ..Fill::full(
                Pattern::Lines,
                width(Kind::InnerBridge),
                p.angle_in(p.angle, self.index.saturating_sub(1)) + 45.0,
            )
        };
        let ironed = p.iron.as_ref().map_or(Vec::new(), |how| {
            iron(s, self.outline, self.above, how, straight)
        });
        Share {
            tool,
            solid,
            strips: narrow,
            top: full(&top, p.top_pattern, Kind::Top),
            top_strips,
            ironed,
            bridge: lengthwise(&s.bridge, p.line_width, link),
            inner: fill(&s.inner, &inner),
            ..Share::default()
        }
    }
}

/// Teilt das Innere auf die Materialien auf. `homes` sind die Stücke der Schicht, `deep`
/// die Stellen, an denen eine Ober- oder Unterseite durchscheint.
fn divide(
    s: &Surfaces,
    homes: &[(usize, Region)],
    deep: &[(usize, Region)],
) -> Vec<(usize, Surfaces)> {
    let mut tools: Vec<usize> = homes.iter().chain(deep).map(|h| h.0).collect();
    tools.sort_unstable();
    tools.dedup();
    if let [tool] = tools[..] {
        return vec![(tool, s.clone())];
    }
    let covered = Region::all(deep.iter().map(|d| &d.1));
    let of = |list: &[(usize, Region)], tool: usize| {
        let own = list.iter().find(|h| h.0 == tool);
        own.map_or(Region::default(), |h| h.1.clone())
    };
    let areas: Vec<(usize, Region)> = tools
        .iter()
        .map(|t| (*t, of(homes, *t).minus(&covered).plus(&of(deep, *t))))
        .collect();
    let mut out: Vec<(usize, Surfaces)> = areas
        .iter()
        .map(|(tool, area)| {
            let part = Surfaces {
                top: s.top.within(area),
                bottom: s.bottom.within(area),
                solid: s.solid.within(area),
                inner: s.inner.within(area),
                ..Surfaces::default()
            };
            (*tool, part)
        })
        .collect();
    // Eine geteilte Brücke fände in der Mitte keinen Halt. Es gewinnt der größte Anteil
    for r in s.bridge.islands() {
        let share = |k: &usize| r.within(&areas[*k].1).area();
        if let Some(k) = (0..areas.len()).max_by(|a, b| share(a).total_cmp(&share(b))) {
            out[k].1.bridge = out[k].1.bridge.plus(&r);
        }
    }
    out
}

fn share(out: &mut Vec<Share>, tool: usize) -> &mut Share {
    let k = out.iter().position(|s| s.tool == tool).unwrap_or_else(|| {
        out.push(Share {
            tool,
            ..Share::default()
        });
        out.len() - 1
    });
    &mut out[k]
}

fn middle(l: &Line) -> [f64; 2] {
    [0, 1].map(|k| (l[0][k] + l[1][k]) / 2.0)
}

fn home(homes: &[(usize, Region)], l: &Line) -> usize {
    let at = match homes {
        [_] => homes.first(),
        _ => homes.iter().find(|h| h.1.contains(middle(l))),
    };
    at.or(homes.first()).map_or(0, |h| h.0)
}

/// Füllt jedes Stück entlang seiner längsten Ausdehnung.
pub(crate) fn lengthwise(region: &Region, width: f64, link: f64) -> Vec<Line> {
    region
        .islands()
        .iter()
        .flat_map(|r| {
            let f = Fill::full(Pattern::Lines, width, main_axis(r));
            fill(r, &Fill { link, ..f })
        })
        .collect()
}

/// Richtung der größten Ausdehnung in Grad, gewichtet nach Länge der Ränder.
fn main_axis(region: &Region) -> f64 {
    let edges: Vec<([f64; 2], f64)> = region
        .loops()
        .flat_map(|l| {
            (0..l.len())
                .map(|i| {
                    let (a, b) = (l[i], l[(i + 1) % l.len()]);
                    let far = (a[0] - b[0]).hypot(a[1] - b[1]);
                    ([(a[0] + b[0]) / 2.0, (a[1] + b[1]) / 2.0], far)
                })
                .collect::<Vec<_>>()
        })
        .collect();
    let sum: f64 = edges.iter().map(|e| e.1).sum();
    let middle = |k: usize| edges.iter().map(|e| e.0[k] * e.1).sum::<f64>() / sum;
    let (mx, my) = (middle(0), middle(1));
    let (mut xx, mut xy, mut yy) = (0.0, 0.0, 0.0);
    for ([x, y], w) in &edges {
        let (dx, dy) = (x - mx, y - my);
        xx += w * dx * dx;
        xy += w * dx * dy;
        yy += w * dy * dy;
    }
    (0.5 * (2.0 * xy).atan2(xx - yy)).to_degrees()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::region::square;

    #[test]
    fn a_ring_is_filled_without_its_hole() {
        let ring = square(0.0, 0.0, 20.0).minus(&square(5.0, 5.0, 10.0));
        let length: f64 = lengthwise(&ring, 0.4, 0.0)
            .iter()
            .flat_map(|l| l.windows(2))
            .map(|w| (w[0][0] - w[1][0]).hypot(w[0][1] - w[1][1]))
            .sum();
        assert!((length * 0.4 - ring.area()).abs() < 10.0, "{length}");
    }
}
