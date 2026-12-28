use crate::Watch;
use crate::adaptive::adaptive;
use crate::adhesion::{on_raft, surround};
use crate::cut::Cut;
use crate::marks::SeamMarks;
use crate::order::Kind;
use crate::params::Params;
use crate::region::Region;
use crate::round::wider_holes;
use crate::share::{Layer, Share, lengthwise};
use crate::sparse::{combine, sparse};
use crate::support::{SupportLayer, support};
use crate::surfaces::{Surfaces, surfaces};
use crate::vase::mark;
use crate::walls::{Shell, Wall, Walls, fixed, one_on_top, thin_gaps};

/// Alle Bahnen einer Schicht, noch ohne Reihenfolge und Tempo.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct LayerPlan {
    pub z: f64,
    pub height: f64,
    pub outline: Region,
    /// Das Teil, nach Material. Ohne Bemalung ein einziger Eintrag.
    pub shares: Vec<Share>,
    /// Die Wand steigt ohne Absatz, siehe [`crate::vase`].
    pub spiral: bool,
    /// Was oben sichtbar bleibt.
    pub visible: Region,
    pub support: SupportLayer,
    /// Wo die Naht hin soll und wo nicht.
    pub seam: SeamMarks,
    pub brim: Vec<Wall>,
    pub skirt: Vec<Wall>,
}

impl LayerPlan {
    /// Alle Wände des Teils, gleich aus welchem Material.
    pub fn walls(&self) -> impl Iterator<Item = &Wall> {
        self.shares.iter().flat_map(|s| &s.walls)
    }
}

/// Wie weit die Rechnung nach jedem Schritt etwa ist. Gemessen an echten Teilen.
const OUTLINES: f64 = 0.03;
const SHELLS: f64 = 0.40;
const SURFACES: f64 = 0.55;
const SUPPORTS: f64 = 0.85;

/// `None`, wenn `watch` abbricht.
pub fn plan(cuts: &[Cut], p: &Params, watch: Watch) -> Option<Vec<LayerPlan>> {
    let outlines = crate::parallel(cuts.len(), watch.part(0.0, OUTLINES), |i| {
        let mut r = cuts[i].region.sized(p.outline, p.holes);
        if p.vase {
            r = r.without_holes();
        }
        if p.round_holes != 0.0 {
            r = wider_holes(&r, p.round_holes);
        }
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
    let make = |i: usize, outline: &Region, shell: &Shell| -> Walls {
        if p.one_wall_on_top {
            one_on_top(outline, outlines.get(i + 1), shell, make)
        } else {
            make(outline, shell)
        }
    };
    let shells = crate::parallel(cuts.len(), watch.part(OUTLINES, SHELLS), |i| {
        make(i, &outlines[i], &p.shell(1))
    })?;
    let inside: Vec<Region> = shells.iter().map(|w| w.inside.clone()).collect();
    let heights: Vec<f64> = cuts.iter().map(|c| c.height).collect();
    let mut kinds = surfaces(
        &outlines,
        &inside,
        &heights,
        p,
        watch.part(SHELLS, SURFACES),
    )?;
    if p.vase {
        // Über dem Boden steht nur die Wand
        for s in kinds.iter_mut().skip(p.bottom_layers.max(1)) {
            *s = Surfaces::default();
        }
    }
    let thick = if p.combine > 0.0 {
        combine(&mut kinds, cuts, p)
    } else {
        Vec::new()
    };
    let supports = if p.support.is_some() {
        SUPPORTS
    } else {
        SURFACES
    };
    let below = match &p.support {
        Some(s) => {
            let widths = [1, p.adhesion.raft].map(|l| p.width(Kind::Support, l));
            support(
                &outlines,
                cuts,
                s,
                &p.marks,
                widths,
                watch.part(SURFACES, supports),
            )?
        }
        None => vec![SupportLayer::default(); cuts.len()],
    };
    let plans = crate::parallel(cuts.len(), watch.part(supports, 1.0), |i| {
        // Auf einem Floß ist nichts am Teil mehr die erste Schicht
        let layer = i + p.adhesion.raft;
        let first = layer == 0;
        // Liegt eine Trennschicht dicht an, trägt sie wie ein Druckbett
        let held = touching(p, i, &below);
        let (mut outline, mut walls) = (outlines[i].clone(), shells[i].clone());
        let mut s = kinds[i].clone();
        if let Some(held) = held {
            s.bottom = s.bottom.plus(&s.bridge.within(held));
            s.bridge = s.bridge.minus(held);
        }
        if first && (p.elephant_foot > 0.0 || p.first_layer_width.is_some()) {
            // Erst jetzt, nach der Aufteilung: Mit dem Einzug und den breiteren Wänden
            // der ersten Schicht sähe die zweite rundum wie ein Überhang aus
            outline = outline.grown(-p.elephant_foot);
            let real = make(i, &outline, &p.shell(0));
            for r in s.parts_mut() {
                *r = r.within(&real.inside);
            }
            walls = real;
        }
        let gaps = if p.adaptive_walls || p.vase {
            Region::default()
        } else {
            thin_gaps(&outline, p.walls, p.line_width, p.thin_walls)
        };
        let how = Layer {
            p,
            outline: &outline,
            above: outlines.get(i + 1),
            below: i.checked_sub(1).map(|i| &outlines[i]),
            index: i,
            number: layer,
            tint: p.tints.get(i),
        };
        let sparse = sparse(&kinds, thick.get(i), cuts, p, [i, layer]);
        let gaps = lengthwise(&gaps, p.line_width, p.link);
        let walls = walls.plugged(p.line_width, |w| how.sees(w));
        let shares = how.shares(walls, &s, sparse, gaps);
        LayerPlan {
            z: cuts[i].z,
            height: cuts[i].height,
            shares,
            visible: s.top,
            support: below[i].clone(),
            seam: p
                .marks
                .get(i)
                .map_or(SeamMarks::default(), |m| m.seam.clone()),
            outline,
            ..LayerPlan::default()
        }
    })?;
    let mut plans = plans;
    if p.vase {
        mark(&mut plans, p.bottom_layers);
    }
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cut::cut;
    use crate::cut::tests::cuboid;
    use crate::heights;

    fn cuts() -> Vec<Cut> {
        let mut t = cuboid([0.0, 0.0, 0.0], [8.0, 20.0, 5.0]);
        t.extend(cuboid([22.0, 0.0, 0.0], [30.0, 20.0, 5.0]));
        t.extend(cuboid([0.0, 0.0, 5.0], [30.0, 20.0, 8.0]));
        cut(&t, &heights(8.0, 0.2, 0.2), Watch::idle()).unwrap()
    }

    #[test]
    fn the_same_input_gives_the_same_paths() {
        let p = Params::default();
        let a = plan(&cuts(), &p, Watch::idle()).unwrap();
        assert_eq!(a, plan(&cuts(), &p, Watch::idle()).unwrap());
        assert_eq!(a.len(), 40);
        assert!(!a[25].shares[0].bridge.is_empty() && a[24].shares[0].bridge.is_empty());
    }

    #[test]
    fn the_first_layer_can_shrink_without_false_floors_above() {
        let p = Params {
            elephant_foot: 0.2,
            ..Params::default()
        };
        let (a, b) = (
            plan(&cuts(), &p, Watch::idle()).unwrap(),
            plan(&cuts(), &Params::default(), Watch::idle()).unwrap(),
        );
        assert!(a[0].outline.area() < b[0].outline.area() - 10.0);
        assert_eq!(a[1..], b[1..]);
    }
}
