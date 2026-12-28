//! Jede sichtbare Einstellung muss am fertigen Druck etwas ändern.

mod common;

use common::{boxed, job, printer};
use serde_json::{Value, json};
use stralar_data::{
    Field, FilamentLibrary, Kind,
    Place::{self, Process, Support},
    tabs,
};
use stralar_engine::{Job, Progress, slice};
use stralar_mesh::{Part, Triangle};

/// Eine Platte mit rundem Loch auf vier Beinen, daneben ein Kegel und obenauf ein Klotz: Da
/// kommt alles vor, was eine Einstellung ändern kann.
fn model() -> Vec<Triangle> {
    let mut t = Vec::new();
    for [x, y] in [[-20.0, -15.0], [14.0, -15.0], [-20.0, 9.0], [14.0, 9.0]] {
        t.extend(boxed([x, y, 0.0], [x + 6.0, y + 6.0, 6.0]));
    }
    // Die Platte rund um das Loch, aus Ringstücken bis zum Rand
    let n = 48;
    let at = |i: usize| (i % n) as f32 / n as f32 * std::f32::consts::TAU;
    let inner = |i: usize| [4.0 * at(i).cos(), 4.0 * at(i).sin()];
    let outer = |i: usize| {
        let (s, c) = at(i).sin_cos();
        let far = (20.0 / c.abs().max(1e-6)).min(15.0 / s.abs().max(1e-6));
        [far * c, far * s]
    };
    let mut quad = |q: [[f32; 3]; 4]| {
        let halves = [[q[0], q[1], q[2]], [q[0], q[2], q[3]]];
        t.extend(halves.into_iter().filter(|h| h[0] != h[1] && h[1] != h[2]));
    };
    let (low, high) = (6.0, 11.0);
    let up = |p: [f32; 2], z: f32| [p[0], p[1], z];
    for i in 0..n {
        let (a, b, c, d) = (inner(i), inner(i + 1), outer(i), outer(i + 1));
        quad([up(a, high), up(c, high), up(d, high), up(b, high)]);
        quad([up(a, low), up(b, low), up(d, low), up(c, low)]);
        quad([up(a, low), up(a, high), up(b, high), up(b, low)]);
        quad([up(c, low), up(d, low), up(d, high), up(c, high)]);
    }
    // Kegel mit flachem Dach
    for i in 0..n {
        let p = |i: usize, r: f32, z: f32| [34.0 + r * at(i).cos(), r * at(i).sin(), z];
        quad([
            p(i, 7.0, 0.0),
            p(i + 1, 7.0, 0.0),
            p(i + 1, 2.0, 9.0),
            p(i, 2.0, 9.0),
        ]);
        let (low, high) = ([34.0, 0.0, 0.0], [34.0, 0.0, 9.0]);
        quad([p(i, 7.0, 0.0), low, low, p(i + 1, 7.0, 0.0)]);
        quad([p(i, 2.0, 9.0), p(i + 1, 2.0, 9.0), high, high]);
    }
    // Auf der Platte ein Haken, der wieder über sie ragt, und eine dünne Wand
    t.extend(boxed([10.0, -10.0, 11.0], [18.0, 10.0, 14.0]));
    t.extend(boxed([0.0, -10.0, 14.0], [18.0, 10.0, 15.0]));
    t.extend(boxed([-16.0, -0.35, 11.0], [-8.0, 0.35, 14.0]));
    // Ein U, um dessen Bucht man herumfahren kann
    t.extend(boxed([-30.0, 20.0, 0.0], [-24.0, 50.0, 2.0]));
    t.extend(boxed([-10.0, 20.0, 0.0], [-4.0, 50.0, 2.0]));
    t.extend(boxed([-30.0, 20.0, 0.0], [-4.0, 26.0, 2.0]));
    // Ein Tor, das sich ohne Stütze überspannen lässt
    t.extend(boxed([-20.0, -34.0, 0.0], [-14.0, -28.0, 4.0]));
    t.extend(boxed([-4.0, -34.0, 0.0], [2.0, -28.0, 4.0]));
    t.extend(boxed([-20.0, -34.0, 4.0], [2.0, -28.0, 6.0]));
    // Ein Klotz mit gebrochenen Kanten, der nach hinten und zur Seite überhängt
    let foot = |[dx, dy]: [f32; 2], z: f32| {
        [
            [0.7, 0.0],
            [7.3 + dx, 0.0],
            [8.0 + dx, 0.7],
            [8.0 + dx, 7.3 + dy],
            [7.3 + dx, 8.0 + dy],
            [0.7, 8.0 + dy],
            [0.0, 7.3 + dy],
            [0.0, 0.7],
        ]
        .map(|[x, y]| [10.0 + x, -38.0 + y, z])
    };
    let (a, b) = (foot([0.0, 0.0], 0.0), foot([1.6, 5.2], 4.0));
    for i in 0..8 {
        let n = (i + 1) % 8;
        t.push([a[i], a[n], b[n]]);
        t.push([a[i], b[n], b[i]]);
        if i > 1 {
            t.push([a[0], a[i], a[i - 1]]);
            t.push([b[0], b[i - 1], b[i]]);
        }
    }
    t
}

