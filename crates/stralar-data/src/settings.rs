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

/// Eine einzelne Einstellung.
pub fn field(place: Place, key: &str) -> Option<&'static Field> {
    fields().find(|f| f.id() == (place, key))
}

impl Field {
    pub fn id(&self) -> (Place, &str) {
        (self.place, &self.key)
    }

    /// Eine Zahl so, wie sie im Feld steht.
    pub fn show(&self, value: f64) -> String {
        show_number(value, self.factor, self.integer)
    }

    /// Eine Eingabe, in die erlaubten Grenzen gebracht. `None` bei Unsinn.
    pub fn read(&self, text: &str) -> Option<Value> {
        Some(self.number(read_number(text)? / self.factor))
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

/// Eine Zahl für ein Eingabefeld, mit Komma und ohne überflüssige Nullen.
pub(crate) fn show_number(value: f64, factor: f64, integer: bool) -> String {
    let v = value * factor;
    let text = if integer {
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

/// Liest eine getippte Zahl mit Punkt oder Komma.
pub(crate) fn read_number(text: &str) -> Option<f64> {
    let v: f64 = text.trim().replace(',', ".").parse().ok()?;
    v.is_finite().then_some(v)
}

/// Dichte Schichten unter dem Teil.
const ROOF: &str = "interfaceTopLayers";
/// So viele kommen dazu, wenn die obersten aus einem eigenen Material sind. Ohne sie läge es auf
/// einer einzigen Schicht, die zwischen den Ästen durchhängt, und das Teil darüber wird wellig.
const ROOF_MORE: f64 = 2.0;

/// Die Werte eines Drucks: Grundwert, darüber das Druckprofil, darüber die
/// eigenen Änderungen.
#[derive(Debug, Clone, Default)]
pub struct Settings {
    base: HashMap<(Place, String), Value>,
    /// Grundwert für [`ROOF`], solange die Trennschicht kein eigenes Material hat.
    roof: f64,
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
        let roof = self.base.get(&(Place::Support, ROOF.to_owned()));
        self.roof = roof.and_then(Value::as_f64).unwrap_or(0.0);
        self.follow();
        let base = &self.base;
        self.changed
            .retain(|k, v| base.get(k).is_none_or(|b| !same(b, v)));
    }

    /// Passt Grundwerte an, die von anderen Einstellungen abhängen.
    fn follow(&mut self) {
        let own = self.number(Place::Process, "supportInterfaceFilament") > 0.0;
        // Ohne „Wechsel sparen“ wäre auch das Dazugekommene aus dem anderen Material
        let saves = self.get(Place::Process, "toolBatching") != "disabled";
        let more = own && saves && self.roof > 0.0;
        let roof = self.roof + if more { ROOF_MORE } else { 0.0 };
        let roof = json!(roof as i64);
        self.base.insert((Place::Support, ROOF.to_owned()), roof);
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
        self.follow();
    }

    pub fn is_changed(&self, place: Place, key: &str) -> bool {
        self.changed.contains_key(&(place, key.to_owned()))
    }

    pub fn reset(&mut self, place: Place, key: &str) {
        self.changed.remove(&(place, key.to_owned()));
        self.follow();
    }

    pub fn reset_all(&mut self) {
        self.changed.clear();
        self.follow();
    }

    pub fn changes(&self) -> usize {
        self.changed.len()
    }

    /// Bei wie vielen Einstellungen etwas anderes gilt.
    pub fn differs(&self, other: &Settings) -> usize {
        let mut keys: Vec<_> = self.base.keys().chain(self.changed.keys()).collect();
        keys.extend(other.base.keys().chain(other.changed.keys()));
        keys.sort_unstable_by_key(|k| (k.0 == Place::Support, &k.1));
        keys.dedup();
        keys.iter()
            .filter(|k| !same(self.get(k.0, &k.1), other.get(k.0, &k.1)))
            .count()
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
        // Zweimal, weil manche Grundwerte von Einstellungen abhängen, die erst später kommen
        for f in fields().chain(fields()) {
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
        assert_eq!(fields().count(), 144);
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

    #[test]
    fn a_foreign_interface_lies_on_more_layers() {
        let mut s = Settings::new(&processes()[0]);
        let roof = |s: &Settings| s.number(Place::Support, ROOF);
        let plain = roof(&s);
        s.set(Place::Process, "supportInterfaceFilament", json!(2));
        assert_eq!(roof(&s), plain + ROOF_MORE);
        assert!(!s.is_changed(Place::Support, ROOF));
        // Der eigene Wert gilt, auch wenn er sonst der Grundwert wäre, und kommt so wieder
        s.set(Place::Support, ROOF, json!(plain));
        let mut t = Settings::new(&processes()[0]);
        t.import(&s.export());
        assert_eq!(roof(&t), plain);
        t.reset(Place::Support, ROOF);
        assert_eq!(roof(&t), plain + ROOF_MORE);
        t.set(Place::Process, "toolBatching", json!("disabled"));
        assert_eq!(roof(&t), plain);
        t.reset_all();
        assert_eq!(roof(&t), plain);
    }
}
