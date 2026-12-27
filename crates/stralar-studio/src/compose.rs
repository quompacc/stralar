//! Teile verrechnen und beschriften.

use crate::font::Fonts;
use crate::state::State;
use stralar_engine::{Rings, letters};
use stralar_mesh::{Coat, Join, Part, Spot};

/// Was das Werkzeug „Text“ schreiben soll, Maße in mm.
#[derive(Debug, Clone, PartialEq)]
pub struct Lettering {
    pub words: String,
    /// Höhe eines großen Buchstabens.
    pub size: f32,
    pub deep: f32,
    pub sunk: bool,
    /// Teil und Stelle darauf.
    pub on: Option<(usize, Spot)>,
    /// Drehung in Grad.
    pub angle: f32,
}

impl Default for Lettering {
    fn default() -> Self {
        Self {
            words: String::new(),
            size: 10.0,
            deep: 1.0,
            sunk: false,
            on: None,
            angle: 0.0,
        }
    }
}

impl Lettering {
    /// Teil, Stelle und Umrisse, sobald es etwas zu sehen gibt.
    pub fn ready(&self) -> Option<(usize, Spot, Rings)> {
        let (i, spot) = self.on?;
        let rings = letters(Fonts::outline(self.words.trim(), self.size));
        let spot = Spot {
            angle: self.angle,
            ..spot
        };
        (!rings.is_empty()).then_some((i, spot, rings))
    }
}

fn is_painted(p: &Part) -> bool {
    [Coat::Support, Coat::Seam].iter().any(|c| p.is_painted(*c))
}

impl State {
    /// Schreibt den Text auf das Teil.
    pub fn write(&mut self) {
        let Some((i, spot, rings)) = self.lettering.ready() else {
            return;
        };
        let t = &self.lettering;
        match self.parts[i].stamped(&rings, spot, t.deep, t.sunk) {
            Ok(new) => self.replace(i, None, new),
            Err(e) => self.message = Some(e.to_string()),
        }
    }

    /// Das Teil, mit dem das ausgewählte verrechnet wird: das gewählte, sonst eines, das
    /// es berührt, sonst irgendein anderes.
    pub fn partner(&self) -> Option<usize> {
        let own = self.selected?;
        let b = self.parts.get(own)?.bounds();
        let near = |p: &Part| {
            let c = p.bounds();
            (0..3).all(|i| b.min[i] <= c.max[i] && c.min[i] <= b.max[i])
        };
        let others = || (0..self.parts.len()).filter(|i| *i != own);
        others()
            .find(|i| self.partner == Some(*i))
            .or_else(|| others().find(|i| near(&self.parts[*i])))
            .or_else(|| others().next())
    }

    /// Verrechnet das ausgewählte Teil mit seinem Partner.
    pub fn join(&mut self) {
        let (Some(a), Some(b)) = (self.selected, self.partner()) else {
            return;
        };
        match self.parts[a].join(&self.parts[b], self.join_how) {
            Ok(mut new) => {
                // Fällt unten etwas weg, soll der Rest trotzdem auf der Platte stehen
                if self.parts[a].lift == 0.0 || self.join_how == Join::Both {
                    new.lift = 0.0;
                }
                self.replace(a, Some(b), new);
            }
            Err(e) => self.message = Some(e.to_string()),
        }
    }

    /// Setzt `new` an die Stelle von Teil `i`, `used` ist darin aufgegangen.
    fn replace(&mut self, i: usize, used: Option<usize>, new: Part) {
        let painted = [Some(i), used]
            .iter()
            .flatten()
            .any(|k| is_painted(&self.parts[*k]));
        self.remember();
        self.parts[i] = new;
        self.selected = Some(i);
        if let Some(k) = used {
            self.parts.remove(k);
            self.selected = Some(i - usize::from(k < i));
        }
        self.partner = None;
        self.parts_changed();
        if painted {
            self.message = Some("Bemalung ging dabei verloren".into());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::parts::tests::block;

    #[test]
    fn a_pin_makes_a_hole_and_both_steps_can_be_undone() {
        let mut s = State::new();
        s.add(block([40.0, 40.0, 10.0]));
        s.add(block([6.0, 6.0, 20.0]));
        s.parts[1].at = s.parts[0].at;
        s.selected = Some(0);
        assert_eq!(s.partner(), Some(1));
        s.join_how = Join::Less;
        s.join();
        assert_eq!((s.parts.len(), s.selected), (1, Some(0)));
        assert!(s.parts[0].triangles() > 12);
        s.undo();
        assert_eq!(s.parts.len(), 2);
        // Andersherum bleibt nur das Stück darüber, und es steht auf der Platte
        s.selected = Some(1);
        s.join();
        assert_eq!((s.parts.len(), s.selected), (1, Some(0)));
        assert_eq!(s.parts[0].size(), [6.0, 6.0, 10.0]);
        assert_eq!((s.parts[0].lift, s.job().obstacle()), (0.0, None));
    }

    #[test]
    fn text_is_written_where_it_was_put() {
        let mut s = State::new();
        s.add(block([80.0, 30.0, 5.0]));
        let at = s.parts[0].at;
        s.lettering.on = Some((
            0,
            Spot {
                at: [at[0], at[1], 5.0],
                out: [0.0, 0.0, 1.0],
                angle: 0.0,
            },
        ));
        s.write();
        assert_eq!(s.parts[0].triangles(), 12, "no words, no change");
        s.lettering.words = "Grüße 8%".into();
        s.write();
        assert!(s.parts[0].triangles() > 200);
        assert!((s.parts[0].size()[2] - 6.0).abs() < 1e-3);
        assert_eq!(s.lettering.on, None);
        assert_eq!(s.message, None);
    }
}