/// Was dafür eingeschaltet sein muss.
fn needs(key: &str) -> Vec<(Place, &'static str, Value)> {
    let on = |key| vec![(Process, key, json!(true))];
    let pick = |key, value: &str| vec![(Process, key, json!(value))];
    match key {
        "seamSlopeStartHeight" | "seamSlopeMinLength" | "scarfAngleThreshold" => {
            pick("seamSlopeType", "all")
        }
        k if k.starts_with("ironing") => pick("ironingType", "top_surfaces"),
        k if k.starts_with("fuzzySkin") => pick("fuzzySkin", "external"),
        "circleCompensationManualOffset" => on("enableCircleCompensation"),
        "enableCircleCompensation" => {
            vec![(Process, "circleCompensationManualOffset", json!(0.1))]
        }
        "arcFittingTolerance" => on("enableArcFitting"),
        "detectThinWall" | "gapInfillSpeed" => pick("wallGenerator", "classic"),
        k if ["skin", "skeleton", "locked", "infillLock"]
            .iter()
            .any(|s| k.starts_with(s)) =>
        {
            vec![
                (Process, "sparseInfillPattern", json!("locked-zag")),
                (Process, "skinInfillDepth", json!(1.0)),
            ]
        }
        "infillShiftStep" | "alternateInfillAngleStep" => on("alternateInfillAngles"),
        "maxTravelDetourDistance" => on("reduceCrossingWall"),
        "onlyOneWallTop" => vec![(Process, "wallCount", json!(3))],
        "layerTimeSmoothingThreshold" => on("layerTimeSmoothing"),
        "enableHeightSlowdown" => vec![(Process, "slowdownStartHeight", json!(3))],
        k if k.starts_with("slowdown") => vec![
            (Process, "enableHeightSlowdown", json!(true)),
            (Process, "slowdownStartHeight", json!(3)),
            (Process, "slowdownEndHeight", json!(10)),
        ],
        "symmetricInfillYAxis" => vec![(Process, "infillAngle", json!(30))],
        "seamPlacementAwayFromOverhangs" => pick("seamPosition", "back"),
        k if k.starts_with("treeSupport") => vec![(Support, "type", json!("tree"))],
        k if k.starts_with("brim") => vec![
            (Process, "brimWidth", json!(4)),
            (
                Process,
                "brimType",
                json!(if k.starts_with("brimEars") {
                    "ears"
                } else {
                    "full"
                }),
            ),
        ],
        "smallPerimeterSpeed" => vec![(Process, "smallPerimeterThreshold", json!(8))],
        "smallPerimeterThreshold" => vec![(Process, "smallPerimeterSpeed", json!(20))],
        "maxBridgeLength" => vec![(Support, "bridgeNoSupport", json!(true))],
        "skirtHeight" | "skirtDistance" => {
            vec![(Process, "skirtLoops", json!(2))]
        }
        k if k.starts_with("primeTower")
            || [
                "toolBatching",
                "supportInterfaceContactOnly",
                "enablePrimeTower",
                "flushMultiplier",
            ]
            .contains(&k) =>
        {
            vec![
                (Process, "enablePrimeTower", json!(true)),
                (Process, "supportInterfaceFilament", json!(2)),
            ]
        }
        _ => Vec::new(),
    }
}

