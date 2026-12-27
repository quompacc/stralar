//! Rechnet echte Drucke mit dem alten Kern. Ohne ihn wird übersprungen.

mod common;

use common::{job, printer};
use serde_json::json;
use std::path::PathBuf;
use stralar_data::{Place, printers};
use stralar_engine::{Cancel, Error, slice};
use stralar_gcode::Kind;

fn engine() -> Option<PathBuf> {
    let p = PathBuf::from(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../kern-alt/stralar-engine"
    ));
    p.is_file().then_some(p)
}

#[test]
fn an_x1_carbon_print_is_complete_and_passes_the_check() {
    let Some(engine) = engine() else { return };
    let s = slice(
        Some(&engine),
        &job(printer("bbl-x1-carbon-0.4")),
        &Cancel::default(),
    )
    .unwrap();
    assert_eq!(s.problems, []);
    assert!((s.program.layers.last().unwrap().z - 15.0).abs() < 0.11);
    assert!(s.seconds > 300.0 && s.usage[0].grams.unwrap() > 1.0);
    let lines: Vec<_> = s.gcode.lines().collect();
    let full = lines
        .iter()
        .position(|l| l.starts_with("M73 P100"))
        .unwrap();
    assert_eq!(
        full as u32,
        s.program.moves[s.program.body.end - 1].line + 1
    );
    // Die angezeigte Schichtzahl endet genau bei der letzten Schicht
    let last = lines
        .iter()
        .rev()
        .find_map(|l| l.strip_prefix("M73 L"))
        .unwrap();
    assert_eq!(last.parse::<usize>().unwrap(), s.program.layers.len());
}

#[test]
fn the_interface_can_use_another_material() {
    let Some(engine) = engine() else { return };
    let mut j = job(printer("bbl-x1-carbon-0.4"));
    j.settings.set(Place::Support, "enabled", json!(true));
    j.settings.set(Place::Support, "type", json!("tree"));
    j.settings
        .set(Place::Process, "supportInterfaceFilament", json!(2));
    let s = slice(Some(&engine), &j, &Cancel::default()).unwrap();
    assert_eq!(s.problems, []);
    let tools = |k: Kind| {
        let mut t: Vec<u8> = s
            .program
            .moves
            .iter()
            .filter(|m| m.prints() && m.kind == k)
            .map(|m| m.tool)
            .collect();
        t.sort_unstable();
        t.dedup();
        t
    };
    assert_eq!(tools(Kind::Support), [0]);
    // Die unterste Lage berührt das Teil nicht
    assert_eq!(tools(Kind::Interface), [0, 1]);
    assert_eq!(s.usage.iter().map(|u| u.slot).collect::<Vec<_>>(), [0, 1]);
    assert!(s.usage[1].millimetres > 1.0);
}

#[test]
fn every_printer_gets_a_file_that_passes_the_check() {
    let Some(engine) = engine() else { return };
    let mut bad = Vec::new();
    std::thread::scope(|scope| {
        let list = printers();
        let hands: Vec<_> = list
            .chunks(list.len().div_ceil(8))
            .map(|chunk| {
                let engine = &engine;
                scope.spawn(move || {
                    let mut bad = Vec::new();
                    for p in chunk {
                        match slice(Some(engine), &job(p), &Cancel::default()) {
                            Ok(s) if s.problems.is_empty() => {}
                            Ok(s) => bad.push(format!("{}: {:?}", p.id, s.problems)),
                            Err(e) => bad.push(format!("{}: {e}", p.id)),
                        }
                    }
                    bad
                })
            })
            .collect();
        for h in hands {
            bad.extend(h.join().unwrap());
        }
    });
    assert!(bad.is_empty(), "{}", bad.join("\n"));
}

#[test]
fn a_part_off_the_plate_is_never_calculated() {
    let mut j = job(printer("bbl-a1-mini-0.4"));
    j.parts[0].at = [5.0, 90.0];
    assert!(
        matches!(slice(None, &j, &Cancel::default()), Err(Error::Obstacle(t)) if t.contains("ragt"))
    );
}
