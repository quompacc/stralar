//! Teile zerschneiden, auf Wunsch mit Löchern und Stiften zum Kleben.

use crate::state::{State, Tool};
use stralar_mesh::{Pin, Point, Tail, pins_part};

/// Welche Hälfte nach dem Schneiden bleibt.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Keep {
    Both,
    Low,
    High,
}

/// Ab so vielen Dreiecken wartet die Suche nach Stellen, bis die Maus losgelassen ist.
const LARGE: usize = 50_000;

/// Wie die beiden Hälften zusammenhalten.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub enum Hold {
    #[default]
    None,
    /// Löcher in beiden und Stifte dazu, zum Kleben.
    Pins,
    /// Leiste und Nut, zum Zusammenschieben.
    Tail,
}

/// Was für den gezeigten Schnitt Platz hat.
#[derive(Debug, Clone, PartialEq)]
pub enum Found {
    Pins(Vec<Pin>),
    Tail(Option<Tail>),
}

/// Teil, Achse, Höhe, Ort und Verbindung, für die gesucht wurde, samt Stand der Teile.
type Seen = (u64, usize, usize, f32, [f32; 2], Hold);

/// Die Verbindung für den Schnitt, der gerade gezeigt wird.
#[derive(Debug, Default)]
pub struct Bond {
    pub hold: Hold,
    found: Option<(Seen, Found)>,
}

impl Bond {
    /// `None`, solange noch nicht gesucht wurde.
    pub fn found(&self) -> Option<&Found> {
        self.found.as_ref().map(|f| &f.1)
    }
}

/// Namen der beiden Hälften je Achse, die kleinere Seite zuerst.
pub const CUT_SIDES: [[&str; 2]; 3] = [["Links", "Rechts"], ["Vorne", "Hinten"], ["Unten", "Oben"]];

impl State {
    /// Stelle des Schnitts, gemessen ab der unteren, linken oder vorderen Kante des Teils.
    pub fn cut_place(&self, i: usize) -> f32 {
        let most = self.parts[i].size()[self.cut_axis];
        self.cut_at.unwrap_or(most / 2.0).clamp(0.0, most)
    }

    /// Eine Verbindung braucht nur, wer beide Hälften behält.
    fn hold(&self) -> Hold {
        match self.cut_keep {
            Keep::Both => self.bond.hold,
            _ => Hold::None,
        }
    }

    fn search(&self, i: usize, at: f32) -> Option<Found> {
        let part = &self.parts[i];
        match self.hold() {
            Hold::None => None,
            Hold::Pins => Some(Found::Pins(part.pins(self.cut_axis, at))),
            Hold::Tail => Some(Found::Tail(part.tail(self.cut_axis, at))),
        }
    }

    /// Sucht den Platz für die Verbindung neu, wenn sich Teil oder Schnitt geändert haben.
    /// Bei großen Netzen erst, wenn die Maus ruht: Dort dauert es bis zu ein paar Sekunden.
    pub fn follow_bond(&mut self, dragging: bool) {
        let cutting = self.tool == Tool::Cut && self.hold() != Hold::None;
        let Some(i) = self.selected.filter(|_| cutting) else {
            self.bond.found = None;
            return;
        };
        let part = &self.parts[i];
        let at = part.bounds().min[self.cut_axis] + self.cut_place(i);
        let now = (
            self.parts_version,
            i,
            self.cut_axis,
            at,
            part.at,
            self.bond.hold,
        );
        if self.bond.found.as_ref().is_some_and(|f| f.0 == now) {
            return;
        }
        self.bond.found = if dragging && part.triangles() > LARGE {
            None
        } else {
            self.search(i, at).map(|f| (now, f))
        };
    }

    /// Löcher oder Leiste des gezeigten Schnitts als Linien.
    pub fn bond_lines(&self) -> Vec<[Point; 2]> {
        let Some(((_, _, axis, at, ..), found)) = &self.bond.found else {
            return Vec::new();
        };
        match found {
            Found::Pins(all) => all.iter().flat_map(|p| p.outline(*axis, *at)).collect(),
            Found::Tail(t) => t.map(|t| t.outline(*axis, *at)).unwrap_or_default(),
        }
    }

