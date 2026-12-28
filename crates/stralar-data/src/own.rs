//! Eigene Filamente: eine Vorlage aus der Datenbank mit angepassten Werten.
//!
//! Gemerkt werden nur die Abweichungen, und zwar je Drucker samt Düse. Was an einer 0,4er Düse
//! gemessen ist, wäre an einer 0,2er falsch.

use crate::filament::{Filament, FilamentLibrary, Plate, Variant};
use crate::printer::Printer;
use crate::settings::{read_number, show_number};
use serde_json::{Value, json};
use std::collections::BTreeMap;

/// Ein Wert, den man anpassen kann.
pub struct Knob {
    pub key: &'static str,
    pub name: &'static str,
    pub unit: &'static str,
    /// Mal so viel wird er angezeigt.
    factor: f64,
    min: f64,
    max: f64,
    /// Gilt nur für eine Druckplatte.
    bed: bool,
    read: fn(&Variant, &Printer, Plate) -> Option<f64>,
    write: fn(&mut Variant, Plate, f64),
}

impl Knob {
    pub fn show(&self, v: f64) -> String {
        show_number(v, self.factor, false)
    }

    /// Eine Eingabe, in die erlaubten Grenzen gebracht. `None` bei Unsinn.
    pub fn read(&self, text: &str) -> Option<f64> {
        let v = read_number(text)? / self.factor;
        Some(self.limit(v))
    }

    fn limit(&self, v: f64) -> f64 {
        (v.clamp(self.min, self.max) * 1e6).round() / 1e6
    }

    /// Der Wert eines Filaments auf diesem Drucker. `None`, wenn es ihn dort nicht gibt.
    pub fn of(&self, f: &Filament, printer: &Printer, plate: Plate) -> Option<f64> {
        (self.read)(f.for_printer(&printer.id)?, printer, plate)
    }

    fn mark(&self, plate: Plate) -> String {
        match self.bed {
            true => format!("{}:{}", self.key, plate.id()),
            false => self.key.to_owned(),
        }
    }
}

/// Alles, was sich anpassen lässt, in der Reihenfolge der Anzeige.
pub static KNOBS: [Knob; 10] = [
    Knob {
        key: "duese",
        name: "Düse",
        unit: "°C",
        factor: 1.0,
        min: 150.0,
        max: 320.0,
        bed: false,
        read: |v, _, _| Some(v.nozzle_temperature),
        write: |v, _, t| v.nozzle_temperature = t,
    },
    Knob {
        key: "dueseErste",
        name: "Düse, erste Schicht",
        unit: "°C",
        factor: 1.0,
        min: 150.0,
        max: 320.0,
        bed: false,
        read: |v, _, _| Some(v.nozzle_temperature_initial_layer),
        write: |v, _, t| v.nozzle_temperature_initial_layer = t,
    },
    Knob {
        key: "bett",
        name: "Bett",
        unit: "°C",
        factor: 1.0,
        min: 20.0,
        max: 120.0,
        bed: true,
        read: |v, _, plate| v.bed(plate).map(|b| b.1),
        write: |v, plate, t| v.set_bed(plate, None, Some(t)),
    },
    Knob {
        key: "bettErste",
        name: "Bett, erste Schicht",
        unit: "°C",
        factor: 1.0,
        min: 20.0,
        max: 120.0,
        bed: true,
        read: |v, _, plate| v.bed(plate).map(|b| b.0),
        write: |v, plate, t| v.set_bed(plate, Some(t), None),
    },
    Knob {
        key: "groessterFluss",
        name: "Größter Fluss",
        unit: "mm³/s",
        factor: 1.0,
        min: 0.5,
        max: 60.0,
        bed: false,
        read: |v, _, _| Some(v.max_volumetric_speed),
        write: |v, _, n| v.max_volumetric_speed = n,
    },
    Knob {
        key: "fluss",
        name: "Fluss",
        unit: "%",
        factor: 100.0,
        min: 0.4,
        max: 1.6,
        bed: false,
        read: |v, _, _| Some(v.flow_ratio),
        write: |v, _, n| v.flow_ratio = n,
    },
    Knob {
        key: "luefterVon",
        name: "Lüfter mindestens",
        unit: "%",
        factor: 100.0,
        min: 0.0,
        max: 1.0,
        bed: false,
        read: |v, _, _| Some(v.fan_min_speed.unwrap_or(0.0)),
        write: |v, _, n| v.fan_min_speed = Some(n),
    },
    Knob {
        key: "luefterBis",
        name: "Lüfter höchstens",
        unit: "%",
        factor: 100.0,
        min: 0.0,
        max: 1.0,
        bed: false,
        read: |v, _, _| Some(v.fan_max_speed.unwrap_or(1.0)),
        write: |v, _, n| v.fan_max_speed = Some(n),
    },
    Knob {
        key: "rueckzug",
        name: "Rückzug",
        unit: "mm",
        factor: 1.0,
        min: 0.0,
        max: 8.0,
        bed: false,
        read: |v, p, _| Some(v.retraction.unwrap_or(p.motion.retraction)),
        write: |v, _, n| v.retraction = Some(n),
    },
    Knob {
        key: "preis",
        name: "Preis je kg",
        unit: "€",
        factor: 1.0,
        min: 0.0,
        max: 2000.0,
        bed: false,
        read: |v, _, _| Some(v.price.unwrap_or(0.0)),
        write: |v, _, n| v.price = Some(n),
    },
];

