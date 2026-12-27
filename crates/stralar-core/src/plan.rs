use crate::adaptive::adaptive;
use crate::adhesion::{on_raft, surround};
use crate::cut::Cut;
use crate::infill::{Fill, Line, fill};
use crate::order::Kind;
use crate::params::{Params, Pattern};
use crate::region::Region;
use crate::strips::strips;
use crate::support::{SupportLayer, support};
use crate::surfaces::surfaces;
use crate::walls::{Shell, Wall, Walls, fixed, thin_gaps};

/// Alle Bahnen einer Schicht, noch ohne Reihenfolge und Tempo.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct LayerPlan {
    pub z: f64,
    pub height: f64,
    pub outline: Region,
    pub walls: Vec<Wall>,
    pub sparse: Vec<Line>,
    /// Boden und volle Schichten innen. Je Fläche eine Liste, deren Reihenfolge zählt.
    pub solid: Vec<Vec<Line>>,
    /// Schmale volle Stücke, längs gefüllt.
    pub strips: Vec<Wall>,
    /// Ebenso an der Oberseite.
    pub top_strips: Vec<Wall>,
    /// Oberseite, je Fläche eine Liste.
    pub top: Vec<Vec<Line>>,
    /// Was oben sichtbar bleibt.
    pub visible: Region,
    pub bridge: Vec<Line>,
    /// Über Füllung gespannt.
    pub inner: Vec<Line>,
    pub gaps: Vec<Line>,
    pub support: SupportLayer,
    pub brim: Vec<Wall>,
    pub skirt: Vec<Wall>,
}

/// `None`, wenn `stop` abbricht.
pub fn plan(cuts: &[Cut], p: &Params, stop: &(dyn Fn() -> bool + Sync)) -> Option<Vec<LayerPlan>> {
    let outlines = crate::parallel(cuts.len(), stop, |i| {
        let r = cuts[i].region.sized(p.outline, p.holes);
        if p.resolution > 0.0 {
            r.simple(p.resolution)
        } else {
            r
        }
    })?;
    let make = |outline: &Region, shell: &Shell| -> Walls {
        if p.adaptive_walls {
            adaptive(outline, shell)
        } else {
            fixed(outline, shell)
        }
    };
    let shells = crate::parallel(cuts.len(), stop, |i| make(&outlines[i], &p.shell(1)))?;
    let (rings, inside): (Vec<_>, Vec<_>) = shells.into_iter().map(|w| (w.walls, w.inside)).unzip();
    let kinds = surfaces(&outlines, &inside, p, stop)?;
    let below = match &p.support {
        Some(s) => {
            let widths = [1, p.adhesion.raft].map(|l| p.width(Kind::Support, l));
            support(&outlines, cuts, s, widths, stop)?
        }
        None => vec![SupportLayer::default(); cuts.len()],
    };
    let plans = crate::parallel(cuts.len(), stop, |i| {
        // Auf einem Floß ist nichts am Teil mehr die erste Schicht
        let layer = i + p.adhesion.raft;
        let first = layer == 0;
        let width = |kind: Kind| p.width(kind, layer);
        // Liegt eine Trennschicht dicht an, trägt sie wie ein Druckbett
        let held = touching(p, i, &below);
        let (mut outline, mut walls) = (outlines[i].clone(), rings[i].clone());
        let mut s = kinds[i].clone();
        if let Some(held) = held {
            s.bottom = s.bottom.plus(&s.bridge.within(held));
            s.bridge = s.bridge.minus(held);
        }
        if first && (p.elephant_foot > 0.0 || p.first_layer_width.is_some()) {
            // Erst jetzt, nach der Aufteilung: Mit dem Einzug und den breiteren Wänden
            // der ersten Schicht sähe die zweite rundum wie ein Überhang aus
            outline = outline.grown(-p.elephant_foot);
            let real = make(&outline, &p.shell(0));
            walls = real.walls;
            for r in s.parts_mut() {
                *r = r.within(&real.inside);
            }
        }
        let angle = if p.pattern == Pattern::Honeycomb {
            p.angle.rem_euclid(180.0)
        } else {
            p.angle_in(p.angle, i)
        };
        let sparse = Fill {
            pattern: p.pattern,
            width: width(Kind::Sparse),
            density: p.density,
            angle,
            shift: i as f64 * p.shift * p.sparse_width,
            z: cuts[i].z,
            link: p.link,
        };
        let straight = p.angle_in(p.solid_angle, i);
        let full = |r: &Region, pattern: Pattern, kind: Kind| -> Vec<Vec<Line>> {
            let link = p.link;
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
        let hidden = s.bottom.is_empty();
        let mut narrow = Vec::new();
        let mut wide = |r: &Region| {
            let (rest, found) = strips(r, p.narrow, width(Kind::Solid));
            narrow.extend(found);
            rest
        };
        let solid = if hidden {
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
        let (top, top_strips) = strips(&s.top, least, width(Kind::Top));
        let gaps = if p.adaptive_walls {
            Region::default()
        } else {
            thin_gaps(&outline, p.walls, p.line_width, p.thin_walls)
        };
        // Quer zu den Linien darunter, auf die es sich legt
        let inner = Fill {
            link: p.link,
            ..Fill::full(
                Pattern::Lines,
                width(Kind::InnerBridge),
                p.angle_in(p.angle, i.saturating_sub(1)) + 45.0,
            )
        };
        LayerPlan {
            z: cuts[i].z,
            height: cuts[i].height,
            walls,
            sparse: fill(&s.sparse, &sparse),
            solid,
            strips: narrow,
            top: full(&top, p.top_pattern, Kind::Top),
            top_strips,
            visible: s.top,
            bridge: lengthwise(&s.bridge, p.line_width, p.link),
            inner: fill(&s.inner, &inner),
            gaps: lengthwise(&gaps, p.line_width, p.link),
            support: below[i].clone(),
            outline,
            ..LayerPlan::default()
        }
    })?;
    let mut plans = on_raft(plans, p);
    surround(&mut plans, p);
    Some(plans)
}

/// Die dichte Stütze direkt unter einer Schicht, wenn sie ohne Luft anliegt.
fn touching<'a>(p: &Params, layer: usize, supports: &'a [SupportLayer]) -> Option<&'a Region> {
    let tight = p.support.as_ref().is_some_and(|s| s.gap <= 0.0);
    let below = &supports[layer.checked_sub(1).filter(|_| tight)?].dense;
    (!below.is_empty()).then_some(below)
}