    pub fn cut(&mut self, i: usize) {
        let part = &self.parts[i];
        let axis = self.cut_axis;
        let at = part.bounds().min[axis] + self.cut_place(i);
        let mut loose = None;
        let halves = match self.search(i, at) {
            Some(Found::Tail(Some(t))) => part.split_tail(axis, at, &t).map_err(|e| e.to_string()),
            Some(Found::Pins(pins)) if !pins.is_empty() => {
                let mut p = pins_part(format!("{} Stifte", part.name), &pins);
                p.color = part.color;
                loose = Some(p);
                part.split(axis, at, &pins).map_err(|e| e.to_string())
            }
            _ => part.split(axis, at, &[]).map_err(|e| e.to_string()),
        };
        let [mut low, mut high] = match halves {
            Ok(h) => h,
            Err(e) => return self.message = Some(e),
        };
        self.remember();
        if axis == 2 && self.hold() != Hold::None {
            high.holes_up();
        }
        let mut fits = true;
        if self.cut_keep == Keep::Both {
            let names = CUT_SIDES[axis];
            low.name = format!("{} {}", low.name, names[0].to_lowercase());
            high.name = format!("{} {}", high.name, names[1].to_lowercase());
        }
        match self.cut_keep {
            Keep::High => self.parts[i] = high,
            Keep::Low => self.parts[i] = low,
            Keep::Both => {
                self.parts[i] = low;
                // Aneinander gedruckt wären die Hälften wieder eins
                fits = self.put(high);
                if let Some(p) = loose {
                    fits &= self.put(p);
                }
            }
        }
        self.selected = Some(i);
        self.cut_at = None;
        if self.cut_keep == Keep::Both {
            self.look_at_parts();
        }
        self.parts_changed();
        self.tell_room(fits);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::arrange::overlap;
    use crate::parts::{area, tests::block};

    #[test]
    fn cutting_keeps_what_was_asked_for() {
        for (keep, heights) in [
            (Keep::Both, vec![4.0, 6.0]),
            (Keep::Low, vec![4.0]),
            (Keep::High, vec![6.0]),
        ] {
            let mut s = State::new();
            s.add(block([30.0, 20.0, 10.0]));
            (s.cut_keep, s.cut_at) = (keep, Some(4.0));
            s.cut(0);
            let got: Vec<f32> = s.parts.iter().map(|p| p.size()[2].round()).collect();
            assert_eq!(got, heights);
            assert!(s.parts.iter().all(|p| s.on_plate(p)));
            if keep == Keep::Both {
                assert!(!overlap(&area(&s.parts[0]), &area(&s.parts[1]), 1.0));
                assert_eq!(s.parts[1].name, "Klotz oben");
            }
            s.undo();
            assert_eq!(s.parts.len(), 1);
            assert_eq!(s.parts[0].size()[2].round(), 10.0);
        }
    }

    #[test]
    fn a_cut_with_pins_lays_them_beside_the_halves() {
        let mut s = State::new();
        s.add(block([30.0, 30.0, 40.0]));
        s.parts[0].color = Some(1);
        s.bond.hold = Hold::Pins;
        s.cut(0);
        let names: Vec<_> = s.parts.iter().map(|p| p.name.as_str()).collect();
        assert_eq!(names, ["Klotz unten", "Klotz oben", "Klotz Stifte"]);
        assert!(s.parts.iter().all(|p| s.on_plate(p) && p.color == Some(1)));
        s.undo();
        assert_eq!(s.parts.len(), 1);
        // Nur eine Hälfte bleibt ohne Löcher und ohne Stifte
        s.cut_keep = Keep::Low;
        s.cut(0);
        let plain = block([30.0, 30.0, 40.0]).split(2, 20.0, &[]).unwrap();
        assert_eq!(s.parts.len(), 1);
        assert_eq!(s.parts[0].triangles(), plain[0].triangles());
    }

    #[test]
    fn a_dovetail_joins_both_halves_without_loose_pieces() {
        let mut s = State::new();
        s.add(block([40.0, 30.0, 30.0]));
        s.tool = Tool::Cut;
        s.bond.hold = Hold::Tail;
        s.follow_bond(false);
        assert!(matches!(s.bond.found(), Some(Found::Tail(Some(_)))));
        assert!(!s.bond_lines().is_empty());
        s.cut(0);
        assert_eq!(s.parts.len(), 2);
        // Die Leiste ragt aus der unteren Hälfte, die Nut steckt in der oberen
        assert!(s.parts[0].size()[2] > 17.0 && s.parts[1].size()[2] < 15.1);
        assert!(s.parts.iter().all(|p| s.on_plate(p)));
    }
}
