//! Der Platz um das Teil: Wo darf eine Stütze sein, und von wo kommt sie zum Druckbett?

use super::{Support, over, under};
use crate::cut::Cut;
use crate::region::Region;

/// Dicken, für die der Platz berechnet wird, als Radius. Dazwischen gilt die
/// nächstgrößere. Für jede eigens zu rechnen, wäre zu langsam.
const SIZES: [f64; 16] = [
    0.3, 0.6, 1.0, 1.25, 1.5, 1.75, 2.0, 2.5, 3.0, 3.5, 4.0, 5.0, 6.0, 7.0, 8.5, 10.0,
];
/// Genauigkeit dieser Flächen.
const DETAIL: f64 = 0.03;

/// Verbotene Orte für die Mitte eines Astes einer bestimmten Dicke, je Schicht.
struct Field {
    /// Hier berührt er das Teil.
    hit: Vec<Region>,
    /// Hier kommt er nicht mehr am Teil vorbei nach unten.
    trapped: Vec<Region>,
}

pub struct Room {
    /// Je Schicht, wo keine Stütze sein darf.
    pub closed: Vec<Region>,
    fields: [Option<Field>; SIZES.len()],
    /// Größter Schritt zur Seite je Schicht.
    pub steps: Vec<f64>,
}

impl Room {
    pub fn new(
        outlines: &[Region],
        cuts: &[Cut],
        s: &Support,
        stop: &(dyn Fn() -> bool + Sync),
    ) -> Option<Self> {
        let closed = crate::parallel(cuts.len(), stop, |i| {
            // Seitlich der Abstand, darüber und darunter die Luft
            let side = outlines[i].grown(s.side_gap);
            let from = (0..i).rev().take_while(|b| over(s, cuts, *b) > i).last();
            let to = (i + 1..cuts.len())
                .take_while(|t| under(s, cuts, *t).is_none_or(|k| k < i))
                .last();
            let near = from.unwrap_or(i)..to.unwrap_or(i) + 1;
            Region::all(outlines[near].iter().chain([&side]))
        })?;
        let slope = s.branch_angle.clamp(1.0, 80.0).to_radians().tan();
        Some(Self {
            closed,
            fields: Default::default(),
            steps: cuts.iter().map(|c| c.height * slope).collect(),
        })
    }

    fn field(&mut self, radius: f64, stop: &(dyn Fn() -> bool + Sync)) -> Option<&Field> {
        let k = SIZES
            .iter()
            .position(|s| *s >= radius - 1e-9)
            .unwrap_or(SIZES.len() - 1);
        if self.fields[k].is_none() {
            let hit = crate::parallel(self.closed.len(), stop, |i| {
                self.closed[i].grown(SIZES[k]).simple(DETAIL)
            })?;
            let mut trapped: Vec<Region> = Vec::with_capacity(hit.len());
            for (i, h) in hit.iter().enumerate() {
                if stop() {
                    return None;
                }
                trapped.push(match trapped.last() {
                    Some(t) => h.plus(&t.grown(-self.steps[i])).simple(DETAIL),
                    None => h.clone(),
                });
            }
            self.fields[k] = Some(Field { hit, trapped });
        }
        self.fields[k].as_ref()
    }

    /// Wo die Mitte eines Astes nicht sein darf. Mit `plate` auch dort nicht, von wo
    /// er das Druckbett nicht mehr erreicht. `None` heißt abgebrochen.
    pub fn blocked(
        &mut self,
        layer: usize,
        radius: f64,
        plate: bool,
        stop: &(dyn Fn() -> bool + Sync),
    ) -> Option<&Region> {
        let f = self.field(radius, stop)?;
        Some(if plate {
            &f.trapped[layer]
        } else {
            &f.hit[layer]
        })
    }
}
