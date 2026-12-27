use crate::printer::Process;
use serde::Deserialize;
use serde_json::{Map, Value, json};
use std::collections::HashMap;
use std::sync::LazyLock;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Place {
    Process,
    Support,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
pub enum Kind {
    #[serde(rename = "zahl")]
    Number,
    #[serde(rename = "schalter")]
    Switch,
    #[serde(rename = "auswahl")]
    Choice,
    #[serde(rename = "filament")]
    Filament,
}

/// Eine Einstellung, so wie der Kern sie kennt.
#[derive(Debug, Clone, Deserialize)]
pub struct Field {
    #[serde(rename = "ort")]
    pub place: Place,
    pub key: String,
    pub name: String,
    #[serde(rename = "art")]
    pub kind: Kind,
    #[serde(rename = "standard")]
    pub default: Value,
    pub min: Option<f64>,
    pub max: Option<f64>,
    #[serde(rename = "schritt")]
    pub step: Option<f64>,
    #[serde(rename = "einheit", default)]
    pub unit: String,
    #[serde(rename = "faktor", default = "one")]
    pub factor: f64,
    #[serde(rename = "ganz", default)]
    pub integer: bool,
    #[serde(rename = "optionen", default)]
    pub options: Vec<(String, String)>,
}

fn one() -> f64 {
    1.0
}

#[derive(Debug, Clone, Deserialize)]
pub struct Group {
    pub name: String,
    #[serde(rename = "felder")]
    pub fields: Vec<Field>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct Tab {
    pub name: String,
    #[serde(rename = "gruppen")]
    pub groups: Vec<Group>,
}

/// Die Reiter der Profi-Ansicht.
pub fn tabs() -> &'static [Tab] {
    static ALL: LazyLock<Vec<Tab>> = LazyLock::new(|| {
        serde_json::from_str(include_str!("../../../data/einstellungen.json"))
            .expect("einstellungen.json is checked by tests")
    });
    &ALL
}

fn fields() -> impl Iterator<Item = &'static Field> {
    tabs()
        .iter()
        .flat_map(|t| &t.groups)
        .flat_map(|g| &g.fields)
}

impl Field {
    pub fn id(&self) -> (Place, &str) {
        (self.place, &self.key)
    }

    /// Eine Zahl so, wie sie im Feld steht.
    pub fn show(&self, value: f64) -> String {
        let v = value * self.factor;
        let text = if self.integer {
            format!("{v:.0}")
        } else {
            format!("{v:.3}")
        };
        let text = if text.contains('.') {
            text.trim_end_matches('0').trim_end_matches('.').to_owned()
        } else {
            text
        };
        text.replace('.', ",")
    }

    /// Eine Eingabe, in die erlaubten Grenzen gebracht. `None` bei Unsinn.
    pub fn read(&self, text: &str) -> Option<Value> {
        let v: f64 = text.trim().replace(',', ".").parse().ok()?;
        if !v.is_finite() {
            return None;
        }
        Some(self.number(v / self.factor))
    }

    pub fn number(&self, v: f64) -> Value {
        let v = v
            .max(self.min.unwrap_or(f64::MIN))
            .min(self.max.unwrap_or(f64::MAX));
        let v = (v * 1e6).round() / 1e6;
        if self.integer {
            json!(v.round() as i64)
        } else {
            json!(v)
        }
    }
}

/// Die Werte eines Drucks: Grundwert, darüber das Druckprofil, darüber die
/// eigenen Änderungen.
#[derive(Debug, Clone, Default)]
pub struct Settings {
    base: HashMap<(Place, String), Value>,
    changed: HashMap<(Place, String), Value>,
}

impl Settings {
    pub fn new(process: &Process) -> Self {
        let mut s = Self::default();
        s.set_process(process);
        s
    }

    /// Wechselt das Druckprofil. Eigene Änderungen bleiben.
    pub fn set_process(&mut self, process: &Process) {
        self.base = fields()
            .map(|f| ((f.place, f.key.clone()), f.default.clone()))
            .collect();
        for (key, value) in &process.values {
            // Drucker- und Namensfelder des Profils gehören nicht hierher
            if value.is_number() || value.is_boolean() || value.is_string() {
                self.base
                    .insert((Place::Process, key.clone()), value.clone());
            }
        }
        let support = process.values.get("support").and_then(Value::as_object);
        for (key, value) in support.into_iter().flatten() {
            self.base
                .insert((Place::Support, key.clone()), value.clone());
        }
        let base = &self.base;
        self.changed
            .retain(|k, v| base.get(k).is_none_or(|b| !same(b, v)));
    }

    pub fn get(&self, place: Place, key: &str) -> &Value {
        let k = (place, key.to_owned());
        self.changed
            .get(&k)
            .or_else(|| self.base.get(&k))
            .unwrap_or(&Value::Null)
    }

