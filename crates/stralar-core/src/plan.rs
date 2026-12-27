use crate::adaptive::adaptive;
use crate::cut::Cut;
use crate::infill::{Line, fill};
use crate::params::{Params, Pattern};
use crate::region::Region;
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
    pub solid: Vec<Line>,
    pub bridge: Vec<Line>,
    pub gaps: Vec<Line>,
    pub support: SupportLayer,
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
    let shells = crate::parallel(cuts.len(), stop, |i| make(&outlines[i], &p.shell(false)))?;
    let (rings, inside): (Vec<_>, Vec<_>) = shells.into_iter().map(|w| (w.walls, w.inside)).unzip();
    let kinds = surfaces(&outlines, &inside, p, stop)?;
    let below = match &p.support {
        Some(s) => {
            let first = p.first_layer_width.unwrap_or(p.line_width);
            support(&outlines, cuts, s, [p.line_width, first], stop)?
        }
        None => vec![SupportLayer::default(); cuts.len()],
    };
    crate::parallel(cuts.len(), stop, |i| {
        let first = i == 0;
        let width = |w: f64| p.first_layer_width.filter(|_| first).unwrap_or(w);
        let (mut outline, mut walls) = (outlines[i].clone(), rings[i].clone());
        let mut s = kinds[i].clone();
        if first && (p.elephant_foot > 0.0 || p.first_layer_width.is_some()) {
            // Erst jetzt, nach der Aufteilung: Mit dem Einzug und den breiteren Wänden
            // der ersten Schicht sähe die zweite rundum wie ein Überhang aus
            outline = outline.grown(-p.elephant_foot);
            let real = make(&outline, &p.shell(true));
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
        let sparse = fill(
            &s.sparse,
            p.pattern,
            width(p.sparse_width),
            p.density,
            angle,
            i as f64 * p.shift * p.sparse_width,
            cuts[i].z,
        );
        // Gleich gefüllte Flächen zusammen, dann gibt es an ihren Grenzen keine Naht
        let mut inner = vec![&s.solid];
        let mut solid = Vec::new();
        let straight = p.angle_in(p.solid_angle, i);
        for (r, pattern, w) in [
            (&s.top, p.top_pattern, p.top_width),
            (&s.bottom, p.bottom_pattern, p.solid_width),
        ] {
            if pattern == Pattern::Lines && w == p.solid_width {
                inner.push(r);
            } else {
                solid.extend(fill(r, pattern, width(w), 1.0, straight, 0.0, 0.0));
            }
        }
        let inner = Region::all(inner);
        solid.extend(fill(
            &inner,
            Pattern::Lines,
            width(p.solid_width),
            1.0,
            straight,
            0.0,
            0.0,
        ));
        let gaps = if p.adaptive_walls {
            Region::default()
        } else {
            thin_gaps(&outline, p.walls, p.line_width, p.thin_walls)
        };
        LayerPlan {
            z: cuts[i].z,
            height: cuts[i].height,
            walls,
            sparse,
            solid,
            bridge: lengthwise(&s.bridge, p.line_width),
            gaps: lengthwise(&gaps, p.line_width),
            support: below[i].clone(),
            outline,
        }
    })
}

/// Füllt jedes Stück entlang seiner längsten Ausdehnung.
fn lengthwise(region: &Region, width: f64) -> Vec<Line> {
    region
        .islands()
        .iter()
        .flat_map(|r| fill(r, Pattern::Lines, width, 1.0, main_axis(r), 0.0, 0.0))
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
        let length: f64 = lengthwise(&ring, 0.4)
            .iter()
            .map(|[a, b]| (a[0] - b[0]).hypot(a[1] - b[1]))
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