/// Angepasste Werte je Drucker.
type Tuned = BTreeMap<String, BTreeMap<String, f64>>;

#[derive(Debug, Clone)]
pub struct Own {
    /// Stelle der Vorlage in der Datenbank.
    pub base: usize,
    tuned: Tuned,
    filament: Filament,
}

impl PartialEq for Own {
    fn eq(&self, o: &Self) -> bool {
        (self.base, &self.tuned, &self.filament.name) == (o.base, &o.tuned, &o.filament.name)
    }
}

impl Own {
    pub fn new(base: usize, name: String) -> Self {
        let mut filament = FilamentLibrary::get().filaments[base].clone();
        filament.name = name;
        // Der Drucker kennt nur die Vorlage
        filament.code = None;
        Self {
            base,
            tuned: Tuned::new(),
            filament,
        }
    }

    pub fn template(&self) -> &'static Filament {
        &FilamentLibrary::get().filaments[self.base]
    }

    /// Das Filament mit allen Anpassungen.
    pub fn filament(&self) -> &Filament {
        &self.filament
    }

    pub fn name(&self) -> &str {
        &self.filament.name
    }

    pub fn rename(&mut self, name: String) {
        self.filament.name = name;
    }

    pub fn is_tuned(&self, knob: &Knob, printer: &Printer, plate: Plate) -> bool {
        let own = self.tuned.get(&printer.id);
        own.is_some_and(|t| t.contains_key(&knob.mark(plate)))
    }

    /// Setzt einen Wert. `None` nimmt wieder den der Vorlage.
    pub fn set(&mut self, knob: &Knob, printer: &Printer, plate: Plate, value: Option<f64>) {
        let old = knob.of(self.template(), printer, plate);
        let value = value.map(|v| knob.limit(v));
        let own = self.tuned.entry(printer.id.clone()).or_default();
        match value.filter(|v| old.is_none_or(|o| (o - v).abs() > 1e-6)) {
            Some(v) => own.insert(knob.mark(plate), v),
            None => own.remove(&knob.mark(plate)),
        };
        if own.is_empty() {
            self.tuned.remove(&printer.id);
        }
        self.build();
    }

    /// Je angepasstem Drucker eine eigene Variante, vor denen der Vorlage.
    fn build(&mut self) {
        let from = self.template();
        let mut variants = Vec::new();
        for (printer, values) in &self.tuned {
            let Some(v) = from.for_printer(printer) else {
                continue;
            };
            let mut v = v.clone();
            v.printers = vec![printer.clone()];
            for knob in &KNOBS {
                for plate in Plate::ALL {
                    if let Some(n) = values.get(&knob.mark(plate)) {
                        (knob.write)(&mut v, plate, *n);
                    }
                }
            }
            // Beim Spülen wird so heiß geheizt, das darf nicht kälter sein als der Druck
            let hot = v.nozzle_temperature.max(v.nozzle_temperature_initial_layer);
            v.hottest = v.hottest.map(|h| h.max(hot));
            // Widersprechen sich die Lüfter, gilt der angepasste, bei beiden der obere
            if let (Some(low), Some(high)) = (v.fan_min_speed, v.fan_max_speed)
                && low > high
            {
                match values.contains_key("luefterBis") {
                    true => v.fan_min_speed = Some(high),
                    false => v.fan_max_speed = Some(low),
                }
            }
            variants.push(v);
        }
        variants.extend(from.variants.iter().cloned());
        self.filament.variants = variants;
    }

    pub fn export(&self) -> Value {
        let from = self.template();
        json!({ "name": self.name(), "hersteller": from.vendor, "vorlage": from.name,
            "werte": self.tuned })
    }

    /// Nimmt nur bekannte Werte in ihren Grenzen an. `None`, wenn die Vorlage fehlt.
    pub fn import(v: &Value) -> Option<Self> {
        let text = |key: &str| v[key].as_str();
        let base = FilamentLibrary::get().find(text("hersteller")?, text("vorlage")?)?;
        let name = text("name").filter(|n| !n.trim().is_empty())?;
        let mut own = Self::new(base, name.to_owned());
        for (printer, values) in v["werte"].as_object().into_iter().flatten() {
            let mut good = BTreeMap::new();
            for knob in &KNOBS {
                for mark in Plate::ALL.map(|p| knob.mark(p)) {
                    if let Some(n) = values[&mark].as_f64() {
                        good.insert(mark, knob.limit(n));
                    }
                }
            }
            if !good.is_empty() {
                own.tuned.insert(printer.clone(), good);
            }
        }
        own.build();
        Some(own)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::printers;

    fn printer(id: &str) -> &'static Printer {
        printers().iter().find(|p| p.id == id).unwrap()
    }

    fn pla() -> Own {
        let base = FilamentLibrary::get().find("Generic", "PLA").unwrap();
        Own::new(base, "Mein PLA".into())
    }

    #[test]
    fn every_value_arrives_and_can_be_taken_back() {
        let x1 = printer("bbl-x1-carbon-0.4");
        let plate = Plate::Textured;
        for knob in &KNOBS {
            let mut own = pla();
            let old = knob.of(own.filament(), x1, plate).unwrap();
            // Bei den Lüftern ist die obere Grenze oft schon der Grundwert
            let new = knob.limit(if old * 1.1 > knob.max {
                old * 0.9
            } else {
                old * 1.1 + 0.1
            });
            own.set(knob, x1, plate, Some(new));
            let now = |o: &Own| knob.of(o.filament(), x1, plate);
            assert_eq!(now(&own), Some(new), "{}", knob.name);
            assert!(own.is_tuned(knob, x1, plate));
            let back = Own::import(&own.export()).unwrap();
            assert!(back == own && now(&back) == Some(new), "{}", knob.name);
            own.set(knob, x1, plate, None);
            assert_eq!(now(&own), Some(old));
            assert!(own == pla());
        }
    }

    #[test]
    fn other_printers_and_plates_keep_their_values() {
        let [wide, fine] = ["bbl-x1-carbon-0.4", "bbl-x1-carbon-0.2"].map(printer);
        let mut own = pla();
        own.set(&KNOBS[2], wide, Plate::Textured, Some(70.0));
        own.set(&KNOBS[4], wide, Plate::Textured, Some(25.0));
        let base = own.template();
        for knob in [&KNOBS[2], &KNOBS[4]] {
            let [a, b] = [own.filament(), base].map(|f| knob.of(f, fine, Plate::Textured));
            assert_eq!(a, b);
        }
        let hot = |f: &Filament| KNOBS[2].of(f, wide, Plate::Hot);
        assert_eq!(hot(own.filament()), hot(base));
    }

    #[test]
    fn nonsense_is_kept_out() {
        let x1 = printer("bbl-x1-carbon-0.4");
        assert_eq!(KNOBS[0].read("900"), Some(320.0));
        assert_eq!(KNOBS[5].read("97,5"), Some(0.975));
        assert!(KNOBS[0].read("heiß").is_none());
        let mut saved = pla().export();
        saved["werte"] = json!({ (x1.id.as_str()): { "duese": 5000, "quatsch": 1 } });
        let own = Own::import(&saved).unwrap();
        assert_eq!(KNOBS[0].of(own.filament(), x1, Plate::Hot), Some(320.0));
        saved["vorlage"] = json!("gibt es nicht");
        assert!(Own::import(&saved).is_none());
    }
}
