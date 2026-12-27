//! Füllmuster, die nicht aus geraden Durchgängen bestehen.

use crate::infill::{Line, turned};
use crate::region::{Region, Spot};
use std::collections::{BTreeMap, BTreeSet};
use std::f64::consts::{PI, TAU};

/// Setzt Stücke zusammen, die sich an den Enden berühren.
fn trails(pieces: Vec<Line>) -> Vec<Line> {
    let key = |p: Spot| p.map(|v| (v * 1000.0).round() as i64);
    let mut ends: BTreeMap<[i64; 2], Vec<usize>> = BTreeMap::new();
    for (i, p) in pieces.iter().enumerate() {
        for e in [p[0], p[p.len() - 1]] {
            ends.entry(key(e)).or_default().push(i);
        }
    }
    let mut used = vec![false; pieces.len()];
    let mut out = Vec::new();
    for first in 0..pieces.len() {
        if std::mem::replace(&mut used[first], true) {
            continue;
        }
        let mut trail = pieces[first].clone();
        // Erst am Ende weiter, dann umgedreht am Anfang
        for _ in 0..2 {
            while let Some(next) = trail
                .last()
                .and_then(|p| ends[&key(*p)].iter().find(|i| !used[**i]))
            {
                used[*next] = true;
                let mut p = pieces[*next].clone();
                if key(p[0]) != key(trail[trail.len() - 1]) {
                    p.reverse();
                }
                trail.extend(p.into_iter().skip(1));
            }
            trail.reverse();
        }
        out.push(trail);
    }
    out
}

/// Größter Fehler, mit dem eine Welle durch gerade Stücke ersetzt wird.
const CHORD: f64 = 0.02;

/// Mittlerer Abstand der Wellen in Einheiten der Formel: Eine Gyroid mit der Periode
/// 2π hat 0,492 Fläche je Raum, ein Schnitt im Mittel π/4 davon als Länge.
const APART: f64 = 2.588;

/// Schnitt durch die Gyroid-Fläche sin x cos y + sin y cos z + sin z cos x = 0.
/// Je Höhe laufen die Wellen längs oder quer, je nachdem, wo sie flacher sind.
pub fn gyroid(region: &Region, width: f64, density: f64, z: f64) -> Vec<Line> {
    let Some((min, max)) = region.bounds() else {
        return Vec::new();
    };
    let scale = width / density.min(1.0) / APART;
    let (sz, cz) = (z / scale).sin_cos();
    // Nur in dieser Richtung hat die Gleichung überall eine Lösung
    let upright = sz.abs() >= cz.abs();
    // Aufgelöst nach der Achse quer zur Welle: a·sin(v) + b·cos(v) = c
    let across = |u: f64| -> (f64, f64) {
        let (s, c) = u.sin_cos();
        let (a, b, k) = if upright {
            // u ist y, v ist x: sin x·cos y + cos x·sin z = −sin y·cos z
            (c, sz, -s * cz)
        } else {
            // u ist x, v ist y: sin y·cos z + cos y·sin x = −sin z·cos x
            (cz, s, -sz * c)
        };
        let r = a.hypot(b).max(1e-12);
        (b.atan2(a), (k / r).clamp(-1.0, 1.0).asin())
    };
    let step = (8.0 * CHORD / scale).sqrt().clamp(0.05, 0.6);
    let (along, over) = if upright { (1, 0) } else { (0, 1) };
    let from = (min[along] / scale / step).floor() as i64;
    let to = (max[along] / scale / step).ceil() as i64;
    let first = (min[over] / scale / TAU).floor() as i64 - 1;
    let last = (max[over] / scale / TAU).ceil() as i64 + 1;
    let mut paths: Vec<Vec<Spot>> = Vec::new();
    for second in [false, true] {
        // Eine Lösung verfolgen, ohne an der Sprungstelle des Winkels abzureißen
        let mut wave: Vec<(f64, f64)> = Vec::with_capacity((to - from + 1).max(0) as usize);
        for i in from..=to {
            let u = i as f64 * step;
            let (phase, asin) = across(u);
            let v = if second { PI - asin } else { asin } - phase;
            let near = wave
                .last()
                .map_or(v.rem_euclid(TAU), |(_, w): &(f64, f64)| {
                    v + ((w - v) / TAU).round() * TAU
                });
            wave.push((u, near));
        }
        for k in first..=last {
            paths.push(
                wave.iter()
                    .map(|(u, v)| {
                        let (u, v) = (u * scale, (v + k as f64 * TAU) * scale);
                        if upright { [v, u] } else { [u, v] }
                    })
                    .collect(),
            );
        }
    }
    region.clip_lines(&paths)
}

