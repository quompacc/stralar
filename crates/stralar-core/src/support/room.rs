//! Der Platz um das Teil: Wo darf eine Stütze sein, und von wo kommt sie zum Druckbett?

use super::{Support, over, under};
use crate::Watch;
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
    /// Hier steht er mit dem ganzen Fuß auf dem Teil, wenn er gerade hinuntergeht. Erst
    /// ausgerechnet, wenn ein Ast es wissen will.
    firm: Vec<Option<Region>>,
}

/// So viel ihrer größten Neigung brauchen Äste auf dem Weg zum Druckbett höchstens. Mit weniger
/// Reserve verlieren sie ihn an Rundungsfehler.
const FLIGHT: f64 = 0.9;
/// So viel vom Radius muss auf dem Teil stehen.
const FOOT: f64 = 0.9;
/// Bis zu dieser Neigung gilt eine Stelle als Boden, als Höhe je Breite.
const FLAT: f64 = 0.6;
/// So viele Schichten darunter werden dafür angesehen, gleichmäßig verteilt.
const LOOKS: usize = 6;

pub struct Room {
    /// Je Schicht, wo keine Stütze sein darf.
    pub closed: Vec<Region>,
    outlines: Vec<Region>,
    heights: Vec<f64>,
    /// Von einer Schicht bis zum nächsten Teil darunter, auf dem eine Stütze stehen kann.
    air: Vec<f64>,
    fields: [Option<Field>; SIZES.len()],
    /// Größter Schritt zur Seite je Schicht.
    pub steps: Vec<f64>,
}

/// Die berechnete Dicke, die für `radius` gilt.
fn size(radius: f64) -> usize {
    let k = SIZES.iter().position(|s| *s >= radius - 1e-9);
    k.unwrap_or(SIZES.len() - 1)
}

impl Room {
    pub fn new(outlines: &[Region], cuts: &[Cut], s: &Support, watch: Watch) -> Option<Self> {
        let closed = crate::parallel(cuts.len(), watch, |i| {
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
            outlines: outlines.to_vec(),
            air: cuts
                .iter()
                .map(|c| c.height + s.gap.max(c.height))
                .collect(),
            heights: cuts.iter().map(|c| c.z).collect(),
            fields: Default::default(),
            steps: cuts.iter().map(|c| c.height * slope).collect(),
        })
    }

    fn field(&mut self, radius: f64, watch: Watch) -> Option<&Field> {
        let k = size(radius);
        if self.fields[k].is_none() {
            let hit = crate::parallel(self.closed.len(), watch.quiet(), |i| {
                self.closed[i].grown(SIZES[k]).simple(DETAIL)
            })?;
            let mut trapped: Vec<Region> = Vec::with_capacity(hit.len());
            for (i, h) in hit.iter().enumerate() {
                if watch.stopped() {
                    return None;
                }
                trapped.push(match trapped.last() {
                    Some(t) => {
                        // Mit runden Ecken: Spitze gäben dort mehr Weg frei, als ein Ast schafft
                        let open = t.rounded(-FLIGHT * self.steps[i], DETAIL / 3.0);
                        h.plus(&open).simple(DETAIL / 3.0)
                    }
                    None => h.clone(),
                });
            }
            self.fields[k] = Some(Field {
                firm: vec![None; hit.len()],
                hit,
                trapped,
            });
        }
        self.fields[k].as_ref()
    }

    /// Wo ein Ast dieser Dicke landen kann. `None` heißt abgebrochen.
    pub fn firm(&mut self, layer: usize, radius: f64, watch: Watch) -> Option<&Region> {
        self.field(radius, watch)?;
        let k = size(radius);
        let field = self.fields[k].as_mut()?;
        Some(field.firm[layer].get_or_insert_with(|| {
            // Der Fuß darf an einer Schräge auf mehreren Schichten zugleich stehen, und
            // zwischen ihm und dem Teil liegt Luft
            let deep = self.air[layer] + 2.0 * SIZES[k] * FLAT;
            let near = |b: &usize| self.heights[layer] - self.heights[*b] <= deep + 1e-6;
            let count = (0..layer).rev().take_while(near).count();
            let step = count.div_ceil(LOOKS).max(1);
            let ground = (layer - count..layer).step_by(step);
            Region::all(ground.map(|b| &self.outlines[b]))
                .grown(-FOOT * SIZES[k])
                .simple(DETAIL)
        }))
    }

    /// Wo die Mitte eines Astes nicht sein darf. Mit `plate` auch dort nicht, von wo
    /// er das Druckbett nicht mehr erreicht. `None` heißt abgebrochen.
    pub fn blocked(
        &mut self,
        layer: usize,
        radius: f64,
        plate: bool,
        watch: Watch,
    ) -> Option<&Region> {
        let f = self.field(radius, watch)?;
        Some(if plate {
            &f.trapped[layer]
        } else {
            &f.hit[layer]
        })
    }
}
