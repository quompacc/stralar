//! Teil für Teil drucken: Reihenfolge, Wege und was nicht geht.

mod common;

use common::{boxed, job, printer};
use serde_json::json;
use stralar_data::{Place::Process, printers};
use stralar_engine::{Error, Job, Progress, Sliced, slice};
use stralar_mesh::Part;

fn part(name: &str, at: [f32; 2], size: f32, top: f32) -> Part {
    let mut p = Part::new(name.into(), boxed([0.0; 3], [size, size, top]));
    p.at = at;
    p
}

fn by_object(id: &str, parts: Vec<Part>) -> Job {
    let mut job = job(printer(id));
    job.settings
        .set(Process, "printSequence", json!("by object"));
    job.parts = parts;
    job
}

fn run(job: &Job) -> Sliced {
    slice(job, &Progress::default()).unwrap()
}

fn refused(job: &Job) -> String {
    match slice(job, &Progress::default()) {
        Err(Error::Obstacle(t)) => t,
        other => panic!("{other:?}"),
    }
}

#[test]
fn each_part_is_finished_before_the_next_from_front_to_back() {
    let parts = vec![
        part("hinten", [128.0, 200.0], 20.0, 10.0),
        part("vorn", [128.0, 50.0], 20.0, 20.0),
    ];
    let s = run(&by_object("bbl-x1-carbon-0.4", parts));
    assert_eq!(s.problems, []);
    assert_eq!(s.program.layers.len(), 150);
    let body = &s.program.moves[s.program.body.clone()];
    let printed: Vec<_> = body.iter().filter(|m| m.prints()).collect();
    let change = printed.iter().position(|m| m.to[1] > 128.0).unwrap();
    assert!(printed[change..].iter().all(|m| m.to[1] > 128.0));
    // Hinüber geht es über dem fertigen
    let across = |m: &&stralar_gcode::Move| m.from[1] < 100.0 && m.to[1] > 150.0;
    let across: Vec<_> = body.iter().filter(across).collect();
    assert_eq!(across.len(), 1);
    assert!(across[0].from[2] > 24.9 && across[0].to[2] > 24.9);
    // Am Ende fährt der Kopf über das höchste, nicht nur über das letzte
    assert!(s.gcode.contains("G1 Z20.5 F900"));
    // Beide liegen auf dem Bett auf
    let first = |high: bool| {
        let mut own = printed.iter().filter(|m| (m.to[1] > 128.0) == high);
        own.next().unwrap().to[2]
    };
    assert!((first(false) - 0.2).abs() < 1e-3 && (first(true) - 0.2).abs() < 1e-3);
}

#[test]
fn the_tall_one_comes_last() {
    let parts = vec![
        part("hoch", [128.0, 50.0], 20.0, 60.0),
        part("flach", [128.0, 200.0], 20.0, 10.0),
    ];
    let mut job = by_object("bbl-x1-carbon-0.4", parts);
    let s = run(&job);
    assert_eq!(s.problems, []);
    let last = &s.program.moves[s.program.body.end - 1];
    assert!(last.to[1] < 100.0 && last.to[2] > 59.0);
    job.parts[1] = part("auch hoch", [128.0, 200.0], 20.0, 40.0);
    assert!(refused(&job).contains("34 mm"));
}

#[test]
fn too_close_is_refused_and_touching_parts_go_together() {
    let near = vec![
        part("A", [100.0, 128.0], 20.0, 10.0),
        part("B", [180.0, 128.0], 20.0, 10.0),
    ];
    let text = refused(&by_object("bbl-x1-carbon-0.4", near.clone()));
    assert!(text.contains("A und B") && text.contains("68 mm"), "{text}");
    // Dieselben gehen Schicht für Schicht
    let mut job = by_object("bbl-x1-carbon-0.4", near);
    job.settings
        .set(Process, "printSequence", json!("by layer"));
    assert_eq!(run(&job).problems, []);
    // Aneinander liegende sind ein Druck
    let touching = vec![
        part("A", [100.0, 128.0], 20.0, 10.0),
        part("B", [120.0, 128.0], 20.0, 10.0),
    ];
    let s = run(&by_object("bbl-x1-carbon-0.4", touching));
    assert_eq!(s.program.layers.len(), 50);
}

#[test]
fn a_wide_brim_counts_in_the_final_check() {
    // Die Teile allein stehen weit genug auseinander, ihre Ränder nicht mehr
    let parts = vec![
        part("A", [80.0, 128.0], 20.0, 10.0),
        part("B", [170.0, 128.0], 20.0, 10.0),
    ];
    let mut job = by_object("bbl-x1-carbon-0.4", parts);
    assert_eq!(run(&job).problems, []);
    job.settings.set(Process, "brimType", json!("outer_only"));
    job.settings.set(Process, "brimWidth", json!(10.0));
    let problems = run(&job).problems;
    assert!(problems.iter().any(|p| p.text.contains("fertiges Teil")));
}

#[test]
fn it_works_on_every_printer() {
    let mut bad = Vec::new();
    for p in printers().iter().filter(|p| p.nozzle_diameter == 0.4) {
        let [x, y] = [p.bed_size.x / 2.0, p.bed_size.y];
        let parts = vec![
            part("vorn", [x, 30.0], 15.0, 8.0),
            part("hinten", [x, y - 30.0], 15.0, 8.0),
        ];
        match slice(&by_object(&p.id, parts), &Progress::default()) {
            Ok(s) if s.problems.is_empty() => {}
            Ok(s) => bad.push(format!("{}: {:?}", p.id, s.problems)),
            Err(e) => bad.push(format!("{}: {e}", p.id)),
        }
    }
    assert!(bad.is_empty(), "{}", bad.join("\n"));
}

#[test]
fn several_vases_fit_on_one_plate() {
    let parts = vec![
        part("A", [128.0, 50.0], 20.0, 10.0),
        part("B", [128.0, 200.0], 20.0, 10.0),
    ];
    let mut job = by_object("bbl-x1-carbon-0.4", parts);
    job.settings.set(Process, "spiralMode", json!(true));
    assert_eq!(run(&job).problems, []);
}
