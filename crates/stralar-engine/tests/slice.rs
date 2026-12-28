//! Rechnet echte Drucke für jeden Drucker.

mod common;

use common::{boxed, job, printer};
use serde_json::json;
use std::sync::Arc;
use stralar_data::{
    FilamentLibrary, KNOBS, Own,
    Place::{Process, Support},
    Printer, printers,
};
use stralar_engine::{Error, Job, Progress, Purpose, slice};
use stralar_gcode::Kind;
use stralar_mesh::{Brush, Coat, Mark, Part};

fn pla() -> usize {
    let library = FilamentLibrary::get();
    library.find("Bambu Lab", "PLA Basic").unwrap()
}

#[test]
fn an_x1_carbon_print_is_complete_and_passes_the_check() {
    let s = slice(&job(printer("bbl-x1-carbon-0.4")), &Progress::default()).unwrap();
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
        match slice(&job(p), &Progress::default()) {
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
    let s = slice(&job, &Progress::default()).unwrap();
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
    let s = slice(&job, &Progress::default()).unwrap();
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
    let s = slice(&job, &Progress::default()).unwrap();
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
    let s = slice(&job, &Progress::default()).unwrap();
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
    // Nach Zweck gewogen ist es genauso viel
    let whole: f64 = s.usage.iter().filter_map(|u| u.grams).sum();
    let shares: f64 = s.purposes.iter().map(|p| p.1).sum();
    assert!((whole - shares).abs() < 0.05, "{whole} {shares}");
    let names: Vec<Purpose> = s.purposes.iter().map(|p| p.0).collect();
    assert_eq!(names, Purpose::ALL);
    let flushed = s.purposes[3].1;
    assert!((0.2..3.0).contains(&flushed), "{flushed}");
    assert_eq!(s.swaps.count, 2);
    let each = s.swaps.seconds / 2.0;
    assert!(
        each >= job.printer.exchange.seconds && each < 150.0,
        "{each}"
    );
    assert!(s.swaps.seconds < s.seconds);
}

/// Der Turm steht, wo man ihn haben will, und weicht Teilen aus.
#[test]
fn the_tower_goes_where_it_is_wanted() {
    let mut job = two_materials(printer("bbl-x1-carbon-0.4"));
    let middle = |job: &Job| {
        let s = slice(job, &Progress::default()).unwrap();
        assert_eq!(s.problems, []);
        let [a, b] = s.tower.unwrap();
        [(a[0] + b[0]) / 2.0, (a[1] + b[1]) / 2.0]
    };
    job.tower_at = Some([200.0, 60.0]);
    let [x, y] = middle(&job);
    assert!((x - 200.0).abs() < 0.5 && (y - 60.0).abs() < 0.5, "{x} {y}");
    // Mitten im Teil geht es nicht, dann eben daneben
    let part = job.parts[0].at;
    job.tower_at = Some(part);
    let [x, y] = middle(&job);
    let b = job.parts[0].bounds();
    assert!(x < b.min[0] || x > b.max[0] || y < b.min[1] || y > b.max[1]);
    // Und neben der Platte auch nicht
    job.tower_at = Some([-50.0, 900.0]);
    let [x, y] = middle(&job);
    assert!(x > 0.0 && y < 256.0, "{x} {y}");
}

#[test]
fn every_printer_with_one_nozzle_changes_material() {
    let mut bad = Vec::new();
    for p in printers().iter().filter(|p| p.swaps()) {
        match slice(&two_materials(p), &Progress::default()) {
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
    let s = slice(&job, &Progress::default()).unwrap();
    assert!(s.gcode.contains("M620 S1A") && !s.gcode.contains("M620 S0A"));
    assert_eq!(s.usage.len(), 1);
    assert_eq!(s.usage[0].slot, 1);
}

#[test]
fn a_part_off_the_plate_is_never_calculated() {
    let mut j = job(printer("bbl-a1-mini-0.4"));
    j.parts[0].at = [5.0, 90.0];
    let refused = slice(&j, &Progress::default());
    assert!(matches!(refused, Err(Error::Obstacle(t)) if t.contains("ragt")));
}

/// Bemalung kommt im Druck an: Stützen nur dort, und die Naht auf der bemalten Seite.
#[test]
fn paint_reaches_the_print() {
    let run = |job: &Job| {
        let s = slice(job, &Progress::default()).unwrap();
        assert_eq!(s.problems, []);
        s
    };
    let spots = |s: &stralar_engine::Sliced, kind: Kind| -> Vec<[f32; 3]> {
        let body = &s.program.moves[s.program.body.clone()];
        let used = body.iter().filter(|m| m.kind == kind);
        used.map(|m| m.to).collect()
    };
    let mut job = job(printer("bbl-x1-carbon-0.4"));
    assert!(spots(&run(&job), Kind::Support).is_empty());
    let at = job.parts[0].at;
    let brush = Brush {
        radius: 4.0,
        mark: Some(Mark::Here),
    };
    // Von unten an die Tischplatte, rechts vom Bein
    let below = [at[0] + 13.0, at[1], 12.0];
    assert!(job.parts[0].dab(Coat::Support, below, [0.0, 0.0, 1.0], brush));
    let held = spots(&run(&job), Kind::Support);
    assert!(!held.is_empty());
    assert!(held.iter().all(|p| p[0] > at[0] + 5.0), "only on the right");
    job.parts[0].wipe(Coat::Support);
    // Die Naht hinten, mitten auf der Kante der Platte
    for z in [12.5, 13.5, 14.5] {
        let edge = [at[0] + 4.0, at[1] - 10.0, z];
        let brush = Brush {
            radius: 1.5,
            ..brush
        };
        assert!(job.parts[0].dab(Coat::Seam, edge, [0.0, 1.0, 0.0], brush));
    }
    let s = run(&job);
    let body = &s.program.moves[s.program.body.clone()];
    let starts: Vec<[f32; 3]> = body
        .windows(2)
        .filter(|w| w[0].kind != Kind::OuterWall && w[1].kind == Kind::OuterWall)
        .map(|w| w[0].to)
        .filter(|p| p[2] > 12.5)
        .collect();
    assert!(starts.len() >= 10);
    for p in starts {
        let far = (p[0] - at[0] - 4.0).hypot(p[1] - at[1] + 9.8);
        assert!(far < 1.8, "{p:?}");
    }
}

#[test]
fn progress_runs_up_to_the_end() {
    use std::sync::atomic::{AtomicU32, Ordering};
    let told = std::sync::Arc::new(AtomicU32::new(0));
    let count = told.clone();
    let progress = Progress::new(move || {
        count.fetch_add(1, Ordering::Relaxed);
    });
    slice(&job(printer("bbl-x1-carbon-0.4")), &progress).unwrap();
    assert_eq!(progress.percent(), 100);
    // Oft genug für einen Balken, aber höchstens einmal je Prozent
    let told = told.load(Ordering::Relaxed);
    assert!((20..=100).contains(&told), "{told}");
}

/// Bei eigenen Filamenten wirkt jeder Wert, den man ändern kann, und keiner stört die Prüfung.
#[test]
fn every_value_of_an_own_filament_does_something() {
    let run = |own: Own| {
        let mut j = job(printer("bbl-x1-carbon-0.4"));
        j.slots[0].filament = own.base;
        j.slots[0].own = Some(Arc::new(own));
        let s = slice(&j, &Progress::default()).unwrap();
        assert_eq!(s.problems, []);
        let real = |l: &&str| !l.starts_with(';') && !l.starts_with("M73");
        let code: Vec<String> = s.gcode.lines().filter(real).map(str::to_owned).collect();
        (code, s.usage.iter().filter_map(|u| u.price).sum::<f64>())
    };
    let new = || Own::new(pla(), "Meins".into());
    let plain = run(new());
    let j = job(printer("bbl-x1-carbon-0.4"));
    let changed = [205.0, 211.0, 61.0, 63.0, 3.0, 0.9, 0.2, 0.7, 0.4, 99.0];
    for (knob, value) in KNOBS.iter().zip(changed) {
        let mut own = new();
        own.set(knob, j.printer, j.plate, Some(value));
        let got = run(own);
        match knob.key {
            "preis" => assert!(got.1 > plain.1 && got.0 == plain.0),
            _ => assert!(got.0 != plain.0, "{} does nothing", knob.name),
        }
        let heat = match knob.key {
            "duese" => "M104 S205",
            "dueseErste" => "M109 S211",
            "bett" => "M140 S61",
            "bettErste" => "M190 S63",
            _ => continue,
        };
        assert!(got.0.iter().any(|l| l.starts_with(heat)), "{heat}");
    }
}