/// Andere Werte, die ein Mensch wählen könnte.
fn others(f: &Field, now: &Value) -> Vec<Value> {
    match f.kind {
        Kind::Switch => vec![json!(!now.as_bool().unwrap_or(false))],
        Kind::Choice => {
            let all = f.options.iter().map(|o| json!(o.0));
            all.filter(|v| v != now).collect()
        }
        Kind::Filament => vec![json!(2)],
        Kind::Number => {
            let v = now.as_f64().unwrap_or(0.0);
            let step = f.step.unwrap_or(1.0);
            let (min, max) = (f.min.unwrap_or(0.0), f.max.unwrap_or(f64::MAX));
            let near = [v + step * 6.0, v - step * 4.0, v + step, v + step * 30.0];
            near.into_iter()
                .chain([v * 2.0, v / 2.0])
                .map(|v| v.clamp(min, max))
                .map(|v| if step >= 1.0 { v.round() } else { v })
                .filter(|o| (o - v).abs() > 1e-9)
                .map(|v| json!(v))
                .collect()
        }
    }
}

fn base() -> Job {
    let mut j = job(printer("bbl-x1-carbon-0.4"));
    // Schnelles Material, sonst bremst es, bevor eine Einstellung zählt
    let library = FilamentLibrary::get();
    j.slots[0].filament = library.find("Bambu Lab", "PLA Basic").unwrap();
    j.slots[1].filament = library.find("Generic", "PETG").unwrap();
    let mut part = Part::new("Alles".into(), model());
    part.at = [128.0, 128.0];
    j.parts = vec![part];
    j.settings.set(Support, "enabled", json!(true));
    j
}

/// Nur was der Drucker tut, ohne Bemerkungen.
fn code(j: &Job) -> Result<String, String> {
    let s = slice(j, &Progress::default()).map_err(|e| e.to_string())?;
    if !s.problems.is_empty() {
        return Err(format!("{:?}", s.problems));
    }
    let real = |l: &&str| !l.starts_with(';') && !l.starts_with("M73");
    Ok(s.gcode.lines().filter(real).collect::<Vec<_>>().join("\n"))
}

/// Was an einer Einstellung nicht stimmt.
fn wrong(f: &Field, plain: &str) -> Vec<String> {
    let mut bad = Vec::new();
    let with = |more: Option<&Value>| {
        let mut j = base();
        if f.key == "spiralMode" {
            // Eine Vase geht nur aus einem Stück
            let block = boxed([-10.0, -10.0, 0.0], [10.0, 10.0, 8.0]);
            j.parts[0] = Part::new("Klotz".into(), block);
            j.parts[0].at = [128.0, 128.0];
        }
        if f.key == "printSequence" {
            // Eine Reihenfolge gibt es erst ab zwei Teilen
            let block = |y| {
                let mut p = Part::new("Klotz".into(), boxed([0.0; 3], [10.0, 10.0, 8.0]));
                p.at = [128.0, y];
                p
            };
            j.parts = vec![block(200.0), block(50.0)];
        }
        for (place, key, value) in needs(&f.key) {
            j.settings.set(place, key, value);
        }
        if let Some(v) = more {
            j.settings.set(f.place, &f.key, v.clone());
        }
        j
    };
    let before = with(None);
    let first =
        if needs(&f.key).is_empty() && !["spiralMode", "printSequence"].contains(&f.key.as_str()) {
            plain.to_owned()
        } else {
            match code(&before) {
                Ok(c) => c,
                Err(e) => return vec![format!("{}: vorher {e}", f.key)],
            }
        };
    let now = before.settings.get(f.place, &f.key).clone();
    let (mut works, mut same) = (false, Vec::new());
    for value in others(f, &now) {
        match code(&with(Some(&value))) {
            Ok(c) if c == first => same.push(value),
            Ok(_) => works = true,
            Err(e) => bad.push(format!("{} = {value}: {e}", f.key)),
        }
        if works && f.kind != Kind::Choice {
            break;
        }
    }
    // Bei einer Auswahl muss jede Möglichkeit etwas anderes sein
    if !works || f.kind == Kind::Choice && !same.is_empty() {
        bad.push(format!(
            "{} ({}) war {now}: {same:?} ändert nichts",
            f.key, f.name
        ));
    }
    bad
}

