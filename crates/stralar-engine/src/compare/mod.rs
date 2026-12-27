//! Misst den neuen Kern Schicht für Schicht am alten.
//!
//! Drei Fehler des alten Kerns sind bekannt und werden hier umgangen:
//! - Ringförmige Brücken füllte er samt dem Loch in der Mitte. Kein Modell hier hat eine.
//! - Mit Elefantenfuß-Ausgleich lag die Füllung der ersten Schicht auf der Wand.
//! - An manchen glatten Kanten druckte er eine Lückenlinie, wo keine Lücke ist. Der
//!   neue darf deshalb weniger Lückenlinien haben, aber nicht mehr.
//!
//! Eigene Modelle: `STRALAR_TEILE=<ordner> cargo test -p stralar-engine compare -- --nocapture`

mod support;
mod times;
mod walls;
mod ways;

use crate::{Job, Slot, find_engine};
use serde_json::{Value, json};
use std::process::Command;
use std::time::Instant;
use stralar_core::{LayerPlan, Line, Params, Region, Sample, cut, heights, plan};
use stralar_data::{FilamentLibrary, Place::Process, Plate, Settings, printers, processes};
use stralar_mesh::{Part, Triangle, load_stl, write_stl};

/// Rotationskörper aus einem Umriss (Radius, Höhe), gegen den Uhrzeigersinn.
fn lathe(profile: &[[f32; 2]], n: usize) -> Vec<Triangle> {
    let at = |p: [f32; 2], i: usize| {
        let a = (i % n) as f32 / n as f32 * std::f32::consts::TAU;
        [p[0] * a.cos(), p[0] * a.sin(), p[1]]
    };
    let mut out = Vec::new();
    for k in 0..profile.len() {
        let (a, b) = (profile[k], profile[(k + 1) % profile.len()]);
        for i in 0..n {
            let q = [at(a, i), at(a, i + 1), at(b, i + 1), at(b, i)];
            out.push([q[0], q[1], q[2]]);
            out.push([q[0], q[2], q[3]]);
        }
    }
    out.retain(|t| t[0] != t[1] && t[1] != t[2] && t[2] != t[0]);
    out
}

fn models() -> Vec<Part> {
    let mut out = vec![
        // Rohr
        (
            "Rohr",
            vec![[6.0, 0.0], [12.0, 0.0], [12.0, 15.0], [6.0, 15.0]],
        ),
        // Schräg nach außen, dann schräg nach innen
        (
            "Kreisel",
            vec![
                [0.0, 0.0],
                [6.0, 0.0],
                [16.0, 10.0],
                [9.0, 18.0],
                [0.0, 18.0],
            ],
        ),
    ]
    .into_iter()
    .map(|(name, p)| Part::new(name.into(), lathe(&p, 96)))
    .collect::<Vec<_>>();
    if let Some(folder) = std::env::var_os("STRALAR_TEILE") {
        let mut files: Vec<_> = std::fs::read_dir(folder)
            .unwrap()
            .map(|f| f.unwrap().path())
            .filter(|p| p.extension().is_some_and(|e| e == "stl"))
            .collect();
        files.sort();
        for f in files {
            let mesh = load_stl(&std::fs::read(&f).unwrap()).unwrap();
            let name = f.file_stem().unwrap().to_string_lossy().into_owned();
            out.push(Part::new(name, mesh));
        }
    }
    out
}

fn job(mut part: Part, generator: &str) -> Job {
    let printer = printers()
        .iter()
        .find(|p| p.id == "bbl-x1-carbon-0.4")
        .unwrap();
    let process = processes()
        .iter()
        .find(|p| Some(&p.id) == printer.default_process_id.as_ref())
        .unwrap();
    part.at = [printer.bed_size.x / 2.0, printer.bed_size.y / 2.0];
    let mut settings = Settings::new(process);
    // Nur vergleichen, was beide gleich machen sollen
    settings.set(Process, "wallGenerator", json!(generator));
    settings.set(Process, "minimumSparseInfillArea", json!(0));
    settings.set(Process, "elefantFootCompensation", json!(0));
    settings.set(Process, "onlyOneWallTop", json!(false));
    Job {
        printer,
        plate: Plate::Textured,
        process,
        settings,
        slots: vec![Slot {
            filament: FilamentLibrary::get().find("Generic", "PLA").unwrap(),
            color: [0; 3],
        }],
        model_slot: 0,
        parts: vec![part],
    }
}

/// Was der alte Kern geplant hat, und wie lange er dafür brauchte.
fn old(job: &Job, triangles: &[Triangle]) -> Option<(Vec<Value>, f64)> {
    old_with_code(job, triangles).map(|(layers, ms, _)| (layers, ms))
}

/// Wie [`old`], dazu der fertige G-Code.
fn old_with_code(job: &Job, triangles: &[Triangle]) -> Option<(Vec<Value>, f64, String)> {
    let engine = find_engine()?;
    let dir = std::env::temp_dir().join(format!(
        "stralar-vergleich-{}-{:?}",
        std::process::id(),
        std::thread::current().id()
    ));
    std::fs::create_dir_all(&dir).unwrap();
    let model = dir.join("teil.stl");
    std::fs::write(&model, write_stl(triangles)).unwrap();
    let order = job
        .to_json(&model.to_string_lossy(), &dir.to_string_lossy())
        .unwrap();
    std::fs::write(dir.join("auftrag.json"), order.to_string()).unwrap();
    let done = Command::new(engine)
        .arg("--job")
        .arg(dir.join("auftrag.json"))
        .output()
        .unwrap();
    assert!(done.status.success());
    let read = |name: &str| -> Value {
        serde_json::from_slice(&std::fs::read(dir.join(name)).unwrap()).unwrap()
    };
    let mut preview = read("vorschau.json");
    let times = read("slice-profile.json");
    let ms = ["slice_layers_ms", "toolpath_ms", "merge_toolpaths_ms"]
        .iter()
        .filter_map(|k| times["phases"][k].as_f64())
        .sum();
    let code = std::fs::read_to_string(dir.join("druck.gcode")).unwrap();
    std::fs::remove_dir_all(&dir).unwrap();
    let Value::Array(layers) = preview["layers"].take() else {
        panic!("no layers")
    };
    Some((layers, ms, code))
}

