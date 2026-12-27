//! Die Füllung im Inneren: welches Muster wo, und mehrere Schichten auf einmal.

use crate::cut::Cut;
use crate::infill::{Fill, Line, fill};
use crate::order::Kind;
use crate::params::{Params, Pattern};
use crate::region::Region;
use crate::surfaces::Surfaces;

/// Ein Muster mit eigener Dichte und Bahnbreite.
#[derive(Debug, Clone, PartialEq)]
pub struct Zone {
    pub pattern: Pattern,
    /// 0 bis 1.
    pub density: f64,
    pub width: f64,
}

/// Außen, an allem was man sieht, eine andere Füllung als im Kern. Längen in Millimetern.
#[derive(Debug, Clone, PartialEq)]
pub struct Zones {
    /// Dicke der äußeren Füllung.
    pub depth: f64,
    /// So weit reicht die innere in die äußere hinein, damit beide zusammenhalten.
    pub lock: f64,
    pub skin: Zone,
    pub core: Zone,
}

/// Füllung mit einer Bahnbreite.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Filling {
    pub lines: Vec<Line>,
    pub width: f64,
    /// Material im Verhältnis zur Höhe der Schicht. Über 1, wenn sie die Schichten darunter
    /// mit füllt.
    pub flow: f64,
}

/// Füllung, die für mehrere Schichten auf einmal gedruckt wird.
#[derive(Debug, Clone, Default)]
pub struct Thick {
    region: Region,
    flow: f64,
    /// Nummer des Pakets. Danach richtet sich der Winkel, sonst lägen bei zwei Schichten
    /// je Paket alle Linien gleich.
    count: usize,
}

/// Schmalere gemeinsame Stellen lohnen nicht, in Bahnbreiten.
const NARROW: f64 = 3.0;

/// Fasst die Füllung benachbarter Schichten zusammen, solange sie gemeinsam höchstens
/// `p.combine` hoch sind. Gedruckt wird sie mit der obersten.
pub fn combine(kinds: &mut [Surfaces], cuts: &[Cut], p: &Params) -> Vec<Thick> {
    let mut out = vec![Thick::default(); kinds.len()];
    let mut from = 1;
    let mut count = 0;
    while from < kinds.len() {
        let (mut to, mut height) = (from, cuts[from].height);
        while to + 1 < kinds.len() && height + cuts[to + 1].height <= p.combine + 1e-6 {
            to += 1;
            height += cuts[to].height;
        }
        if to > from {
            let mut shared = kinds[from].sparse.clone();
            for k in &kinds[from + 1..=to] {
                shared = shared.within(&k.sparse);
            }
            let shared = shared
                .without_narrow(NARROW * p.sparse_width)
                .within(&shared);
            if !shared.is_empty() {
                for k in &mut kinds[from..=to] {
                    k.sparse = k.sparse.minus(&shared).without_narrow(p.sparse_width);
                }
                out[to] = Thick {
                    region: shared,
                    flow: height / cuts[to].height,
                    count,
                };
            }
        }
        count += 1;
        from = to + 1;
    }
    out
}

/// Der Teil der Füllung, der höchstens `depth` von einer Wand oder einer vollen Fläche
/// entfernt ist.
fn skin(kinds: &[Surfaces], cuts: &[Cut], i: usize, all: &Region, depth: f64) -> Region {
    let near = |k: &usize| (cuts[*k].z - cuts[i].z).abs() <= depth + 1e-6;
    let below = (0..i).rev().take_while(near);
    let above = (i + 1..kinds.len()).take_while(near);
    let full: Vec<&Region> = below.chain(above).flat_map(|k| kinds[k].full()).collect();
    let rim = all.minus(&all.grown(-depth));
    rim.plus(&Region::all(full).within(all))
}

/// Die ganze Füllung einer Schicht. `layer` zählt mit Floß.
pub fn sparse(
    kinds: &[Surfaces],
    thick: Option<&Thick>,
    cuts: &[Cut],
    p: &Params,
    [i, layer]: [usize; 2],
) -> Vec<Filling> {
    let mut out = Vec::new();
    let mut add = |region: &Region, zone: &Zone, flow: f64, count: usize| {
        let width = p.first_layer_width.filter(|_| layer == 0);
        let width = width.unwrap_or(zone.width);
        let still = matches!(zone.pattern, Pattern::Honeycomb | Pattern::Crosshatch);
        let lines = fill(
            region,
            &Fill {
                pattern: zone.pattern,
                width,
                density: zone.density,
                angle: if still {
                    p.angle.rem_euclid(180.0)
                } else {
                    p.angle_in(p.angle, count)
                },
                shift: i as f64 * p.shift * p.sparse_width,
                z: cuts[i].z,
                link: p.link,
            },
        );
        if !lines.is_empty() {
            out.push(Filling { lines, width, flow });
        }
    };
    let everywhere = Zone {
        pattern: p.pattern,
        density: p.density,
        width: p.width(Kind::Sparse, layer),
    };
    let zones = p.zones.as_ref().filter(|z| z.depth > 0.0);
    let own = (&kinds[i].sparse, 1.0, i);
    let shared = thick.map(|t| (&t.region, t.flow, t.count));
    for (region, flow, count) in [Some(own), shared].into_iter().flatten() {
        let Some(z) = zones else {
            add(region, &everywhere, flow, count);
            continue;
        };
        let skin = skin(kinds, cuts, i, region, z.depth);
        let core = region.minus(&skin);
        add(&core.grown(z.lock).within(region), &z.core, flow, count);
        add(&skin, &z.skin, flow, count);
    }
    out
}
