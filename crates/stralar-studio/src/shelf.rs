//! Was dem Nutzer selbst gehört: eigene Filamente und eigene Druckprofile.

use crate::state::{State, compatible};
use serde_json::{Value, json};
use std::sync::Arc;
use stralar_data::{FilamentLibrary, Knob, Own, Process, Settings};
use stralar_engine::Slot;

/// Ein Filament zur Auswahl: aus der Datenbank oder ein eigenes, jeweils mit seiner Stelle.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Pick {
    Stock(usize),
    Own(usize),
}

/// Ein eigenes Druckprofil: ein vorhandenes mit geänderten Werten.
#[derive(Debug, Clone, PartialEq)]
pub struct Profile {
    pub name: String,
    /// Kennung des vorhandenen und sein Name ohne Drucker, für andere Drucker.
    process: String,
    short: String,
    values: Value,
}

impl Profile {
    /// Das zugrunde liegende Profil auf diesem Drucker.
    fn process(&self, all: &[&'static Process]) -> Option<&'static Process> {
        let exact = all.iter().find(|p| p.id == self.process);
        let near = || all.iter().find(|p| p.short_name() == self.short);
        exact.or_else(near).copied()
    }
}

#[derive(Debug, Default)]
pub struct Shelf {
    pub filaments: Vec<Arc<Own>>,
    pub profiles: Vec<Profile>,
    /// Name des gewählten Druckprofils.
    active: Option<String>,
    /// Der Name, der gerade für ein Druckprofil eingegeben wird.
    pub naming: Option<String>,
    /// Das zuletzt entfernte Filament, falls es ein Versehen war.
    pub removed: Option<Arc<Own>>,
    /// Noch nicht auf der Platte.
    pub unsaved: bool,
}

impl Shelf {
    pub fn export(&self) -> Value {
        let profiles = self.profiles.iter().map(
            |p| json!({ "name": p.name, "profil": p.process, "kurz": p.short, "werte": p.values }),
        );
        json!({
            "filamente": self.filaments.iter().map(|f| f.export()).collect::<Vec<_>>(),
            "profile": profiles.collect::<Vec<_>>(),
        })
    }

    pub fn import(&mut self, v: &Value) {
        let list = |key: &str| v[key].as_array().into_iter().flatten();
        for own in list("filamente").filter_map(Own::import) {
            if self.filament(own.name()).is_none() {
                self.filaments.push(Arc::new(own));
            }
        }
        for p in list("profile") {
            let text = |key: &str| p[key].as_str().unwrap_or("").to_owned();
            let name = text("name");
            if !name.is_empty() && self.profile(&name).is_none() {
                self.profiles.push(Profile {
                    name,
                    process: text("profil"),
                    short: text("kurz"),
                    values: p["werte"].clone(),
                });
            }
        }
    }

    pub fn filament(&self, name: &str) -> Option<usize> {
        self.filaments.iter().position(|f| f.name() == name)
    }

    pub fn profile(&self, name: &str) -> Option<usize> {
        self.profiles.iter().position(|p| p.name == name)
    }

    /// Ein Name, den es noch nicht gibt.
    fn free_name(&self, wish: &str) -> String {
        let mut name = wish.to_owned();
        let mut n = 2;
        while self.filament(&name).is_some() {
            name = format!("{wish} {n}");
            n += 1;
        }
        name
    }
}

/// Druckprofile.
impl State {
    /// Die eigenen Druckprofile, die es für diesen Drucker gibt.
    pub fn own_profiles(&self) -> Vec<usize> {
        let all = compatible(self.printer);
        let list = self.shelf.profiles.iter().enumerate();
        list.filter(|(_, p)| p.process(&all).is_some())
            .map(|(i, _)| i)
            .collect()
    }

    /// Das gewählte eigene Druckprofil. Gehört es zu einem anderen, gilt es als abgewählt.
    pub fn own_profile(&self) -> Option<usize> {
        let i = self.shelf.profile(self.shelf.active.as_deref()?)?;
        let from = self.shelf.profiles[i].process(&compatible(self.printer))?;
        (from.id == self.process.id).then_some(i)
    }

    /// Die Werte des gewählten Profils ohne weitere Änderungen.
    fn untouched(&self) -> Settings {
        let mut s = Settings::new(self.process);
        if let Some(i) = self.own_profile() {
            s.import(&self.shelf.profiles[i].values);
        }
        s
    }

    /// Wie viele Werte seit der Wahl des Profils geändert wurden.
    pub fn changes(&self) -> usize {
        self.settings.differs(&self.untouched())
    }

    /// Wählt ein eigenes Druckprofil. Offene Änderungen lassen sich zurückholen.
    pub fn use_profile(&mut self, i: usize) {
        let all = compatible(self.printer);
        let Some(process) = self.shelf.profiles[i].process(&all) else {
            return;
        };
        self.leave(process, Some(self.shelf.profiles[i].name.clone()));
    }

    /// Wählt ein vorhandenes Druckprofil. Eigene Änderungen gehen mit, die Werte eines
    /// eigenen Profils nicht.
    pub fn pick_process(&mut self, process: &'static Process) {
        if self.own_profile().is_some() {
            self.leave(process, None);
        } else {
            self.shelf.active = None;
            self.set_process(process);
        }
    }

    fn leave(&mut self, process: &'static Process, to: Option<String>) {
        let mut old = (self.changes() > 0).then(|| self.settings.clone());
        if let Some(s) = &mut old {
            s.set_process(process);
        }
        self.set_process(process);
        self.shelf.active = to;
        self.settings = self.untouched();
        self.before_reset = old;
        self.changed();
    }

    /// Setzt auf das gewählte Profil zurück oder holt die Werte davor wieder.
    pub fn reset_or_bring_back(&mut self) {
        if self.changes() > 0 {
            self.before_reset = Some(self.settings.clone());
            self.settings = self.untouched();
        } else if let Some(old) = self.before_reset.take() {
            self.settings = old;
        }
        self.changed();
    }

    /// Vorschlag für den Namen: der des gewählten eigenen Profils.
    pub fn start_naming(&mut self) {
        let own = self.own_profile();
        let name = own.map(|i| self.shelf.profiles[i].name.clone());
        self.shelf.naming = Some(name.unwrap_or_default());
    }

    /// Sichert die jetzigen Werte unter dem eingegebenen Namen. Einen vorhandenen ersetzt das.
    pub fn save_profile(&mut self) {
        let Some(name) = self.shelf.naming.take() else {
            return;
        };
        let name = name.trim().to_owned();
        if name.is_empty() {
            return;
        }
        let p = Profile {
            name: name.clone(),
            process: self.process.id.clone(),
            short: self.process.short_name().to_owned(),
            values: self.settings.export(),
        };
        match self.shelf.profile(&name) {
            Some(i) => self.shelf.profiles[i] = p,
            None => self.shelf.profiles.push(p),
        }
        self.shelf.active = Some(name);
        self.shelf.unsaved = true;
        self.before_reset = None;
    }

    /// Entfernt ein Profil. Seine Werte bleiben eingestellt und lassen sich neu sichern.
    pub fn remove_profile(&mut self, i: usize) {
        let p = self.shelf.profiles.remove(i);
        self.shelf.active = None;
        self.shelf.unsaved = true;
        self.message = Some(format!(
            "„{}“ entfernt, die Werte bleiben eingestellt",
            p.name
        ));
    }

    pub fn export_profile(&self) -> Value {
        json!(self.own_profile().map(|i| &self.shelf.profiles[i].name))
    }

    pub fn import_profile(&mut self, v: &Value) {
        self.shelf.active = v.as_str().map(str::to_owned);
    }
}

/// Filamente.
impl State {
    pub fn pick_of(&self, slot: usize) -> Pick {
        let s = &self.slots[slot];
        let own = s.own.as_ref().and_then(|o| self.shelf.filament(o.name()));
        own.map_or(Pick::Stock(s.filament), Pick::Own)
    }

    pub fn filament(&self, p: Pick) -> &stralar_data::Filament {
        match p {
            Pick::Stock(i) => &FilamentLibrary::get().filaments[i],
            Pick::Own(i) => self.shelf.filaments[i].filament(),
        }
    }

    pub fn put_filament(&mut self, slot: usize, p: Pick) {
        let s = &mut self.slots[slot];
        (s.filament, s.own) = match p {
            Pick::Stock(i) => (i, None),
            Pick::Own(i) => {
                let own = &self.shelf.filaments[i];
                (own.base, Some(own.clone()))
            }
        };
        self.changed();
    }

    /// Legt eine eigene Kopie an und wählt sie zum Anpassen aus.
    pub fn copy_filament(&mut self, base: usize) {
        let f = &FilamentLibrary::get().filaments[base];
        let wish = match f.vendor.as_str() {
            "Generic" => format!("Mein {}", f.name),
            v => format!("Mein {v} {}", f.name),
        };
        let own = Own::new(base, self.shelf.free_name(&wish));
        self.shelf.filaments.push(Arc::new(own));
        self.shelf.unsaved = true;
        self.shelf.removed = None;
        self.candidate = Some(Pick::Own(self.shelf.filaments.len() - 1));
    }

    /// Ändert ein eigenes Filament, auch dort, wo es schon eingelegt ist.
    fn edit_filament(&mut self, i: usize, f: impl FnOnce(&mut Own)) {
        let old = self.shelf.filaments[i].clone();
        let mut own = Own::clone(&old);
        f(&mut own);
        let own = Arc::new(own);
        for s in self.slots.iter_mut().filter(|s| holds(s, &old)) {
            s.own = Some(own.clone());
        }
        self.shelf.filaments[i] = own;
        self.shelf.unsaved = true;
        self.changed();
    }

    pub fn tune(&mut self, i: usize, knob: &Knob, value: Option<f64>) {
        let (printer, plate) = (self.printer, self.plate);
        self.edit_filament(i, |f| f.set(knob, printer, plate, value));
    }

    /// Benennt um. Ein leerer oder schon vergebener Name gilt nicht.
    pub fn rename_filament(&mut self, i: usize, name: &str) {
        let name = name.trim();
        if !name.is_empty() && self.shelf.filament(name).is_none() {
            self.edit_filament(i, |f| f.rename(name.to_owned()));
        }
    }

    /// Entfernt ein eigenes Filament. Wo es eingelegt war, gilt wieder seine Vorlage.
    pub fn remove_filament(&mut self, i: usize) {
        let old = self.shelf.filaments.remove(i);
        for s in self.slots.iter_mut().filter(|s| holds(s, &old)) {
            s.own = None;
        }
        self.candidate = Some(Pick::Stock(old.base));
        self.shelf.removed = Some(old);
        self.shelf.unsaved = true;
        self.changed();
    }

    pub fn bring_filament_back(&mut self) {
        if let Some(own) = self.shelf.removed.take() {
            self.shelf.filaments.push(own);
            self.shelf.unsaved = true;
            self.candidate = Some(Pick::Own(self.shelf.filaments.len() - 1));
        }
    }
}

fn holds(s: &Slot, own: &Own) -> bool {
    s.own.as_ref().is_some_and(|o| o.name() == own.name())
}

#[cfg(test)]
mod tests {
    use super::*;
    use stralar_data::{KNOBS, Place};

    fn walls(s: &State) -> f64 {
        s.settings.number(Place::Process, "wallCount")
    }

    fn with_profile() -> State {
        let mut s = State::new();
        s.set(Place::Process, "wallCount", json!(6));
        s.shelf.naming = Some(" Stabil ".into());
        s.save_profile();
        s
    }

    #[test]
    fn an_own_profile_can_be_chosen_changed_and_left() {
        let mut s = with_profile();
        assert_eq!((s.own_profile(), s.changes()), (Some(0), 0));
        let stock = s.process;
        s.set(Place::Process, "infillDensity", json!(0.42));
        assert_eq!(s.changes(), 1);
        // Zurück geht es zum eigenen Profil, nicht zum mitgelieferten
        s.reset_or_bring_back();
        assert_eq!((walls(&s), s.changes()), (6.0, 0));
        s.reset_or_bring_back();
        assert_eq!(s.changes(), 1);
        s.pick_process(stock);
        assert_eq!((s.own_profile(), s.settings.changes()), (None, 0));
        // Die offene Änderung ist nicht verloren
        s.reset_or_bring_back();
        assert_eq!(s.settings.number(Place::Process, "infillDensity"), 0.42);
        s.use_profile(0);
        assert_eq!((walls(&s), s.own_profile(), s.changes()), (6.0, Some(0), 0));
        s.set(Place::Process, "wallCount", json!(5));
        s.start_naming();
        s.save_profile();
        assert_eq!((s.shelf.profiles.len(), s.changes()), (1, 0));
        s.remove_profile(0);
        assert_eq!((walls(&s), s.own_profile()), (5.0, None));
    }

    #[test]
    fn a_profile_follows_to_another_printer() {
        let mut s = with_profile();
        let all = stralar_data::printers();
        s.set_printer(all.iter().find(|p| p.id == "bbl-p1s-0.4").unwrap());
        assert_eq!((walls(&s), s.own_profile(), s.changes()), (6.0, Some(0), 0));
        s.set_printer(all.iter().find(|p| p.id == "bbl-x1-carbon-0.2").unwrap());
        assert_eq!((s.own_profile(), s.own_profiles().len()), (None, 0));
    }

    #[test]
    fn an_own_filament_reaches_the_places_and_survives_saving() {
        let mut s = State::new();
        let base = s.slots[0].filament;
        s.copy_filament(base);
        assert_eq!(s.shelf.filaments[0].name(), "Mein PLA");
        s.put_filament(0, Pick::Own(0));
        s.tune(0, &KNOBS[0], Some(207.0));
        s.rename_filament(0, "Orange");
        let heat = |s: &State| {
            let f = s.slots[0].filament();
            (f.name.clone(), KNOBS[0].of(f, s.printer, s.plate))
        };
        assert_eq!(heat(&s), ("Orange".into(), Some(207.0)));
        s.copy_filament(base);
        // Ein vergebener Name bleibt dem, der ihn hat
        s.rename_filament(1, "Orange");
        assert_eq!(s.shelf.filaments[1].name(), "Mein PLA");
        s.copy_filament(base);
        assert_eq!(s.shelf.filaments[2].name(), "Mein PLA 2");

        let mut t = State::new();
        t.shelf.import(&s.shelf.export());
        t.import(&s.export());
        assert_eq!(heat(&t), heat(&s));
        assert_eq!(
            (t.export(), t.shelf.export()),
            (s.export(), s.shelf.export())
        );
        t.remove_filament(0);
        assert_eq!(heat(&t).0, "PLA");
        t.bring_filament_back();
        assert_eq!(t.shelf.filaments[2].name(), "Orange");
        t.shelf
            .import(&json!({ "filamente": [5, {}], "profile": "x" }));
        assert_eq!(t.shelf.filaments.len(), 3);
    }
}
