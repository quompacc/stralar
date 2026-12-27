//! Rechnet echte Drucke für jeden Drucker.

mod common;

use common::{boxed, job, printer};
use serde_json::json;
use stralar_data::{
    FilamentLibrary,
    Place::{Process, Support},
    Printer, printers,
};
use stralar_engine::{Cancel, Error, Job, slice};
use stralar_gcode::Kind;
use stralar_mesh::Part;

fn pla() -> usize {
    let library = FilamentLibrary::get();
    library.find("Bambu Lab", "PLA Basic").unwrap()
}

#[test]
fn an_x1_carbon_print_is_complete_and_passes_the_check() {
    let s = slice(&job(printer("bbl-x1-carbon-0.4")), &Cancel::default()).unwrap();
    assert_eq!(s.problems, []);
    assert_eq!(s.program.layers.len(), 75);
    assert!((s.program.layers[74].z - 15.0).abs() < 1e-3);
    // Zuerst hoch, dann geradewegs zum Teil
    let start = s.gcode.split("M73 P0").nth(1).unwrap();
    let start: Vec<_> = start.lines().skip(1).take(3).collect();
    assert!(start[0].starts_with("G1 E-0.") && start[1].starts_with("G1 Z0.6"));
    assert!(
        start[2].starts_with("G1 X1") && start[2].contains(" Y1"),
        "{start:?}"
    );
    // Der Endablauf fährt über den fertigen Druck, nicht hindurch
    assert!(s.gcode.contains("G1 Z15.5 F900"));
    let lines: Vec<_> = s.gcode.lines().collect();
    let full = lines.iter().position(|l| l.starts_with("M73 P100"));
    let last = s.program.moves[s.program.body.end - 1].line;
    assert_eq!(full, Some(last as usize + 1));
}

#[test]
fn every_printer_gets_a_file_that_passes_the_check() {
    let mut bad = Vec::new();
    for p in printers() {
        match slice(&job(p), &Cancel::default()) {
            Ok(s) if s.problems.is_empty() => {}
            Ok(s) => bad.push(format!("{}: {:?}", p.id, s.problems)),
            Err(e) => bad.push(format!("{}: {e}", p.id)),
        }
    }
    assert!(bad.is_empty(), "{}", bad.join("\n"));
}

#[test]
fn a_solid_block_gets_exactly_its_volume() {
    let mut job = job(printer("bbl-x1-carbon-0.4"));
    let mut part = Part::new(
        "Block".into(),
        boxed([-10.0, -10.0, 0.0], [10.0, 10.0, 10.0]),
    );
    part.at = [128.0, 128.0];
    job.parts = vec![part];
    for (key, value) in [
        ("infillDensity", json!(1)),
        ("elefantFootCompensation", json!(0)),
        ("infillWallOverlap", json!(0)),
        ("skirtLoops", json!(0)),
        ("brimWidth", json!(0)),
    ] {
        job.settings.set(Process, key, value);
    }
    let s = slice(&job, &Cancel::default()).unwrap();
    let v = job.slots[0]
        .filament()
        .for_printer(&job.printer.id)
        .unwrap();
    let body = &s.program.moves[s.program.body.clone()];
    let mm: f64 = body.iter().map(|m| f64::from(m.extruded)).sum();
    let volume = mm * v.filament_diameter.powi(2) * std::f64::consts::FRAC_PI_4 / v.flow_ratio;
    // Etwas mehr ist es, weil die Linien am Rand verbunden sind und die Brücke dick ist
    assert!((0.99..1.04).contains(&(volume / 4000.0)), "{volume}");
}

#[test]
fn small_layers_are_slowed_and_the_fan_waits() {
    let mut job = job(printer("bbl-x1-carbon-0.4"));
    let mut part = Part::new("Stift".into(), boxed([-5.0, -5.0, 0.0], [5.0, 5.0, 10.0]));
    part.at = [128.0, 128.0];
    job.parts = vec![part];
    job.slots[0].filament = pla();
    let s = slice(&job, &Cancel::default()).unwrap();
    let p = &s.program;
    for i in 2..p.layers.len() - 1 {
        let time: f32 = p.moves[p.layer_moves(i)].iter().map(|m| m.seconds).sum();
        assert!(time > 3.9, "{i}: {time}");
    }
    let layer = |n: usize| s.gcode.split(&format!(";LAYER:{n}\n")).nth(1).unwrap();
    assert!(layer(0).starts_with("; layer num/total_layer_count: 1/50\n"));
    let first = &layer(0)[..layer(0).find(";LAYER:1\n").unwrap()];
    assert!(first.contains("M106 S0\n") && !first.contains("M106 S255"));
    assert!(layer(1).contains("M106 S255") && layer(1).contains("M106 P2 S178"));
}

