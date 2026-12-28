//! Die Materialplätze richten sich nach dem, was im verbundenen Drucker steckt.

use crate::state::State;
use serde_json::{Value, json};
use stralar_data::{FilamentLibrary, Place};
use stralar_engine::Slot;
use stralar_printer::Tray;

/// Ob dieselbe Spule steckt. Rest und „in der Düse“ ändern sich im Betrieb dauernd.
fn same(a: &Tray, b: &Tray) -> bool {
    (a.empty, &a.code, &a.material, a.color) == (b.empty, &b.code, &b.material, b.color)
}

impl State {
    /// „A1“ oder „Außen“ wie am Drucker, sonst die Nummer.
    pub fn place(&self, i: usize) -> String {
        // Die Fächer gehören zum Drucker von Bambu Lab
        let stock = self.stock.get(i).filter(|_| !self.printer.klipper);
        let known = stock.map(|t| t.place.clone());
        known.unwrap_or_else(|| (i + 1).to_string())
    }

    /// Ebenso im Satz: „Platz A1“, aber „Außen“.
    pub fn place_text(&self, i: usize) -> String {
        let place = self.place(i);
        if place.ends_with(|c: char| c.is_ascii_digit()) {
            format!("Platz {place}")
        } else {
            place
        }
    }

    pub fn is_empty(&self, i: usize) -> bool {
        !self.printer.klipper && self.stock.get(i).is_some_and(|t| t.empty)
    }

    /// Übernimmt neu eingelegte Spulen. Ein von Hand gewähltes Filament bleibt, bis im Fach
    /// etwas anderes steckt.
    pub fn follow_stock(&mut self) {
        let view = &self.device.view;
        let model = view.identity.as_ref().and_then(|i| i.model);
        // Was in einem anderen Drucker steckt, hilft hier nicht
        let Some(status) = view
            .status
            .as_ref()
            .filter(|_| model == Some(self.printer.model.as_str()))
        else {
            return;
        };
        let news = status.trays.clone();
        // Ohne eine einzige Spule bleiben die eigenen Plätze
        if news.iter().all(|t| t.empty) && self.stock.is_empty() {
            return;
        }
        let first = self.stock.is_empty();
        let used = self.job().tool_order();
        let before = self.slots.clone();
        for tray in &news {
            let known = self.stock.iter().position(|t| t.place == tray.place);
            let i = known.unwrap_or(self.stock.len());
            if known.is_none() {
                self.stock.push(tray.clone());
                self.fill(i, tray);
            } else if !same(&self.stock[i], tray) {
                self.stock[i] = tray.clone();
                self.fill(i, tray);
            }
        }
        // Ein abgezogener Platz bleibt, sonst rückten die Farben bemalter Teile auf
        for t in &mut self.stock {
            t.empty |= news.iter().all(|n| n.place != t.place);
        }
        if first {
            self.settle(&before);
        }
        let differs = |i: &usize| {
            let kind = |s: &Slot| (s.filament, s.own.clone());
            before.get(*i).map(kind) != self.slots.get(*i).map(kind)
        };
        if first || used.iter().any(differs) {
            self.changed();
        }
    }

    fn fill(&mut self, i: usize, tray: &Tray) {
        if i >= self.slots.len() {
            let slot = self.slots[self.model_slot].clone();
            self.slots.push(slot);
        }
        let found = FilamentLibrary::get().reported(&tray.code, &tray.material);
        if let Some(f) = found.filter(|_| !tray.empty) {
            self.slots[i].filament = f;
            self.slots[i].own = None;
        }
        if let Some(c) = tray.color {
            self.slots[i].color = c;
        }
    }

    /// Beim ersten Mal: Die eigenen Plätze entfallen, gedruckt wird aus einem mit möglichst
    /// demselben Material wie bisher.
    fn settle(&mut self, before: &[Slot]) {
        self.slots.truncate(self.stock.len());
        let material = |s: &Slot| s.filament().material.clone();
        let old = before.get(self.model_slot).map(material);
        let full: Vec<usize> = (0..self.slots.len())
            .filter(|i| !self.is_empty(*i))
            .collect();
        let near = full
            .iter()
            .find(|i| Some(material(&self.slots[**i])) == old);
        self.model_slot = near.or(full.first()).copied().unwrap_or(0);
        self.ink = self.ink.filter(|k| usize::from(*k) < self.slots.len());
        // Diese Nummern meinten die alten Plätze
        for key in ["supportFilament", "supportInterfaceFilament"] {
            self.settings.reset(Place::Process, key);
        }
    }