    pub fn number(&self, place: Place, key: &str) -> f64 {
        self.get(place, key).as_f64().unwrap_or(0.0)
    }

    pub fn is_on(&self, place: Place, key: &str) -> bool {
        self.get(place, key).as_bool().unwrap_or(false)
    }

    pub fn set(&mut self, place: Place, key: &str, value: Value) {
        let k = (place, key.to_owned());
        if self.base.get(&k).is_some_and(|b| same(b, &value)) {
            self.changed.remove(&k);
        } else {
            self.changed.insert(k, value);
        }
    }

    pub fn is_changed(&self, place: Place, key: &str) -> bool {
        self.changed.contains_key(&(place, key.to_owned()))
    }

    pub fn reset(&mut self, place: Place, key: &str) {
        self.changed.remove(&(place, key.to_owned()));
    }

    pub fn reset_all(&mut self) {
        self.changed.clear();
    }

    pub fn changes(&self) -> usize {
        self.changed.len()
    }

    /// Eigene Änderungen, zum Sichern.
    pub fn export(&self) -> Value {
        let mut out = Map::new();
        for ((place, key), value) in &self.changed {
            let part = if *place == Place::Process {
                "process"
            } else {
                "support"
            };
            out.entry(part).or_insert_with(|| json!({}))[key] = value.clone();
        }
        Value::Object(out)
    }

    /// Nimmt nur an, was es als Einstellung gibt.
    pub fn import(&mut self, saved: &Value) {
        for f in fields() {
            let part = if f.place == Place::Process {
                "process"
            } else {
                "support"
            };
            let Some(v) = saved.get(part).and_then(|p| p.get(&f.key)) else {
                continue;
            };
            let good = match f.kind {
                Kind::Number => v.as_f64().map(|n| f.number(n)),
                Kind::Switch => v.is_boolean().then(|| v.clone()),
                Kind::Choice => v
                    .as_str()
                    .filter(|s| f.options.iter().any(|(id, _)| id == s))
                    .map(|s| json!(s)),
                Kind::Filament => v.as_u64().filter(|n| *n <= 16).map(|n| json!(n)),
            };
            if let Some(good) = good {
                self.set(f.place, &f.key, good);
            }
        }
    }

    /// Alle Werte eines Teils, wie der Kern sie bekommt.
    pub fn all(&self, place: Place) -> Map<String, Value> {
        let mut out = Map::new();
        for (k, v) in self.base.iter().chain(&self.changed) {
            if k.0 == place {
                out.insert(k.1.clone(), v.clone());
            }
        }
        out
    }
}

fn same(a: &Value, b: &Value) -> bool {
    match (a.as_f64(), b.as_f64()) {
        (Some(a), Some(b)) => (a - b).abs() < 1e-6,
        _ => a == b,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::processes;

    #[test]
    fn every_field_is_usable() {
        assert_eq!(fields().count(), 151);
        for f in fields() {
            match f.kind {
                Kind::Number => assert!(f.default.is_number() && f.min.is_some(), "{}", f.key),
                Kind::Switch => assert!(f.default.is_boolean(), "{}", f.key),
                Kind::Choice => {
                    let d = f.default.as_str().unwrap();
                    assert!(f.options.iter().any(|(id, _)| id == d), "{}", f.key);
                }
                Kind::Filament => {}
            }
        }
    }

    #[test]
    fn a_change_wins_over_the_profile_and_can_be_taken_back() {
        let mut s = Settings::new(&processes()[0]);
        let old = s.number(Place::Process, "wallCount");
        s.set(Place::Process, "wallCount", json!(6));
        assert_eq!(s.number(Place::Process, "wallCount"), 6.0);
        assert_eq!(s.changes(), 1);
        s.set(Place::Process, "wallCount", json!(old));
        assert_eq!(s.changes(), 0);
    }

    #[test]
    fn a_typed_value_stays_within_its_limits() {
        let f = fields().find(|f| f.key == "infillDensity").unwrap();
        assert_eq!(f.read("35").unwrap(), json!(0.35));
        assert_eq!(f.read("900").unwrap(), json!(1.0));
        assert_eq!(f.show(0.35), "35");
        assert!(f.read("abc").is_none());
        let h = fields().find(|f| f.key == "layerHeight").unwrap();
        assert_eq!(h.read("0,16").unwrap(), json!(0.16));
    }

    #[test]
    fn saved_changes_come_back_and_unknown_ones_do_not() {
        let mut s = Settings::new(&processes()[0]);
        s.import(&json!({"process": {"wallCount": 5, "gibtEsNicht": 1}, "support": {"type": "quatsch", "enabled": true}}));
        assert_eq!(s.changes(), 2);
        let mut t = Settings::new(&processes()[0]);
        t.import(&s.export());
        assert_eq!(t.number(Place::Process, "wallCount"), 5.0);
        assert!(t.is_on(Place::Support, "enabled"));
    }
}