/// Verteilt die Arbeit an allen Einstellungen auf mehrere Fäden.
fn for_all(work: impl Fn(&Field) -> Vec<String> + Sync) -> Vec<String> {
    let groups = tabs().iter().flat_map(|t| &t.groups);
    let all: Vec<&Field> = groups.flat_map(|g| &g.fields).collect();
    std::thread::scope(|scope| {
        let hands: Vec<_> = all
            .chunks(all.len().div_ceil(6))
            .map(|part| scope.spawn(|| part.iter().flat_map(|f| work(f)).collect::<Vec<_>>()))
            .collect();
        hands.into_iter().flat_map(|h| h.join().unwrap()).collect()
    })
}

#[test]
fn every_setting_changes_the_print() {
    let plain = code(&base()).unwrap();
    let bad = for_all(|f| wrong(f, &plain));
    assert!(bad.is_empty(), "{}\n{}", bad.len(), bad.join("\n"));
}

/// Was die Oberfläche ausblendet, ändert am Druck wirklich nichts.
#[test]
fn a_waiting_setting_changes_nothing() {
    let mut bases = [base(), base()];
    // Einmal mit Stützen und einmal ohne, dazu alles aus, woran etwas hängen kann
    bases[1].settings.set(Support, "enabled", json!(false));
    for b in &mut bases {
        for (key, off) in [
            ("ironingType", json!("no_ironing")),
            ("fuzzySkin", json!("none")),
            ("seamSlopeType", json!("none")),
            ("wallGenerator", json!("arachne")),
            ("sparseInfillPattern", json!("grid")),
            ("brimWidth", json!(0)),
        ] {
            b.settings.set(Process, key, off);
        }
        for key in [
            "enableCircleCompensation",
            "enableArcFitting",
            "alternateInfillAngles",
            "reduceCrossingWall",
            "layerTimeSmoothing",
            "enableHeightSlowdown",
            "detectOverhangWall",
            "enableOverhangSpeed",
            "enablePrimeTower",
        ] {
            b.settings.set(Process, key, json!(false));
        }
    }
    let plain = bases.each_ref().map(|b| code(b).unwrap());
    let waits = std::sync::atomic::AtomicUsize::new(0);
    let bad = for_all(|f| {
        let mut bad = Vec::new();
        for (b, plain) in bases.iter().zip(&plain) {
            if b.settings.waits_for(f, false).is_none() {
                continue;
            }
            waits.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            // Der erste und der letzte Wert genügen, der Weg im Rechner ist derselbe
            let values = others(f, b.settings.get(f.place, &f.key));
            for v in values.first().into_iter().chain(values.last()) {
                let mut j = b.clone();
                j.settings.set(f.place, &f.key, v.clone());
                if code(&j).as_ref() != Ok(plain) {
                    bad.push(format!("{} = {v} ändert doch etwas", f.key));
                }
            }
        }
        bad
    });
    assert!(bad.is_empty(), "{}\n{}", bad.len(), bad.join("\n"));
    assert!(waits.into_inner() > 60);
}