fn spot(v: &Value) -> [f64; 2] {
    [v["x"].as_f64().unwrap(), v["y"].as_f64().unwrap()]
}

fn length(p: &[[f64; 2]]) -> f64 {
    p.windows(2)
        .map(|w| (w[0][0] - w[1][0]).hypot(w[0][1] - w[1][1]))
        .sum()
}

/// Länge eines geschlossenen Zuges.
fn ring(l: &[[f64; 2]]) -> f64 {
    length(l) + length(&[l[0], l[l.len() - 1]])
}

fn old_lines(layer: &Value, keys: &[&str]) -> f64 {
    keys.iter()
        .flat_map(|k| layer[k].as_array().unwrap())
        .map(|l| length(&[spot(&l["a"]), spot(&l["b"])]))
        .sum()
}

fn old_loops(layer: &Value, key: &str) -> Vec<Vec<[f64; 2]>> {
    layer[key]
        .as_array()
        .unwrap()
        .iter()
        .map(|l| l["points"].as_array().unwrap().iter().map(spot).collect())
        .collect()
}

fn new_lines<'a>(lists: impl IntoIterator<Item = &'a Vec<Line>>) -> f64 {
    lists.into_iter().flatten().map(|l| length(l)).sum()
}

fn run(job: &Job, triangles: &[Triangle], sample: Sample) -> (Vec<LayerPlan>, f64) {
    let p = Params {
        // Der alte Kern verbindet Linien erst später, beim Schreiben des G-Codes
        link: 0.0,
        under_ceiling: 0.8,
        ..job.params()
    };
    let start = Instant::now();
    let top = triangles.iter().flatten().map(|p| p[2]).fold(0.0, f32::max);
    let layers = heights(f64::from(top), p.first_layer_height, p.layer_height);
    let cuts = cut(triangles, &layers, sample, &|| false).unwrap();
    let plan = plan(&cuts, &p, &|| false).unwrap();
    (plan, start.elapsed().as_secs_f64() * 1000.0)
}

#[test]
fn the_new_core_matches_the_old_one() {
    let mut bad = Vec::new();
    for part in models() {
        let name = part.name.clone();
        let job = job(part, "classic");
        let triangles: Vec<Triangle> = job.parts[0].placed().collect();
        let Some((old, old_ms)) = old(&job, &triangles) else {
            return;
        };
        let (new, new_ms) = run(&job, &triangles, Sample::Top);
        let n = old.len().min(new.len());
        println!(
            "\n{name}: {} Dreiecke, Schichten alt {} neu {}, Zeit alt {old_ms:.0} ms neu {new_ms:.0} ms",
            triangles.len(),
            old.len(),
            new.len()
        );
        // Der alte Kern lässt eine angefangene letzte Schicht immer weg
        if new.len().abs_diff(old.len()) > 1 {
            bad.push(format!(
                "{name}: {} statt {} Schichten",
                new.len(),
                old.len()
            ));
        }
        let (mut worst, mut sums) = ((0.0, 0), [[0.0; 2]; 4]);
        for i in 0..n {
            let (o, w) = (&old[i], &new[i]);
            let outline = Region::new(old_loops(o, "contours"));
            let off = outline.minus(&w.outline).area() + w.outline.minus(&outline).area();
            // Der alte Kern rundet auf 0,01 mm, das zählt entlang des ganzen Randes
            let edge: f64 = w.outline.loops().map(|l| ring(&l)).sum();
            let off = off / edge.max(1.0);
            if off > worst.0 {
                worst = (off, i);
            }
            let pairs = [
                [
                    old_loops(o, "perimeters").iter().map(|l| ring(l)).sum(),
                    w.walls.iter().map(|w| w.length()).sum(),
                ],
                [
                    old_lines(o, &["sparseInfill"]),
                    new_lines(w.sparse.iter().map(|f| &f.lines)),
                ],
                [
                    old_lines(o, &["solidInfill", "bridge"]),
                    new_lines(w.solid.iter().chain(&w.top).chain([&w.bridge])),
                ],
                [old_lines(o, &["gapFill"]), new_lines([&w.gaps])],
            ];
            for (s, p) in sums.iter_mut().zip(pairs) {
                s[0] += p[0];
                s[1] += p[1];
            }
        }
        println!(
            "  Umriss: im Mittel höchstens {:.4} mm daneben, Schicht {}",
            worst.0, worst.1
        );
        let all: f64 = sums.iter().map(|s| s[0]).sum();
        for (what, [a, b]) in ["Wände", "Füllung", "Voll", "Lücken"].iter().zip(sums) {
            println!(
                "  {what:<8} alt {a:>10.0} mm  neu {b:>10.0} mm  {:+.2} %",
                (b / a.max(1e-9) - 1.0) * 100.0
            );
            // Winzige Mengen dürfen stärker schwanken
            let off = if *what == "Lücken" {
                b - a
            } else {
                (a - b).abs()
            };
            if off > 0.01 * a + 0.002 * all {
                bad.push(format!("{name}: {what} alt {a:.0} neu {b:.0}"));
            }
        }
        if worst.0 > 0.005 {
            bad.push(format!("{name}: Umriss {worst:?}"));
        }
    }
    assert!(bad.is_empty(), "\n{}", bad.join("\n"));
}
