//! Die Werte für die Platzhalter in den Abläufen der Drucker und Filamente.

use crate::Job;
use stralar_data::{Place::Process, Plate, Variant};
use stralar_gcode::{Value, Values};

/// Was erst nach dem Rechnen feststeht.
#[derive(Debug, Clone, Copy)]
pub struct Extent {
    /// Kleinster und größter Punkt der ersten Schicht. Dort misst der Drucker das Bett.
    pub first: [[f64; 2]; 2],
    /// Höhe des fertigen Drucks. Danach richtet sich, wohin der Kopf am Ende fährt.
    pub top: f64,
}

/// Ein Name, den die Abläufe je Werkzeug abfragen. Bisher gibt es nur eines.
fn list(v: impl Into<Value>) -> Value {
    Value::List(vec![v.into()])
}

/// Alle Werte für einen Druck mit einem Material.
pub fn values(job: &Job, f: &Variant, material: &str, bed: (f64, f64), extent: &Extent) -> Values {
    let s = &job.settings;
    let p = job.printer;
    let number = |key: &str| s.number(Process, key);
    let nozzle = (f64::from(p.nozzle_diameter) * 1000.0).round() / 1000.0;
    let outer = match number("outerWallLineWidth") {
        w if w > 0.0 => w,
        _ => number("lineWidth"),
    };
    // Nie mehr, als das Material schafft: Damit wird die Düse am Anfang gespült
    let wall =
        (number("outerWallSpeed") * outer * number("layerHeight")).min(f.max_volumetric_speed);
    let [low, high] = extent.first;
    let percent = |v: Option<f64>| (v.unwrap_or(0.0) * 100.0).round();
    let chamber = f.chamber.unwrap_or(0.0);
    let plate = match job.plate {
        Plate::Textured => "Textured PEI Plate",
        Plate::Hot => "High Temp Plate",
        Plate::Engineering => "Engineering Plate",
        Plate::Cool => "Cool Plate",
        Plate::Supertack => "Cool Plate SuperTack",
    };
    let retraction = f.retraction.unwrap_or(p.motion.retraction);
    let mut out = Values::new();
    let numbers: &[(&'static str, f64)] = &[
        ("bed_temperature_initial_layer_single", bed.0),
        ("nozzle_diameter", nozzle),
        ("outer_wall_volumetric_speed", wall),
        ("default_acceleration", number("defaultAcceleration")),
        ("outer_wall_acceleration", number("outerWallAcceleration")),
        ("max_layer_z", extent.top),
        ("max_print_z", extent.top.ceil()),
        ("overall_chamber_temperature", chamber),
        ("min_vitrification_temperature", f.softens.unwrap_or(60.0)),
        ("retraction_distance_when_cut", 18.0),
        ("retraction_distance_when_ec", 10.0),
        // Alles kommt aus Werkzeug 0
        ("initial_extruder", 0.0),
        ("initial_no_support_extruder", 0.0),
        ("initial_filament_id", 0.0),
        ("initial_no_support_filament_id", 0.0),
        ("initial_no_support_hotend", 0.0),
        ("initial_nozzle_id", 0.0),
        ("current_extruder", 0.0),
        ("current_hotend", 0.0),
        // Kein Reinigungsturm
        ("wipe_tower_center_pos_x", 0.0),
        ("wipe_tower_center_pos_y", 0.0),
    ];
    out.extend(numbers.iter().map(|(k, v)| (*k, (*v).into())));
    let switches = [
        ("support_air_filtration", p.filters),
        ("has_tpu_in_first_layer", material.starts_with("TPU")),
        ("spiral_mode", s.is_on(Process, "spiralMode")),
        ("wipe_tower_center_pos_valid", false),
        // Der Laser misst die erste Schicht nur auf Wunsch, den gibt es noch nicht
        ("scan_first_layer", false),
        ("cooling_filter_enabled", false),
        ("hold_chamber_temp_for_flat_print", false),
        ("is_all_bbl_filament", f.name.starts_with("Bambu")),
        ("long_retraction_when_cut", false),
        ("long_retraction_when_ec", false),
    ];
    out.extend(switches.map(|(k, v)| (k, v.into())));
    let per_tool: &[(&'static str, f64)] = &[
        ("nozzle_temperature", f.nozzle_temperature),
        (
            "nozzle_temperature_initial_layer",
            f.nozzle_temperature_initial_layer,
        ),
        (
            "first_layer_temperature",
            f.nozzle_temperature_initial_layer,
        ),
        ("bed_temperature", bed.1),
        ("bed_temperature_initial_layer", bed.0),
        ("filament_max_volumetric_speed", f.max_volumetric_speed),
        // Gespült wird so schnell und so heiß, wie es das Material erlaubt
        ("flush_volumetric_speeds", f.max_volumetric_speed),
        (
            "flush_temperatures",
            f.hottest.unwrap_or(f.nozzle_temperature),
        ),
        ("temperature_vitrification", f.softens.unwrap_or(60.0)),
        ("retraction_length", retraction),
        ("retraction_distances_when_cut", 18.0),
        ("nozzle_diameter_at_nozzle_id", nozzle),
        ("filament_map", 1.0),
        ("activate_air_filtration", f64::from(u8::from(f.filter))),
        (
            "during_print_exhaust_fan_speed_num",
            percent(f.exhaust) * 2.55,
        ),
    ];
    out.extend(per_tool.iter().map(|(k, v)| (*k, list(*v))));
    out.insert("first_filaments", [0.0, -1.0].into());
    out.insert("first_non_support_filaments", [0.0, -1.0].into());
    out.insert("first_non_support_hotend", [0.0, -1.0].into());
    out.insert("first_layer_print_min", low.into());
    out.insert(
        "first_layer_print_size",
        [high[0] - low[0], high[1] - low[1]].into(),
    );
    out.insert(
        "first_layer_center_no_wipe_tower",
        [(low[0] + high[0]) / 2.0, (low[1] + high[1]) / 2.0].into(),
    );
    out.insert("filament_type", list(material));
    out.insert("filament_ids", list(""));
    out.insert("curr_bed_type", plate.into());
    out.insert("print_sequence", "by layer".into());
    out
}
