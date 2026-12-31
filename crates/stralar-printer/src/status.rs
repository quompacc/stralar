//! Der Zustand des Druckers. Er schickt ihn einmal ganz und danach nur, was sich ändert.

use serde_json::{Map, Value};

/// So heißt das Licht im Druckraum beim Drucker.
pub(crate) const LAMP: &str = "chamber_light";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Activity {
    #[default]
    Unknown,
    Idle,
    /// Lädt, heizt oder misst vor dem Druck.
    Preparing,
    Printing,
    Paused,
    Finished,
    Failed,
}

/// Ein Filament, das eingelegt ist.
#[derive(Debug, Clone, PartialEq)]
pub struct Tray {
    /// So nennt der Drucker das Fach in Druckaufträgen.
    pub number: u16,
    /// „A1“ bis „D4“, „HT A“ oder „Außen“.
    pub place: String,
    /// Im Fach steckt nichts.
    pub empty: bool,
    /// Kürzel des Filaments, wie „GFL99“.
    pub code: String,
    /// Etwa „PLA“, leer bei unbekanntem Filament.
    pub material: String,
    /// Etwa „PLA Basic“, nur bei Spulen mit Kennung.
    pub name: Option<String>,
    pub color: Option<[u8; 3]>,
    /// Rest in Prozent. Kennt der Drucker nur bei Spulen mit Kennung.
    pub left: Option<u8>,
    /// Gerade in der Düse.
    pub loaded: bool,
}

/// Temperaturen in °C, jeweils gemessen und gewünscht.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Status {
    pub activity: Activity,
    pub job: Option<String>,
    pub percent: Option<u8>,
    pub minutes_left: Option<u32>,
    /// Aktuelle Schicht und alle.
    pub layer: Option<(u32, u32)>,
    pub nozzle: Option<(f64, f64)>,
    pub bed: Option<(f64, f64)>,
    pub chamber: Option<f64>,
    /// Durchmesser der Düsen in mm, wie am Drucker eingestellt.
    pub nozzles: Vec<f32>,
    pub trays: Vec<Tray>,
    /// Der Drucker meldet einen Fehler.
    pub trouble: bool,
    /// Was er dazu sagt.
    pub notice: Option<String>,
    /// Aufträge nimmt er nur von Programmen des Herstellers an, der Entwicklermodus ist aus.
    pub locked: bool,
    /// Ob eine Speicherkarte steckt, falls er es sagt.
    pub card: Option<bool>,
    /// Ob das Licht im Druckraum an ist, falls er eines meldet.
    pub light: Option<bool>,
}

impl Status {
    /// Bereit für einen neuen Auftrag. Unklares zählt als nein.
    pub fn is_free(&self) -> bool {
        matches!(
            self.activity,
            Activity::Idle | Activity::Finished | Activity::Failed
        )
    }
}

/// Fügt eine Teilmeldung in das bisher Bekannte ein.
pub fn merge(all: &mut Map<String, Value>, news: Map<String, Value>) {
    for (key, value) in news {
        match (all.get_mut(&key), value) {
            (Some(Value::Object(old)), Value::Object(new)) => merge(old, new),
            (Some(Value::Array(old)), Value::Array(new)) if key == "ams" || key == "tray" => {
                for item in new {
                    renew(old, item);
                }
            }
            (_, value) => {
                all.insert(key, value);
            }
        }
    }
}

/// Einheiten und Fächer kommen auch einzeln. Ein Fach, von dem nur die Nummer kommt, ist leer.
fn renew(list: &mut Vec<Value>, new: Value) {
    let Some(old) = list.iter_mut().find(|o| o["id"] == new["id"]) else {
        list.push(new);
        return;
    };
    match (old, new) {
        (Value::Object(old), Value::Object(new)) if new.len() > 1 => merge(old, new),
        (old, new) => *old = new,
    }
}

/// Zahlen kommen je nach Drucker auch als Text.
fn number(v: &Value) -> Option<f64> {
    let n = v.as_f64().or_else(|| v.as_str()?.trim().parse().ok());
    n.filter(|n| n.is_finite())
}

fn whole(v: &Value) -> Option<u32> {
    number(v)
        .filter(|n| (0.0..1e9).contains(n))
        .map(|n| n as u32)
}

