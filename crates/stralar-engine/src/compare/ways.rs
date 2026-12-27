//! Vergleicht die Reihenfolge: wie weit die Düse leer fährt und wie oft sie dabei das
//! Filament zurückziehen muss.

use super::{job, length, models, old_with_code};
use serde_json::json;
use std::time::Instant;
use stralar_core::{Sample, Step, cut, heights, order, plan};
use stralar_data::Place::{Process, Support};
use stralar_mesh::Triangle;

/// Kürzere Fahrten kommen ohne Rückzug aus. Der Wert des X1 Carbon.
const SHORT: f64 = 1.0;

/// Weg, Fahrten über Offenes und alle Fahrten, die nicht ganz kurz sind.
fn new_ways(steps: &[Vec<Step>]) -> (f64, usize, usize) {
    let (mut far, mut back, mut all) = (0.0, 0, 0);
    let mut at = [0.0; 2];
    for s in steps.iter().flatten() {
        let mut way = vec![at];
        way.extend(&s.way);
        far += length(&way);
        let long = length(&way) >= SHORT;
        back += usize::from(s.open && long);
        all += usize::from(long);
        at = s.path.beads[s.path.beads.len() - 1].at;
    }
    (far, back, all)
}

#[test]
fn the_nozzle_travels_less() {
    let mut bad = Vec::new();
    for part in models() {
        for supports in [false, true] {
            let name = format!(
                "{}{}",
                part.name,
                if supports { " mit Stützen" } else { "" }
            );
            let mut job = job(part.clone(), "arachne");
            job.settings.set(Support, "enabled", json!(supports));
            job.settings.set(Support, "type", json!("tree"));
            job.settings.set(Process, "seamPosition", json!("aligned"));
            job.settings
                .set(Process, "detectOverhangWall", json!(false));
            let triangles: Vec<Triangle> = job.parts[0].placed().collect();
            let Some((_, _, code)) = old_with_code(&job, &triangles) else {
                return;
            };
            let old = stralar_gcode::read(&code);
            let moves = &old.moves[old.body.clone()];
            let before: f32 = moves
                .iter()
                .filter(|m| !m.prints())
                .map(|m| m.length_xy())
                .sum();
            let pulls = moves.iter().filter(|m| m.extruded < 0.0).count();
            let p = job.params();
            let top = triangles.iter().flatten().map(|p| p[2]).fold(0.0, f32::max);
            let layers = heights(f64::from(top), p.first_layer_height, p.layer_height);
            let cuts = cut(&triangles, &layers, Sample::Middle, &|| false).unwrap();
            let plans = plan(&cuts, &p, &|| false).unwrap();
            let start = Instant::now();
            let steps = order(&plans, &p, &|| false).unwrap();
            let ms = start.elapsed().as_secs_f64() * 1000.0;
            let (now, back, all) = new_ways(&steps);
            println!(
                "{name}: leer alt {before:.0} mm neu {now:.0} mm, Rückzüge alt {pulls} neu {back}, ohne Ausnahme in der Füllung {all}, {ms:.0} ms"
            );
            // Sichtbare Flächen liegen jetzt in fester Reihenfolge, das darf etwas kosten
            if now > 1.1 * f64::from(before) || back > pulls {
                bad.push(name);
            }
        }
    }
    assert!(bad.is_empty(), "{bad:?}");
}