    pub fn export_stock(&self) -> Value {
        let one = |t: &Tray| {
            json!({ "ort": t.place, "leer": t.empty, "kennung": t.code,
                "material": t.material, "farbe": t.color })
        };
        self.stock.iter().map(one).collect()
    }

    /// Legt so viele Plätze an, wie gemerkt sind. Ihr Filament steht bei den Plätzen.
    pub fn import_stock(&mut self, v: &Value) {
        let text = |t: &Value, key: &str| t[key].as_str().unwrap_or("").to_owned();
        let all = v.as_array().into_iter().flatten().take(64);
        for t in all.filter(|t| t["ort"].is_string()) {
            let color = serde_json::from_value(t["farbe"].clone());
            let tray = Tray {
                // Zum Senden zählt nur, was der Drucker selbst meldet
                number: 0,
                place: text(t, "ort"),
                empty: t["leer"].as_bool().unwrap_or(false),
                code: text(t, "kennung"),
                material: text(t, "material"),
                name: None,
                color: color.unwrap_or(None),
                left: None,
                loaded: false,
            };
            self.fill(self.stock.len(), &tray);
            self.stock.push(tray);
        }
        if !self.stock.is_empty() {
            self.slots.truncate(self.stock.len());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use stralar_printer::{Identity, Pin, Status, View};

    fn tray(place: &str, code: &str, material: &str, color: [u8; 3]) -> Tray {
        Tray {
            number: 0,
            place: place.into(),
            empty: material.is_empty(),
            code: code.into(),
            material: material.into(),
            name: None,
            color: (!material.is_empty()).then_some(color),
            left: None,
            loaded: false,
        }
    }

    fn report(s: &mut State, trays: Vec<Tray>) {
        let pin = Pin::from_hex(&"ab".repeat(32)).unwrap();
        s.device.view = View {
            identity: Some(Identity::new("00M00TEST000001", pin, Some("X1 Carbon"))),
            status: Some(Status {
                trays,
                ..Status::default()
            }),
            ..View::default()
        };
        s.follow_stock();
    }

    fn names(s: &State) -> Vec<String> {
        let one = |i: usize| format!("{} {}", s.place(i), s.slots[i].filament().name);
        (0..s.slots.len()).map(one).collect()
    }

    fn five() -> Vec<Tray> {
        vec![
            tray("A1", "GFL03", "PLA", [249, 140, 54]),
            tray("A2", "", "", [0; 3]),
            tray("A3", "GFG99", "PETG", [193; 3]),
            tray("A4", "GFG99", "PETG", [68, 48, 137]),
            tray("Außen", "GFG98", "PETG-CF", [160, 60, 247]),
        ]
    }

    #[test]
    fn the_places_are_those_of_the_printer() {
        let mut s = State::new();
        s.model_slot = 1;
        report(&mut s, five());
        let want = ["A1 PLA+", "A2 PETG", "A3 PETG", "A4 PETG", "Außen PETG-CF"];
        assert_eq!(names(&s), want);
        assert_eq!(s.slots[0].color, [249, 140, 54]);
        // Bisher PETG, also der erste volle Platz damit
        assert_eq!((s.model_slot, s.is_empty(1)), (2, true));
        assert_eq!(
            (s.place_text(2), s.place_text(4)),
            ("Platz A3".into(), "Außen".into())
        );
    }

    #[test]
    fn an_own_choice_lasts_until_the_spool_changes() {
        let mut s = State::new();
        report(&mut s, five());
        let lib = FilamentLibrary::get();
        s.slots[2].filament = lib.find("Bambu Lab", "PETG HF").unwrap();
        report(&mut s, five());
        let mut t = State::new();
        t.import(&s.export());
        assert_eq!(t.export(), s.export());
        report(&mut t, five());
        assert_eq!(names(&t)[2], "A3 PETG HF");
        let mut next = five();
        next[2] = tray("A3", "GFL99", "PLA", [1, 2, 3]);
        next.pop();
        report(&mut t, next);
        assert_eq!(
            (names(&t)[2].as_str(), t.slots[2].color),
            ("A3 PLA", [1, 2, 3])
        );
        assert!(t.slots.len() == 5 && t.is_empty(4));
    }

    #[test]
    fn another_model_changes_nothing() {
        let mut s = State::new();
        s.set_printer(crate::view_side::with_nozzle("A1", 0.4).unwrap());
        let before = s.export();
        report(&mut s, five());
        assert_eq!(s.export(), before);
        s.import(&json!({ "eingelegt": [5, { "ort": "A1", "farbe": "x" }, {}] }));
        assert_eq!((s.slots.len(), s.place(0)), (1, "A1".to_owned()));
    }
}
