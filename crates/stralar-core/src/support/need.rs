//! Findet, was Halt braucht.

use super::{Support, under};
use crate::Watch;
use crate::cut::Cut;
use crate::infill::{Fill, fill, turned};
use crate::marks::Marks;
use crate::params::Pattern;
use crate::region::{Region, Spot};
use crate::thin::far;

/// Über diese Höhe wird geprüft, ob eine Schräge wirklich zu flach ist.
const LOOK_BACK: f64 = 1.0;
/// So viel darf sie dabei über den Winkel hinausgehen. Hält Messrauschen heraus.
const NOISE: f64 = 0.1;

/// Je Schicht die Fläche, die ihre Stütze oben abschließen soll, schon mit Luft
/// zum Teil darüber.
pub fn contacts(
    outlines: &[Region],
    cuts: &[Cut],
    s: &Support,
    marks: &[Marks],
    width: f64,
    watch: Watch,
) -> Option<Vec<Region>> {
    let found = crate::parallel(cuts.len(), watch, |t| {
        if under(s, cuts, t).is_none() {
            return Region::default(); // darunter ist kein Platz
        }
        let mut r = Region::default();
        if s.everywhere {
            r = overhang(outlines, cuts, t, s, marks.get(t).map(|m| &m.bare), width);
        }
        if let Some(m) = marks.get(t).filter(|m| !m.held.is_empty()) {
            r = r.plus(&wanted(outlines, t, &m.held, width));
        }
        r.grown(s.grow)
    })?;
    let mut out = vec![Region::default(); cuts.len()];
    for (t, r) in found.into_iter().enumerate() {
        if let Some(k) = under(s, cuts, t).filter(|_| !r.is_empty()) {
            out[k] = if out[k].is_empty() {
                r
            } else {
                out[k].plus(&r)
            };
        }
    }
    Some(out)
}

/// Aufgemalte Stützen gelten ohne Rücksicht auf Winkel und Brücken.
fn wanted(outlines: &[Region], t: usize, held: &Region, width: f64) -> Region {
    let over = outlines[t].minus(&outlines[t - 1]).within(held);
    let wide = over.without_narrow(width);
    wide.plus(&over.minus(&wide).grown(1.2 * width))
}

fn overhang(
    outlines: &[Region],
    cuts: &[Cut],
    t: usize,
    s: &Support,
    bare: Option<&Region>,
    width: f64,
) -> Region {
    let slope = s.from_angle.clamp(1.0, 89.0).to_radians().tan();
    let step = cuts[t].height * slope;
    let mut over = outlines[t].minus(&outlines[t - 1].grown(step));
    if let Some(b) = bare {
        over = over.minus(b);
    }
    if over.is_empty() {
        return over;
    }
    // Eine einzelne kleine Stufe trägt sich selbst. Eine Schräge besteht zwar auch aus
    // kleinen Stufen, kommt über mehrere Schichten aber weiter hinaus
    let mut low = t - 1;
    let mut reach = step;
    while low > 0 && cuts[t].z - cuts[low].z < LOOK_BACK {
        reach += cuts[low].height * slope;
        low -= 1;
    }
    let real = outlines[t].minus(&outlines[low].grown(reach + NOISE));
    let wide = over.without_narrow(width);
    let narrow = over.minus(&wide).within(&real.grown(step));
    // Ein Zipfel, der hier erst anfängt, schwebt, auch wenn weiter unten eine Wand nah ist.
    // Nur was an ihr klebt, weil sich die Bahnen berühren, hält so
    let own = outlines[t].islands().into_iter();
    let loose = own.filter(|r| r.grown(width).within(&outlines[t - 1]).is_empty());
    let narrow = narrow.plus(&Region::all(&loose.collect::<Vec<_>>()).within(&over));
    // Streifen unter Schrägen sind schmaler als eine Bahn. Etwas breiter reichen sie an
    // den nächsten heran und werden zusammen eine Fläche
    let mut found = wide.plus(&narrow.grown(1.2 * width));
    if s.skip_bridges {
        let free: Vec<Region> = found
            .islands()
            .into_iter()
            .filter(|r| !bridged(r, &outlines[t - 1], step + width, s.longest_bridge))
            .collect();
        found = Region::all(&free);
    }
    found
}

/// Ob sich die Fläche in einer Richtung durchgehend von Halt zu Halt spannen lässt.
fn bridged(region: &Region, below: &Region, reach: f64, longest: f64) -> bool {
    let hold = below.grown(reach + 0.1);
    (0..12).any(|k| {
        let angle = f64::from(k) * 15.0;
        let lines = fill(
            region,
            &Fill {
                density: 0.4,
                ..Fill::full(Pattern::Strokes, 0.4, angle)
            },
        );
        let (mut all, mut good) = (0.0, 0.0);
        for [a, b] in lines.iter().map(|l| [l[0], l[1]]) {
            let length = far(a, b);
            all += length;
            let fits = longest <= 0.0 || length <= longest;
            if fits && hold.contains(beyond(b, a, 0.3)) && hold.contains(beyond(a, b, 0.3)) {
                good += length;
            }
        }
        all > 0.0 && good > 0.95 * all
    })
}

/// Der Punkt `by` hinter `b`, von `a` aus gesehen.
fn beyond(a: Spot, b: Spot, by: f64) -> Spot {
    let angle = (b[1] - a[1]).atan2(b[0] - a[0]).to_degrees();
    let d = turned([by, 0.0], angle);
    [b[0] + d[0], b[1] + d[1]]
}