fn words(v: &Value) -> Option<String> {
    let t = v.as_str()?.trim();
    (!t.is_empty()).then(|| t.to_owned())
}

/// Eine Liste von Ja und Nein, als Sechzehnerzahl verpackt.
fn bits(v: &Value) -> Option<u64> {
    u64::from_str_radix(v.as_str()?.trim_start_matches("0x"), 16).ok()
}

pub fn read(p: &Map<String, Value>) -> Status {
    let get = |key: &str| p.get(key).unwrap_or(&Value::Null);
    let pair = |now: &str, want: &str| {
        let now = number(get(now))?;
        Some((now, number(get(want)).unwrap_or(0.0)))
    };
    let stage = number(get("stg_cur")).unwrap_or(-1.0);
    let begun = number(get("layer_num")).is_some_and(|n| n > 0.0);
    let activity = match get("gcode_state").as_str().unwrap_or("") {
        "IDLE" => Activity::Idle,
        "PREPARE" | "SLICING" | "INIT" => Activity::Preparing,
        // Auch Heizen und Messen heißen schon RUNNING. 0 und die negativen sind der Druck selbst,
        // 255 steht für „nichts Besonderes“. Später im Druck ist es nur ein Materialwechsel
        "RUNNING" if stage > 0.0 && stage < 255.0 && !begun => Activity::Preparing,
        "RUNNING" => Activity::Printing,
        "PAUSE" => Activity::Paused,
        "FINISH" => Activity::Finished,
        "FAILED" => Activity::Failed,
        _ => Activity::Unknown,
    };
    Status {
        activity,
        job: words(get("subtask_name")),
        percent: whole(get("mc_percent")).map(|n| n.min(100) as u8),
        minutes_left: whole(get("mc_remaining_time")),
        layer: whole(get("layer_num")).zip(whole(get("total_layer_num")).filter(|n| *n > 0)),
        nozzle: pair("nozzle_temper", "nozzle_target_temper"),
        bed: pair("bed_temper", "bed_target_temper"),
        chamber: chamber(p),
        nozzles: nozzles(p),
        trays: trays(get("ams"), get("vt_tray")),
        trouble: number(get("print_error")).is_some_and(|n| n != 0.0),
        notice: None,
        locked: bits(get("fun")).is_some_and(|f| f & SIGNED != 0),
        card: get("sdcard").as_bool(),
        light: light(get("lights_report")),
    }
}

/// Neuere Programme der Drucker melden den Druckraum an anderer Stelle, gemessener und
/// gewünschter Wert stecken dort in einer Zahl.
fn chamber(p: &Map<String, Value>) -> Option<f64> {
    let new = p
        .get("device")
        .and_then(|d| whole(&d["ctc"]["info"]["temp"]));
    new.map(|n| f64::from(n & 0xffff))
        .or_else(|| number(p.get("chamber_temper")?))
}

/// Der X1 hat daneben noch eine Leuchte am Druckkopf, die zählt nicht.
fn light(all: &Value) -> Option<bool> {
    let lamp = all.as_array()?.iter().find(|l| l["node"] == LAMP)?;
    Some(lamp["mode"].as_str()? != "off")
}

/// Drucker mit mehreren Düsen zählen sie einzeln auf.
fn nozzles(p: &Map<String, Value>) -> Vec<f32> {
    let size = |v: &Value| number(v).filter(|n| *n > 0.0).map(|n| n as f32);
    let each = p.get("device").map(|d| &d["nozzle"]["info"]);
    let each: Vec<f32> = each
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|n| size(&n["diameter"]))
        .collect();
    if each.is_empty() {
        p.get("nozzle_diameter")
            .and_then(size)
            .into_iter()
            .collect()
    } else {
        each
    }
}

/// Dieses Bit sagt: Befehle müssen vom Hersteller unterschrieben sein.
const SIGNED: u64 = 1 << 29;
/// Nummer der Spule, die außen am Drucker hängt.
const OUTSIDE: u32 = 254;

