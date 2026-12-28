//! Der Materialwechsel: wie viel gespült wird und was der Drucker dafür bekommt.

use crate::Job;
use crate::values::variant;
use stralar_data::{Place::Process, Printer};
use stralar_gcode::{Value, Values, fill_in};

/// Ein Wechsel mitten im Druck.
#[derive(Debug, Clone, Copy)]
pub struct Change {
    pub from: usize,
    pub to: usize,
    /// Der wievielte im Druck, ab 1.
    pub count: usize,
    pub layer: usize,
    pub z: f64,
    /// Dort geht es danach weiter.
    pub next: [f64; 2],
}

/// So hoch steht die Düse nach dem Wechsel über der Schicht. Steht so in den Abläufen.
pub const LIFT: f64 = 3.0;

/// Mehr als vier Portionen kennen die Abläufe nicht.
const PORTIONS: usize = 4;
/// Größte Portion in mm³. Danach schüttelt der Drucker den Abfall ab.
const PORTION: f64 = 135.0;
/// Weniger Farbe als dieser Anteil sieht man nicht.
const VISIBLE: f64 = 0.01;
/// Eine dunkle Farbe überdeckt Reste einer hellen, so viel zählt der Unterschied dann noch.
const COVERED: f64 = 0.05;
/// Reste eines fremden Materials schwächen, auch wenn sie dieselbe Farbe haben.
const FOREIGN: f64 = 0.05;
const MOST: f64 = 800.0;
/// Querschnitt des Filaments, wie ihn die Abläufe annehmen, in mm².
const AREA: f64 = 2.4053;

/// Menge in mm³, bis vom alten Material nichts mehr zu sehen ist.
///
/// Das Neue verdünnt das Alte in der Düse, der Rest nimmt also mit jeder Füllung um
/// denselben Anteil ab. Helles nach Dunklem braucht deshalb viel, umgekehrt wenig.
pub fn flush(job: &Job, from: usize, to: usize) -> f64 {
    let (a, b) = (&job.slots[from], &job.slots[to]);
    let share = |k: usize| (f64::from(b.color[k]) - f64::from(a.color[k])) / 255.0;
    let seen = |d: f64| if d > 0.0 { d } else { -d * COVERED };
    let mut rest = (0..3).map(|k| seen(share(k))).fold(0.0, f64::max);
    if a.filament().material != b.filament().material {
        rest = rest.max(FOREIGN);
    }
    let nozzle = job.printer.exchange.nozzle_volume;
    let volume = nozzle * (1.0 + (1.0 + rest / VISIBLE).ln());
    volume.min(MOST) * job.settings.number(Process, "flushMultiplier").max(0.0)
}

/// Dieselbe Menge als Länge Filament in mm.
pub fn flush_length(job: &Job, from: usize, to: usize) -> f64 {
    flush(job, from, to) / AREA
}

/// Ob der Drucker selbst spült. Dann steht die Menge nur als Zahl in der Datei.
pub fn flushes_itself(printer: &Printer) -> bool {
    !printer.exchange.gcode.contains("flush_length_1")
}

/// Der Ablauf eines Wechsels, vom Ende des alten bis zum Anfang des neuen Filaments.
pub fn change(job: &Job, base: &Values, c: &Change) -> Result<String, String> {
    let (old, new) = (variant(job, c.from), variant(job, c.to));
    let mut v = base.clone();
    let mut set = |key: &'static str, value: Value| {
        v.insert(key, value);
    };
    set("current_extruder", (c.from as f64).into());
    let end = fill_in(old.end_gcode(), &v)?;
    let mut set = |key: &'static str, value: f64| {
        v.insert(key, value.into());
    };
    for key in ["previous_extruder", "current_filament_id"] {
        set(key, c.from as f64);
    }
    for key in ["next_extruder", "next_filament_id"] {
        set(key, c.to as f64);
    }
    let heat = |f: &stralar_data::Variant| match c.layer {
        0 => f.nozzle_temperature_initial_layer,
        _ => f.nozzle_temperature,
    };
    set("old_filament_temp", heat(old));
    set("new_filament_temp", heat(new));
    let length = flush_length(job, c.from, c.to);
    let portions = ((length * AREA / PORTION).ceil() as usize).clamp(1, PORTIONS);
    set("flush_length", length);
    let keys = [
        "flush_length_1",
        "flush_length_2",
        "flush_length_3",
        "flush_length_4",
    ];
    for (i, key) in keys.into_iter().enumerate() {
        let part = if i < portions {
            length / portions as f64
        } else {
            0.0
        };
        set(key, part);
    }
    let per_minute = |f: &stralar_data::Variant| f.max_volumetric_speed / AREA * 60.0;
    set("old_filament_e_feedrate", per_minute(old));
    set("new_filament_e_feedrate", per_minute(new));
    let back = job.printer.exchange.retraction;
    set("old_retract_length_toolchange", back);
    set("new_retract_length_toolchange", back);
    let far = far_back(job, c.from);
    set(
        "long_retraction_when_cut",
        f64::from(u8::from(far.is_some())),
    );
    set("retraction_distance_when_cut", far.unwrap_or(18.0));
    set("max_layer_z", c.z);
    set("layer_z", c.z);
    set("layer_num", c.layer as f64);
    set("toolchange_count", c.count as f64);
    set("x_after_toolchange", c.next[0]);
    set("y_after_toolchange", c.next[1]);
    set("z_after_toolchange", c.z);
    let swap = fill_in(&job.printer.exchange.gcode, &v)?;
    for key in ["current_extruder", "current_filament_id"] {
        v.insert(key, (c.to as f64).into());
    }
    let start = fill_in(new.start_gcode(), &v)?;
    Ok(format!(
        "{}\n{swap}\n{}\nG90\nM83\nM109 S{}",
        end.trim(),
        start.trim(),
        heat(new)
    ))
}

/// Wie weit das Filament vor dem Schneiden zurückdarf.
pub fn far_back(job: &Job, slot: usize) -> Option<f64> {
    let allowed = job.printer.exchange.long_retraction;
    variant(job, slot).long_retraction.filter(|_| allowed)
}

#[cfg(test)]
mod tests {
    use super::flush;
    use crate::{Job, Slot};
    use stralar_data::{FilamentLibrary, Plate, Settings, printers, processes};

    #[test]
    fn dark_to_light_needs_the_most() {
        let lib = FilamentLibrary::get();
        let slot = |name: &str, color| Slot {
            filament: lib.find("Generic", name).unwrap(),
            own: None,
            color,
        };
        let printer = printers()
            .iter()
            .find(|p| p.id == "bbl-x1-carbon-0.4")
            .unwrap();
        let process = &processes()[0];
        let job = Job {
            printer,
            plate: Plate::Textured,
            process,
            settings: Settings::new(process),
            slots: vec![
                slot("PLA", [0; 3]),
                slot("PLA", [255; 3]),
                slot("PETG", [255; 3]),
                slot("PLA", [255; 3]),
            ],
            model_slot: 0,
            parts: Vec::new(),
            tower_at: None,
        };
        let (up, down) = (flush(&job, 0, 1), flush(&job, 1, 0));
        assert!((550.0..650.0).contains(&up), "{up}");
        assert!((200.0..320.0).contains(&down), "{down}");
        // Dasselbe Material in derselben Farbe: nur der Inhalt der Düse
        assert!((flush(&job, 1, 3) - 107.0).abs() < 1e-9);
        assert!(flush(&job, 1, 2) > 250.0);
    }
}
