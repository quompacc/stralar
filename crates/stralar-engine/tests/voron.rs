//! Drucke für den Voron mit Klipper: nur, was er kennt, und nie über seine Grenzen.

mod common;

use common::{boxed, job, printer};
use serde_json::json;
use stralar_data::Place::{Process, Support};
use stralar_engine::{Job, Progress, Sliced, slice};
use stralar_mesh::Part;

fn sliced(job: &Job) -> Sliced {
    let s = slice(job, &Progress::default()).unwrap();
    assert!(s.problems.is_empty(), "{:?}", s.problems);
    s
}

#[test]
fn both_nozzles_print_within_the_limits() {
    for id in ["voron-350-0.4", "voron-350-0.8"] {
        let mut job = job(printer(id));
        // Alles, was dieser Drucker nicht kann, bleibt auch eingeschaltet ohne Folgen
        job.settings.set(Support, "enabled", json!(true));
        job.settings
            .set(Process, "supportInterfaceFilament", json!(2));
        job.settings.set(Process, "enableArcFitting", json!(true));
        job.settings
            .set(Process, "defaultAcceleration", json!(20000));
        job.settings
            .set(Process, "travelAcceleration", json!(20000));
        let s = sliced(&job);
        let lines: Vec<&str> = s.gcode.lines().collect();
        let start = lines.iter().position(|l| l.starts_with("PRINT_START"));
        let start = start.unwrap();
        // Das Makro zählt Filament fortlaufend, Stralar danach einzeln
        let counting = |l: &&&str| **l == "M82" || **l == "M83";
        assert_eq!(lines[..start].iter().rfind(counting), Some(&"M82"));
        assert_eq!(lines[start..].iter().find(counting), Some(&"M83"));
        assert_eq!(lines[start], "PRINT_START BED=80 EXTRUDER=255");
        // Vorher heizt nichts: Kalt tropft die Düse nicht aufs Bett
        assert!(!lines[..start].iter().any(|l| l.starts_with("M1")));
        assert!(lines.contains(&"PRINT_END"));
        let accel = lines.iter().filter_map(|l| l.strip_prefix("M204 S"));
        assert!(
            accel
                .map(|a| a.parse::<f64>().unwrap())
                .all(|a| a <= 6000.0)
        );
        assert!(s.program.moves.iter().all(|m| m.speed <= 300.0));
        let count = s.program.layers.len();
        let last = format!("SET_PRINT_STATS_INFO TOTAL_LAYER={count} CURRENT_LAYER={count}");
        assert!(lines.contains(&last.as_str()));
        assert_eq!(s.usage.len(), 1);
    }
}

#[test]
fn it_is_lower_than_its_bed_is_wide_and_keeps_the_front_strip_free() {
    let mut job = job(printer("voron-350-0.4"));
    let tower =
        |height: f32| Part::new("Säule".into(), boxed([-9.0, -9.0, 0.0], [9.0, 9.0, height]));
    let place = |mut part: Part, at: [f32; 2]| {
        part.at = at;
        vec![part]
    };
    job.parts = place(tower(291.0), [175.0, 175.0]);
    assert!(job.obstacle().unwrap().contains("zu hoch"));
    // Vorn zieht PRINT_START seine Linien
    job.parts = place(tower(2.0), [175.0, 12.0]);
    let s = slice(&job, &Progress::default()).unwrap();
    assert!(s.problems.iter().any(|p| p.text.contains("gesperrten")));
    job.parts = place(tower(2.0), [175.0, 40.0]);
    sliced(&job);
}

#[test]
fn two_colours_are_refused_before_calculating() {
    let mut job = job(printer("voron-350-0.4"));
    let mut second = Part::new("Zweites".into(), boxed([-5.0, -5.0, 0.0], [5.0, 5.0, 2.0]));
    second.at = [80.0, 80.0];
    second.color = Some(1);
    job.parts.push(second);
    let error = slice(&job, &Progress::default()).unwrap_err();
    assert!(error.to_string().contains("nur aus einem Material"));
}