fn trays(ams: &Value, outside: &Value) -> Vec<Tray> {
    let now = whole(&ams["tray_now"]);
    let units = bits(&ams["ams_exist_bits"]);
    let filled = bits(&ams["tray_exist_bits"]);
    // Ohne diese Angabe gilt, was in der Liste steht
    let there = |set: Option<u64>, n: u32| set.is_none_or(|s| n >= 64 || s >> n & 1 == 1);
    let mut out = Vec::new();
    for unit in ams["ams"].as_array().into_iter().flatten() {
        let Some(u) = whole(&unit["id"]) else {
            continue;
        };
        if !there(units, u) {
            continue;
        }
        for tray in unit["tray"].as_array().into_iter().flatten() {
            let Some(k) = whole(&tray["id"]).filter(|k| *k < 4) else {
                continue;
            };
            // Einheiten für ein einzelnes Filament zählen ab 128
            let (number, place) = match u {
                0..26 => (u * 4 + k, format!("{}{}", letter(u), k + 1)),
                128..154 => (u, format!("HT {}", letter(u - 128))),
                _ => continue,
            };
            let full = tray.as_object().is_some_and(|t| t.len() > 1) && there(filled, number);
            if full {
                out.push(tray_of(tray, number, place, now == Some(number)));
            } else {
                // Von der letzten Spule steht oft noch etwas darin
                out.push(Tray {
                    empty: true,
                    ..tray_of(&Value::Null, number, place, false)
                });
            }
        }
    }
    // Ohne Material ist außen nichts eingehängt
    if words(&outside["tray_type"]).is_some() {
        out.push(tray_of(
            outside,
            OUTSIDE,
            "Außen".into(),
            now == Some(OUTSIDE),
        ));
    }
    out
}

fn letter(n: u32) -> char {
    char::from(b'A' + n as u8)
}

