//! Mehrere Materialien auf und an den Teilen, bis zum fertigen Druck.

mod common;

use common::{boxed, job, printer};
use serde_json::json;
use stralar_data::Place::{Process, Support};
use stralar_engine::{Error, Job, Progress, Sliced, slice};
use stralar_gcode::Kind;
use stralar_mesh::{Brush, Coat, Mark, Part};

/// Zwei Klötze 20 × 20 × 6 nebeneinander, der rechte ganz aus dem zweiten Material.
fn pair() -> Job {
    let mut job = job(printer("bbl-x1-carbon-0.4"));
    let block = |x: f32| {
        let mut p = Part::new("Klotz".into(), boxed([0.0; 3], [20.0, 20.0, 6.0]));
        p.at = [x, 128.0];
        p
    };
    job.parts = vec![block(100.0), block(150.0)];
    job.parts[1].color = Some(1);
    job
}

fn run(job: &Job) -> Sliced {
    let s = slice(job, &Progress::default()).unwrap();
    assert_eq!(s.problems, []);
    s
}

/// Werkzeug, Ende und Art jeder Bahn am Teil.
fn printed(s: &Sliced) -> Vec<(u8, [f32; 3], Kind)> {
    let body = &s.program.moves[s.program.body.clone()];
    let part = body
        .iter()
        .filter(|m| m.prints() && !matches!(m.kind, Kind::Tower | Kind::Skirt));
    part.map(|m| (m.tool, m.to, m.kind)).collect()
}

#[test]
fn every_part_can_have_its_own_material() {
    let mut job = pair();
    assert_eq!(job.colors(), [0, 1]);
    let s = run(&job);
    for (tool, to, _) in printed(&s) {
        assert_eq!(tool, u8::from(to[0] > 125.0), "{to:?}");
    }
    // Ist alles aus einem, gibt es keinen Wechsel und keinen Turm
    job.parts[0].color = Some(1);
    assert_eq!((job.main_slot(), job.tool_order()), (1, vec![1]));
    let s = run(&job);
    assert_eq!(s.usage.len(), 1);
    assert!(!s.gcode.contains("PRIME_TOWER"));
}

#[test]
fn a_painted_spot_is_seen_and_nothing_else() {
    let mut job = pair();
    job.parts.truncate(1);
    let brush = Brush {
        radius: 4.0,
        mark: Some(Mark::Color(1)),
    };
    let look = [0.0, 1.0, 0.0];
    assert!(job.parts[0].dab(Coat::Color, [100.0, 118.0, 3.0], look, brush));
    let s = run(&job);
    let mut seen = 0;
    for (tool, to, kind) in printed(&s) {
        let away = (to[0] - 100.0).hypot(to[2] - 0.1 - 3.0);
        let front = to[1] < 118.4;
        if tool == 1 {
            assert!(to[1] < 119.5 && away < 5.2, "{to:?}");
            assert!(matches!(kind, Kind::OuterWall | Kind::InnerWall));
            seen += usize::from(front);
        } else if front && kind == Kind::OuterWall {
            assert!(away > 3.5, "{to:?}");
        }
    }
    assert!(seen > 20);
}

#[test]
fn vase_and_supports_know_about_colours() {
    let mut job = pair();
    job.settings.set(Process, "spiralMode", json!(true));
    let refused = slice(&job, &Progress::default());
    assert!(matches!(refused, Err(Error::Obstacle(t)) if t.contains("Vase")));
    // Eine Stütze ohne eigenes Material nimmt das, was die Schicht ohnehin braucht
    let mut job = common::job(printer("bbl-x1-carbon-0.4"));
    job.parts[0].color = Some(1);
    job.settings.set(Support, "enabled", json!(true));
    let s = run(&job);
    assert_eq!(s.usage.len(), 1);
    assert_eq!(s.usage[0].slot, 1);
}

/// Der Wechselablauf schiebt nachher so viel vor, wie vorher zurück sein soll. War es weniger,
/// zog das Material vom Teil aus einen Faden.
#[test]
fn the_filament_is_fully_back_before_a_change() {
    let job = pair();
    let want = job.printer.exchange.retraction;
    let s = run(&job);
    let mut back = 0.0;
    let mut changes = 0;
    for line in s.gcode.lines() {
        let word = |k: char| {
            line.split(' ')
                .find_map(|w| w.strip_prefix(k)?.parse::<f64>().ok())
        };
        if line.starts_with("M620 S") && !line.starts_with("M620 S255") {
            // Der erste holt nur das Material zum Start
            if back > 0.0 {
                assert!((back - want).abs() < 0.01, "{back} instead of {want}");
                changes += 1;
            }
            back = 0.0;
        } else if let (true, Some(e)) = (line.starts_with('G'), word('E')) {
            back = if e < 0.0 { back - e } else { 0.0 };
        }
    }
    assert!(changes > 5, "{changes}");
}