/// Sechseckige Waben auf einem festen Raster über der Platte, in jeder Schicht gleich.
pub fn honeycomb(region: &Region, width: f64, density: f64, angle: f64) -> Vec<Line> {
    let side = (width * 2.0 / 3f64.sqrt() / density.min(1.0)).max(width);
    let (column, row) = (3f64.sqrt() * side, 1.5 * side);
    let (mut min, mut max) = ([f64::MAX; 2], [f64::MIN; 2]);
    for p in region.loops().flatten().map(|p| turned(p, -angle)) {
        for k in 0..2 {
            min[k] = min[k].min(p[k]);
            max[k] = max[k].max(p[k]);
        }
    }
    // Ecken auf einem Raster aus halben Spalten und halben Seiten zählen, so
    // sind gemeinsame Seiten zweier Waben genau gleich
    let corners = [(1i64, 1i64), (0, 2), (-1, 1), (-1, -1), (0, -2), (1, -1)];
    let mut sides = BTreeSet::new();
    for j in (min[1] / row).floor() as i64 - 1..=(max[1] / row).ceil() as i64 + 1 {
        for i in (min[0] / column).floor() as i64 - 1..=(max[0] / column).ceil() as i64 + 1 {
            let at = (2 * i + j.rem_euclid(2), 3 * j);
            for k in 0..6 {
                let c = |k: usize| {
                    let c = corners[k % 6];
                    (at.0 + c.0, at.1 + c.1)
                };
                let (a, b) = (c(k), c(k + 1));
                sides.insert((a.min(b), a.max(b)));
            }
        }
    }
    let spot = |(x, y): (i64, i64)| turned([x as f64 * column / 2.0, y as f64 * side / 2.0], angle);
    let paths: Vec<Vec<Spot>> = sides
        .into_iter()
        .map(|(a, b)| vec![spot(a), spot(b)])
        .collect();
    trails(region.clip_lines(&paths))
}

/// Gerade Linien, die nach einer Weile die Richtung um 90° wechseln. Dazwischen bekommen
/// sie Zacken, deren Flanken von Schicht zu Schicht wachsen. Treffen sie sich, laufen die
/// Linien in der anderen Richtung durch. So liegt immer Material auf Material.
pub fn crosshatch(region: &Region, width: f64, density: f64, angle: f64, z: f64) -> Vec<Line> {
    // Die Zacken brauchen im Mittel die Hälfte mehr. Sie nehmen die halbe Höhe ein
    let gap = (1.25 * width / density.min(1.0)).max(width);
    let (mut min, mut max) = ([f64::MAX; 2], [f64::MIN; 2]);
    for p in region.loops().flatten().map(|p| turned(p, -angle)) {
        for k in 0..2 {
            min[k] = min[k].min(p[k]);
            max[k] = max[k].max(p[k]);
        }
    }
    if min[0] > max[0] {
        return Vec::new();
    }
    // Gerade, dann Übergang, beides so hoch wie der Abstand. Danach dasselbe quer
    let at = (z / gap).rem_euclid(4.0);
    let (turned_yet, at) = (at >= 2.0, at % 2.0);
    let change = (at - 1.0).max(0.0);
    let upright = turned_yet != (change > 0.5);
    let high = change.min(1.0 - change) * gap;
    let (along, across) = if upright { (1, 0) } else { (0, 1) };
    let cell = |v: f64| (v / gap).floor() as i64;
    let first = cell(min[along]) - 1;
    let columns = first..=cell(max[along]) + 1;
    let paths: Vec<Line> = (cell(min[across]) - 1..=cell(max[across]) + 1)
        .map(|row| {
            let mut line = Vec::new();
            for c in columns.clone() {
                // Nachbarn zacken gegeneinander, ihre Flanken liegen in einer Linie
                let side = if (row + c).rem_euclid(2) == 0 {
                    1.0
                } else {
                    -1.0
                };
                let v = (row as f64 + 0.5) * gap + side * high;
                for u in [c, c + 1] {
                    let u = (u as f64 + 0.5) * gap;
                    line.push(turned(if upright { [v, u] } else { [u, v] }, angle));
                }
            }
            if high < 1e-9 {
                line = vec![line[0], line[line.len() - 1]];
            }
            line
        })
        .collect();
    region.clip_lines(&paths)
}
