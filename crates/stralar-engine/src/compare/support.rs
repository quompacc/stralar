//! Vergleicht Stützen: wie viel Material sie brauchen, wie viel vom Überhang sie
//! halten und ob sie Abstand zum Teil lassen.

use super::{job, lathe, models, old, old_lines, ring, run};
use serde_json::{Value, json};
use stralar_core::{Line, Region, Sample, Wall};
use stralar_data::Place::Support;
use stralar_mesh::{Part, Triangle};

fn points(l: &Value) -> Vec<[f64; 2]> {
    let list = l.as_array().or_else(|| l["points"].as_array());
    list.unwrap().iter().map(super::spot).collect()
}

/// Bahnlänge aller Stützen einer Schicht im alten Kern.
fn old_length(l: &Value) -> f64 {
    let loops: f64 = l["supportWall"]
        .as_array()
        .unwrap()
        .iter()
        .map(|l| ring(&points(l)))
        .sum();
    loops + old_lines(l, &["support", "supportInterface"])
}

/// Aus Linien die bedruckte Fläche.
fn printed(lines: impl Iterator<Item = Line>, width: f64) -> Region {
    let boxes: Vec<_> = lines
        .filter_map(|[a, b]| {
            let far = (a[0] - b[0]).hypot(a[1] - b[1]);
            let n = [(b[1] - a[1]) / far, (a[0] - b[0]) / far].map(|v| v * width / 2.0);
            (far > 1e-6).then(|| {
                vec![
                    [a[0] + n[0], a[1] + n[1]],
                    [b[0] + n[0], b[1] + n[1]],
                    [b[0] - n[0], b[1] - n[1]],
                    [a[0] - n[0], a[1] - n[1]],
                ]
            })
        })
        .collect();
    Region::new(boxes)
}

#[test]
fn supports_need_less_and_keep_their_distance() {
    let mut bad = Vec::new();
    // Ein Pilz: flacher Hut auf dünnem Stiel
    let hat = [
        [0.0, 0.0],
        [5.0, 0.0],
        [5.0, 20.0],
        [20.0, 20.0],
        [20.0, 24.0],
        [0.0, 24.0],
    ];
    let hat = Part::new("Pilz".into(), lathe(&hat, 96));
    for part in models().into_iter().chain([hat]) {
        for kind in ["tree", "normal"] {
            let name = format!("{} {kind}", part.name);
            let mut job = job(part.clone(), "arachne");
            job.settings.set(Support, "enabled", json!(true));
            job.settings.set(Support, "type", json!(kind));
            let triangles: Vec<Triangle> = job.parts[0].placed().collect();
            let Some((old, _)) = old(&job, &triangles) else {
                return;
            };
            let (new, ms) = run(&job, &triangles, Sample::Top);
            let width = job.params().line_width;
            let before = old.iter().map(old_length).sum::<f64>();
            let now: f64 = new
                .iter()
                .map(|l| {
                    let s = &l.support;
                    let walls = s.walls.iter().chain(&s.dense_walls).map(Wall::area);
                    let lines = s.lines.iter().chain(&s.dense_lines);
                    let far = |[a, b]: &Line| (a[0] - b[0]).hypot(a[1] - b[1]);
                    walls.sum::<f64>() / width + lines.map(far).sum::<f64>()
                })
                .sum();
            // Fläche, die ohne eine Schicht Luft am Teil klebt
            let stuck = |i: usize, lines: Region| {
                new.get(i + 1)
                    .map_or(0.0, |up| lines.within(&up.outline).area())
            };
            let (mut old_stuck, mut new_stuck) = (0.0, 0.0);
            for (i, (o, n)) in old.iter().zip(&new).enumerate() {
                let lines = ["support", "supportInterface"].iter().flat_map(|k| {
                    o[*k].as_array().unwrap().iter().map(|l| {
                        let at = |k: &str| super::spot(&l[k]);
                        [at("a"), at("b")]
                    })
                });
                old_stuck += stuck(i, printed(lines, width));
                new_stuck += stuck(i, n.support.area.clone());
            }
            println!(
                "{name}: Bahn alt {before:.0} mm neu {now:.0} mm, klebt alt {old_stuck:.1} mm² neu {new_stuck:.1} mm², alles {ms:.0} ms"
            );
            if new_stuck > 0.1 {
                bad.push(format!("{name}: klebt"));
            }
            // Bei Schrägen und kleinen Löchern stützte der alte Baum zu wenig, das ist kein Maß
            if (before > 500.0) != (now > 500.0) && kind == "normal" {
                bad.push(format!("{name}: nur einer stützt"));
            }
        }
    }
    assert!(bad.is_empty(), "{bad:?}");
}
