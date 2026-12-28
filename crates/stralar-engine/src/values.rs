//! Die Werte für die Platzhalter in den Abläufen der Drucker und Filamente.

use crate::Job;
use crate::change::far_back;
use crate::turns::one_by_one;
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

/// Die Werte des Filaments auf einem Platz. Was dieser Drucker nicht kennt, wird nie
/// gedruckt, dort stehen die Werte des Teils.
pub fn variant(job: &Job, slot: usize) -> &'static Variant {
    let of = |slot: usize| job.slots[slot].filament().for_printer(&job.printer.id);
    of(slot)
        .or_else(|| of(job.model_slot))
        .expect("obstacle() has checked the filament of the parts")
}

/// So nennt der Hersteller die Druckplatten in seinen Dateien.
pub fn plate_name(plate: Plate) -> &'static str {
    match plate {
        Plate::Textured => "Textured PEI Plate",
        Plate::Hot => "High Temp Plate",
        Plate::Engineering => "Engineering Plate",
        Plate::Cool => "Cool Plate",
        Plate::Supertack => "Cool Plate SuperTack",
    }
}

/// Alle Werte für den Anfang und das Ende eines Drucks, der mit `tool` beginnt. Die Nummer
/// eines Materials ist sein Platz.
pub fn values(job: &Job, tool: usize, bed: (f64, f64), extent: &Extent) -> Values {
    let f = variant(job, tool);
    let material = job.slots[tool].filament().material.as_str();
    let slots = 0..job.slots.len();
    let used = job.tool_order();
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
    let plate = plate_name(job.plate);
    let side_fan = used
        .iter()
        .map(|s| percent(variant(job, *s).side_fan))
        .fold(0.0, f64::max);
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
        ("initial_extruder", tool as f64),
        ("initial_no_support_extruder", tool as f64),
        ("initial_filament_id", tool as f64),
        ("initial_no_support_filament_id", tool as f64),
        // Alle Materialien gehen durch dieselbe Düse
        ("initial_no_support_hotend", 0.0),
        ("current_nozzle_id", 0.0),
        ("next_nozzle_id", 0.0),
        ("initial_nozzle_id", 0.0),
        ("current_extruder", tool as f64),
        ("current_filament_id", tool as f64),
        ("current_hotend", 0.0),
        ("initial_layer_print_height", number("firstLayerHeight")),
        (
            "initial_layer_acceleration",
            number("initialLayerAcceleration"),
        ),
        ("travel_acceleration", number("travelAcceleration")),
        // Weg zum Messer, abseits der Mitte des Betts
        ("travel_point_1_x", 54.0),
        ("travel_point_1_y", 0.0),
        ("travel_point_2_x", 54.0),
        ("travel_point_2_y", 0.0),
        ("travel_point_3_x", 54.0),
        ("travel_point_3_y", 245.0),
        ("max_additional_fan", side_fan),
        ("wipe_avoid_pos_x", 0.0),
        // Nur für Drucker mit mehreren Düsen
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
        (
            "is_all_bbl_filament",
            used.iter()
                .all(|s| variant(job, *s).name.starts_with("Bambu")),
        ),
        ("is_prime_tower_interface", false),
        ("wipe_avoid_perimeter", false),
        ("long_retraction_when_cut", false),
        ("long_retraction_when_ec", false),
    ];
    out.extend(switches.map(|(k, v)| (k, v.into())));
    let motion = &p.motion;
    // Je Platz ein Wert
    type Of<'a> = &'a dyn Fn(&Variant) -> f64;
    let lists: &[(&'static str, Of)] = &[
        ("nozzle_temperature", &|f| f.nozzle_temperature),
        ("nozzle_temperature_initial_layer", &|f| {
            f.nozzle_temperature_initial_layer
        }),
        ("first_layer_temperature", &|f| {
            f.nozzle_temperature_initial_layer
        }),
        ("bed_temperature", &|f| f.bed(job.plate).unwrap_or(bed).1),
        ("bed_temperature_initial_layer", &|f| {
            f.bed(job.plate).unwrap_or(bed).0
        }),
        ("filament_max_volumetric_speed", &|f| f.max_volumetric_speed),
        // Gespült wird so schnell und so heiß, wie es das Material erlaubt
        ("flush_volumetric_speeds", &|f| {
            f.flush_speed.unwrap_or(f.max_volumetric_speed)
        }),
        ("flush_temperatures", &|f| {
            let hottest = f.hottest.unwrap_or(f.nozzle_temperature);
            f.flush_temperature.unwrap_or(hottest)
        }),
        ("temperature_vitrification", &|f| f.softens.unwrap_or(60.0)),
        ("retraction_length", &|f| {
            f.retraction.unwrap_or(motion.retraction)
        }),
        ("activate_air_filtration", &|f| {
            f64::from(u8::from(f.filter))
        }),
        ("during_print_exhaust_fan_speed_num", &|f| {
            percent(f.exhaust) * 2.55
        }),
        ("additional_cooling_fan_speed", &|f| percent(f.side_fan)),
        ("close_additional_fan_first_x_layers", &|f| {
            f.side_fan_off.unwrap_or(1.0)
        }),
        ("additional_fan_full_speed_layer", &|f| {
            f.side_fan_full.unwrap_or(0.0)
        }),
        ("first_x_layer_fan_speed", &|f| {
            f.side_fan_first.unwrap_or(0.0)
        }),
        // Für alle gleich
        ("nozzle_diameter_at_nozzle_id", &|_| nozzle),
        ("filament_map", &|_| 1.0),
        ("filament_cooling_before_tower", &|_| 0.0),
        ("retract_length_toolchange", &|_| p.exchange.retraction),
        // Grad je Sekunde
        ("hotend_cooling_rate", &|_| 2.0),
        ("hotend_heating_rate", &|_| 2.0),
        // 0 heißt: Der Drucker wählt, wie er abhebt
        ("z_hop_types", &|_| 0.0),
    ];
    for (key, of) in lists {
        let all = slots.clone().map(|s| of(variant(job, s)).into()).collect();
        out.insert(key, Value::List(all));
    }
    let far = |s: usize| far_back(job, s);
    let yes = |s: usize| f64::from(u8::from(far(s).is_some())).into();
    out.insert(
        "long_retractions_when_cut",
        Value::List(slots.clone().map(yes).collect()),
    );
    out.insert(
        "retraction_distances_when_cut",
        Value::List(
            slots
                .clone()
                .map(|s| far(s).unwrap_or(18.0).into())
                .collect(),
        ),
    );
    out.insert("first_filaments", [tool as f64, -1.0].into());
    out.insert("first_non_support_filaments", [tool as f64, -1.0].into());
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
    let types = slots.clone();
    let types = types.map(|s| job.slots[s].filament().material.as_str().into());
    out.insert("filament_type", Value::List(types.collect()));
    out.insert(
        "filament_ids",
        Value::List(slots.map(|_| "".into()).collect()),
    );
    out.insert("curr_bed_type", plate.into());
    let sequence = if one_by_one(job) {
        "by object"
    } else {
        "by layer"
    };
    out.insert("print_sequence", sequence.into());
    out
}