#[test]
fn walls_in_the_air_are_slow() {
    let mut job = job(printer("bbl-x1-carbon-0.4"));
    job.slots[0].filament = pla();
    let s = slice(&job, &Cancel::default()).unwrap();
    let p = &s.program;
    // Die Tischplatte beginnt bei 12 mm, ihr Rand hängt frei
    let speed = |layer: usize| {
        p.moves[p.layer_moves(layer)]
            .iter()
            .filter(|m| m.kind == Kind::OuterWall && m.length() > 5.0)
            .map(|m| m.speed)
            .fold(0.0, f32::max)
    };
    assert!(speed(60) <= 50.0, "{}", speed(60));
    assert!(speed(63) > 100.0, "{}", speed(63));
}

/// Tisch mit Stützen aus Material 1, die Trennschicht aus Material 2.
fn two_materials(printer: &'static Printer) -> Job {
    let mut job = job(printer);
    job.settings.set(Support, "enabled", json!(true));
    job.settings
        .set(Process, "supportInterfaceFilament", json!(2));
    job
}

#[test]
fn a_second_material_is_changed_flushed_and_primed() {
    let job = two_materials(printer("bbl-x1-carbon-0.4"));
    let s = slice(&job, &Cancel::default()).unwrap();
    assert_eq!(s.problems, []);
    let p = &s.program;
    let body = &p.moves[p.body.clone()];
    let tools: Vec<u8> = body
        .windows(2)
        .filter(|w| w[0].tool != w[1].tool)
        .map(|w| w[1].tool)
        .collect();
    assert_eq!(tools.first(), Some(&1));
    assert_eq!(tools, [1, 0]);
    for m in body.iter().filter(|m| m.prints()) {
        match m.kind {
            Kind::Interface | Kind::Tower => {}
            _ => assert_eq!(m.tool, 0),
        }
    }
    // Nach jedem Wechsel zuerst in den Turm, und zwar mit der richtigen Temperatur
    for (part, tool) in s.gcode.split("\nM621 S").skip(2).zip(&tools) {
        assert!(part.starts_with(&format!("{tool}A")));
        let print = part.lines().find(|l| l.starts_with(";TYPE:"));
        assert_eq!(print, Some(";TYPE:PRIME_TOWER"));
        let f = job.slots[usize::from(*tool)].filament();
        let f = f.for_printer(&job.printer.id).unwrap();
        let heat = format!("M109 S{}", f.nozzle_temperature);
        assert!(part.lines().any(|l| l == heat), "{heat}");
    }
    assert_eq!(s.usage.len(), 2);
    assert!(s.usage.iter().all(|u| u.millimetres > 100.0));
}

#[test]
fn every_printer_with_one_nozzle_changes_material() {
    let mut bad = Vec::new();
    for p in printers() {
        match slice(&two_materials(p), &Cancel::default()) {
            Ok(s) if s.problems.is_empty() && p.nozzles == 1 && s.usage.len() == 2 => {}
            Err(Error::Obstacle(e)) if p.nozzles > 1 && e.contains("noch nicht") => {}
            Ok(s) => bad.push(format!("{}: {:?}", p.id, s.problems)),
            Err(e) => bad.push(format!("{}: {e}", p.id)),
        }
    }
    assert!(bad.is_empty(), "{}", bad.join("\n"));
}

#[test]
fn the_slot_of_the_part_is_the_slot_in_the_file() {
    let mut job = job(printer("bbl-x1-carbon-0.4"));
    job.model_slot = 1;
    let s = slice(&job, &Cancel::default()).unwrap();
    assert!(s.gcode.contains("M620 S1A") && !s.gcode.contains("M620 S0A"));
    assert_eq!(s.usage.len(), 1);
    assert_eq!(s.usage[0].slot, 1);
}

#[test]
fn a_part_off_the_plate_is_never_calculated() {
    let mut j = job(printer("bbl-a1-mini-0.4"));
    j.parts[0].at = [5.0, 90.0];
    let refused = slice(&j, &Cancel::default());
    assert!(matches!(refused, Err(Error::Obstacle(t)) if t.contains("ragt")));
}