/// Füllt jedes Stück entlang seiner längsten Ausdehnung.
fn lengthwise(region: &Region, width: f64, link: f64) -> Vec<Line> {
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
    use crate::cut::tests::cuboid;
    use crate::cut::{Sample, cut, heights};
    use crate::region::square;

    fn cuts() -> Vec<Cut> {
        let mut t = cuboid([0.0, 0.0, 0.0], [8.0, 20.0, 5.0]);
        t.extend(cuboid([22.0, 0.0, 0.0], [30.0, 20.0, 5.0]));
        t.extend(cuboid([0.0, 0.0, 5.0], [30.0, 20.0, 8.0]));
        cut(&t, &heights(8.0, 0.2, 0.2), Sample::Middle, &|| false).unwrap()
    }

    #[test]
    fn the_same_input_gives_the_same_paths() {
        let p = Params::default();
        let a = plan(&cuts(), &p, &|| false).unwrap();
        assert_eq!(a, plan(&cuts(), &p, &|| false).unwrap());
        assert_eq!(a.len(), 40);
        assert!(!a[25].bridge.is_empty() && a[24].bridge.is_empty());
    }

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

    #[test]
    fn the_first_layer_can_shrink_without_false_floors_above() {
        let p = Params {
            elephant_foot: 0.2,
            ..Params::default()
        };
        let (a, b) = (
            plan(&cuts(), &p, &|| false).unwrap(),
            plan(&cuts(), &Params::default(), &|| false).unwrap(),
        );
        assert!(a[0].outline.area() < b[0].outline.area() - 10.0);
        assert_eq!(a[1..], b[1..]);
    }
}
