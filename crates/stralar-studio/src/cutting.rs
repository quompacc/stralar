//! Teile zerschneiden, auf Wunsch mit Löchern und Stiften zum Kleben.

use crate::state::{State, Tool};
use stralar_mesh::{Pin, Point, pins_part};

/// Welche Hälfte nach dem Schneiden bleibt.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Keep {
    Both,
    Low,
    High,
}

/// Ab so vielen Dreiecken wartet die Suche nach Stellen, bis die Maus losgelassen ist.
const LARGE: usize = 50_000;

/// Stifte für den Schnitt, der gerade gezeigt wird.
#[derive(Debug, Default)]
pub struct Pins {
    pub on: bool,
    pub found: Vec<Pin>,
    /// Stand der Teile, Teil, Achse, Höhe und Ort, für die sie gesucht wurden.
    seen: Option<(u64, usize, usize, f32, [f32; 2])>,
}

impl Pins {
    /// Ob für den gezeigten Schnitt schon gesucht wurde.
    pub fn is_known(&self) -> bool {
        self.seen.is_some()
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

    /// Stifte braucht nur, wer beide Hälften behält.
    pub fn wants_pins(&self) -> bool {
        self.pins.on && self.cut_keep == Keep::Both
    }

    /// Sucht die Stellen für die Stifte neu, wenn sich Teil oder Schnitt geändert haben.
    /// Bei großen Netzen erst, wenn die Maus ruht: Dort dauert es bis zu einer Sekunde.
    pub fn follow_pins(&mut self, dragging: bool) {
        let Some(i) = self
            .selected
            .filter(|_| self.tool == Tool::Cut && self.wants_pins())
        else {
            return;
        };
        let part = &self.parts[i];
        let at = part.bounds().min[self.cut_axis] + self.cut_place(i);
        let now = (self.parts_version, i, self.cut_axis, at, part.at);
        if self.pins.seen == Some(now) {
            return;
        }
        if dragging && part.triangles() > LARGE {
            self.pins.found.clear();
            self.pins.seen = None;
        } else {
            self.pins.found = part.pins(self.cut_axis, at);
            self.pins.seen = Some(now);
        }
    }

    /// Die Löcher des gezeigten Schnitts als Linien.
    pub fn pin_lines(&self) -> Vec<[Point; 2]> {
        let Some((_, _, axis, at, _)) = self.pins.seen else {
            return Vec::new();
        };
        let all = self.pins.found.iter();
        all.flat_map(|p| p.outline(axis, at)).collect()
    }

    pub fn cut(&mut self, i: usize) {
        let part = &self.parts[i];
        let at = part.bounds().min[self.cut_axis] + self.cut_place(i);
        let pins = match self.wants_pins() {
            true => part.pins(self.cut_axis, at),
            false => Vec::new(),
        };
        let mut loose =
            (!pins.is_empty()).then(|| pins_part(format!("{} Stifte", part.name), &pins));
        if let Some(p) = &mut loose {
            p.color = part.color;
        }
        let halves = match part.split(self.cut_axis, at, &pins) {
            Ok(h) => h,
            Err(e) => return self.message = Some(e.to_string()),
        };
        self.remember();
        let [mut low, mut high] = halves;
        if self.cut_axis == 2 && loose.is_some() {
            high.holes_up();
        }
        let mut fits = true;
        if self.cut_keep == Keep::Both {
            let names = CUT_SIDES[self.cut_axis];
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
        s.pins.on = true;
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
}