fn tray_of(t: &Value, which: u32, place: String, loaded: bool) -> Tray {
    // Farbe und Deckkraft, je zwei Stellen. Ganz durchsichtig heißt: nicht angegeben
    let color = t["tray_color"].as_str().and_then(|c| {
        let n = u32::from_str_radix(c.get(..8)?, 16).ok()?;
        let [r, g, b, a] = n.to_be_bytes();
        (a > 0).then_some([r, g, b])
    });
    let name = words(&t["tray_sub_brands"]);
    Tray {
        number: which as u16,
        place,
        empty: false,
        code: words(&t["tray_info_idx"]).unwrap_or_default(),
        material: words(&t["tray_type"]).unwrap_or_default(),
        color,
        left: number(&t["remain"])
            .filter(|n| name.is_some() && (0.0..=100.0).contains(n))
            .map(|n| n as u8),
        name,
        loaded,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn after(news: &[Value]) -> Status {
        let mut all = Map::new();
        for n in news {
            merge(&mut all, n.as_object().unwrap().clone());
        }
        read(&all)
    }

    fn full() -> Value {
        json!({
            "gcode_state": "RUNNING", "stg_cur": 2, "mc_percent": 41, "mc_remaining_time": 95,
            "layer_num": 0, "total_layer_num": 150, "subtask_name": "Halter",
            "nozzle_temper": 219.8, "nozzle_target_temper": 220, "bed_temper": 55.0,
            "bed_target_temper": 55, "chamber_temper": 38, "nozzle_diameter": "0.4",
            "print_error": 0,
            "ams": {
                "tray_now": "1", "ams_exist_bits": "1", "tray_exist_bits": "b",
                "ams": [{ "id": "0", "tray": [
                    { "id": "0", "tray_type": "PLA", "tray_sub_brands": "PLA Basic", "tray_info_idx": "GFA00",
                      "tray_color": "FF6A13FF", "remain": 80 },
                    { "id": "1", "tray_type": "PETG", "tray_color": "000000FF", "remain": 0 },
                    { "id": "2" },
                    { "id": "3", "tray_color": "00000000" }
                ]}]
            },
            "vt_tray": { "id": "254", "tray_type": "" }
        })
    }

    #[test]
    fn a_full_report_is_understood() {
        let s = after(&[full()]);
        assert_eq!(s.activity, Activity::Preparing);
        assert_eq!((s.percent, s.minutes_left), (Some(41), Some(95)));
        assert_eq!((s.layer, &s.nozzles), (Some((0, 150)), &vec![0.4]));
        assert_eq!((s.nozzle, s.trouble), (Some((219.8, 220.0)), false));
        let places: Vec<_> = s.trays.iter().map(|t| t.place.as_str()).collect();
        assert_eq!(places, ["A1", "A2", "A3", "A4"]);
        assert!(s.trays[2].empty && !s.trays[3].empty);
        let numbers: Vec<_> = s.trays.iter().map(|t| t.number).collect();
        assert_eq!(numbers, [0, 1, 2, 3]);
        assert!(!s.is_free() && !s.locked && s.card.is_none());
        assert_eq!(s.trays[0].code, "GFA00");
        assert_eq!(s.trays[0].color, Some([255, 106, 19]));
        assert_eq!((s.trays[0].left, s.trays[1].left), (Some(80), None));
        assert_eq!((s.trays[1].loaded, s.trays[0].loaded), (true, false));
        assert_eq!((s.trays[3].material.as_str(), s.trays[3].color), ("", None));
    }

    #[test]
    fn later_reports_change_only_what_they_name() {
        let s = after(&[
            full(),
            json!({ "layer_num": 1, "mc_percent": "42" }),
            json!({ "ams": { "tray_exist_bits": "a", "ams": [
                { "id": "0", "tray": [{ "id": "0" }, { "id": "1", "tray_color": "FFFFFFFF" }] }] } }),
            json!({ "device": { "ctc": { "info": { "temp": 28 + (45 << 16) } } } }),
        ]);
        assert_eq!((s.activity, s.percent), (Activity::Printing, Some(42)));
        assert_eq!(s.job.as_deref(), Some("Halter"));
        let empty: Vec<_> = s.trays.iter().map(|t| t.empty).collect();
        assert_eq!(empty, [true, false, true, false]);
        assert_eq!((s.trays[0].material.as_str(), s.trays[0].color), ("", None));
        assert_eq!(
            (s.trays[1].material.as_str(), s.trays[1].color),
            ("PETG", Some([255; 3]))
        );
        assert_eq!(s.chamber, Some(28.0));
    }

    #[test]
    fn the_light_is_that_of_the_chamber() {
        let lamps = |mode: &str| {
            json!({ "lights_report": [
                { "node": "work_light", "mode": "flashing" }, { "node": LAMP, "mode": mode }] })
        };
        assert_eq!(after(&[full()]).light, None);
        assert_eq!(after(&[full(), lamps("on")]).light, Some(true));
        assert_eq!(after(&[lamps("on"), lamps("off")]).light, Some(false));
        let odd = json!({ "lights_report": [3, { "node": LAMP }] });
        assert_eq!(after(&[odd]).light, None);
    }

    #[test]
    fn a_locked_printer_is_noticed() {
        // Der erste Wert stammt von einem X1 Carbon im Entwicklermodus
        for (fun, locked) in [
            ("20011830F9CFF", false),
            ("20011A30F9CFF", true),
            ("x", false),
        ] {
            let s = after(&[
                full(),
                json!({ "fun": fun, "sdcard": true, "gcode_state": "FINISH",
                "vt_tray": { "id": "254", "tray_type": "PETG" } }),
            ]);
            assert_eq!((s.locked, s.card, s.is_free()), (locked, Some(true), true));
            assert_eq!(s.trays[4].number, 254);
        }
    }

    #[test]
    fn two_nozzles_and_strange_reports() {
        let s = after(&[
            json!({ "nozzle_diameter": "0.4", "device": { "nozzle": { "info": [
            { "id": 0, "diameter": 0.4 }, { "id": 1, "diameter": 0.6 }] } } }),
        ]);
        assert_eq!(s.nozzles, [0.4, 0.6]);
        let odd = json!({ "ams": { "ams": [{ "id": 900, "tray": [{ "id": 77, "x": 1 }] }, 5, null],
            "tray_exist_bits": "zz" }, "vt_tray": [], "mc_percent": -5, "layer_num": 1e300,
            "nozzle_diameter": "äöü", "gcode_state": 7 });
        assert_eq!(after(&[odd.clone(), odd]), Status::default());
        assert_eq!(after(&[]), Status::default());
    }
}
