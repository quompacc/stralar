//! Wände, die ihre Breite an schmale Stellen anpassen.
//!
//! Von außen nach innen: Wo zwei Raupen und dazwischen noch etwas hineinpassen,
//! läuft ein Ring mit normaler Breite. Wo nicht, wird die ganze Dicke auf eine
//! oder zwei Raupen verteilt. So bleibt weder ein Spalt noch wird doppelt gedruckt.

use crate::region::{Region, Spot};
use crate::thin::{Probe, along, dot, far, minus, probe};
use crate::walls::{Shell, Wall, Walls, rings};

/// Grenzen als Vielfaches der Bahnbreite.
///
/// Dünneres lässt sich nicht drucken.
const THINNEST: f64 = 0.25;
/// Schmaler kommt keine Raupe aus der Düse.
const NARROWEST: f64 = 0.5;
/// Bis zu dieser Dicke füllt eine einzelne Raupe die Stelle, darüber zwei.
const SINGLE: f64 = 1.5;
/// Ab dieser Dicke bleibt zwischen zwei Raupen genug Platz für das, was folgt.
const ROOM: f64 = 2.4;

pub fn adaptive(region: &Region, shell: &Shell) -> Walls {
    let mut walls = Vec::new();
    let mut rest = region.clone();
    for i in 0..shell.count {
        let width = shell.width(i);
        let wide = rest.without_narrow(ROOM * width);
        walls.extend(rings(&wide, width / 2.0, i, width));
        // Splitter an Ecken entstehen beim Verkleinern und Vergrößern von selbst
        if !rest.minus(&wide).without_narrow(0.1 * width).is_empty() {
            walls.extend(thin_beads(&rest, &wide, i, width));
        }
        let last = i + 1 == shell.count;
        let inset = if last { width - shell.overlap } else { width };
        rest = wide.grown(-inset.max(0.0));
        if rest.is_empty() {
            break;
        }
    }
    Walls {
        walls,
        inside: rest,
    }
}

/// Raupen für alle Stellen von `rest`, die nicht zu `wide` gehören.
fn thin_beads(rest: &Region, wide: &Region, index: usize, width: f64) -> Vec<Wall> {
    let (mut singles, mut doubles) = (Vec::new(), Vec::new());
    for (run, closed) in probe(rest, ROOM * width, 0.5 * width) {
        for (count, part, closed) in by_count(run, closed, wide, width) {
            if count == 1 {
                singles.push((part, closed));
            } else {
                doubles.push(side_bead(&part, closed, index));
            }
        }
    }
    let mut out = around_the_end(doubles, width);
    out.extend(center_beads(singles, index, width));
    for w in &mut out {
        simplify(w);
    }
    out.retain(|w| w.points.len() > 1);
    out
}

/// Zerlegt eine schmale Strecke dort, wo sich die Zahl der Raupen ändert.
fn by_count(
    run: Vec<Probe>,
    closed: bool,
    wide: &Region,
    width: f64,
) -> Vec<(usize, Vec<Probe>, bool)> {
    let count = |p: &Probe| {
        if p.thickness < THINNEST * width || wide.contains(p.middle()) {
            0
        } else if p.thickness <= SINGLE * width {
            1
        } else {
            2
        }
    };
    let mut parts: Vec<(usize, Vec<Probe>)> = Vec::new();
    for p in run {
        let n = count(&p);
        match parts.last_mut() {
            Some((m, list)) if *m == n => list.push(p),
            _ => parts.push((n, vec![p])),
        }
    }
    // Ein kurzer Wechsel lohnt nicht: Er würde nur eine Raupe zerstückeln
    let mut k = 1;
    while k + 1 < parts.len() {
        let short = far(parts[k].1[0].at, parts[k].1[parts[k].1.len() - 1].at) < 3.0 * width;
        if short && parts[k].0 > 0 && parts[k - 1].0 == parts[k + 1].0 && parts[k - 1].0 > 0 {
            let (_, next) = parts.remove(k + 1);
            let (_, middle) = parts.remove(k);
            parts[k - 1].1.extend(middle.into_iter().chain(next));
        } else {
            k += 1;
        }
    }
    let whole = closed && parts.len() == 1;
    parts
        .into_iter()
        .filter(|(n, _)| *n > 0)
        .map(|(n, p)| (n, p, whole))
        .collect()
}

/// Eine von zwei Raupen: Sie füllt die halbe Dicke auf ihrer Seite.
fn side_bead(part: &[Probe], closed: bool, index: usize) -> Wall {
    Wall {
        points: part
            .iter()
            .map(|p| along(p.at, p.inward, p.thickness / 4.0))
            .collect(),
        widths: part.iter().map(|p| p.thickness / 2.0).collect(),
        index,
        closed,
    }
}

/// Einzelne Raupen auf der Mittellinie. Jede Rippe wurde von beiden Seiten
/// gemessen, gedruckt wird sie nur einmal.
fn center_beads(mut runs: Vec<(Vec<Probe>, bool)>, index: usize, width: f64) -> Vec<Wall> {
    runs.sort_by_key(|(r, closed)| (!closed, std::cmp::Reverse(r.len())));
    let mut out: Vec<Wall> = Vec::new();
    for (run, closed) in runs {
        let mut parts: Vec<Vec<(Spot, f64)>> = vec![Vec::new()];
        for p in &run {
            let at = p.middle();
            let done = out.iter().any(|w| {
                w.pieces()
                    .any(|([a, b], _)| off(at, a, b) < 0.4 * p.thickness.max(width / 2.0))
            });
            if done {
                parts.push(Vec::new());
            } else if let Some(part) = parts.last_mut() {
                part.push((at, p.thickness.max(NARROWEST * width)));
            }
        }
        let whole = closed && parts.len() == 1;
        for part in parts {
            let (points, widths): (Vec<_>, Vec<_>) = part.into_iter().unzip();
            let bead = Wall {
                points,
                widths,
                index,
                closed: whole,
            };
            // Reste zwischen zwei Messpunkten sind keine eigene Rippe
            if bead.length() > 0.5 * width {
                out.push(bead);
            }
        }
    }
    out
}

/// Verbindet zwei Raupen, die am Ende einer Rippe nebeneinander ankommen, zu
/// einer Kehre. Sie folgt der Stirnseite.
fn around_the_end(mut beads: Vec<Wall>, width: f64) -> Vec<Wall> {
    let mut i = 0;
    while i < beads.len() {
        if beads[i].closed {
            i += 1;
            continue;
        }
        let near = |a: &Wall, b: &Wall| {
            let (n, m) = (a.points.len() - 1, b.points.len());
            let (end, start) = (a.points[n], b.points[0]);
            let side = a.widths[n] + b.widths[0];
            // Am selben Ende laufen sie gegeneinander
            let turn =
                n > 0 && m > 1 && dot(minus(end, a.points[n - 1]), minus(b.points[1], start)) < 0.0;
            turn && far(end, start) < side.max(1.2 * width)
        };
        if near(&beads[i], &beads[i]) {
            extend(&mut beads[i], true);
            extend(&mut beads[i], false);
            beads[i].closed = true;
            i += 1;
        } else if let Some(k) =
            (0..beads.len()).find(|k| *k != i && !beads[*k].closed && near(&beads[i], &beads[*k]))
        {
            let mut next = beads[k].clone();
            extend(&mut beads[i], false);
            extend(&mut next, true);
            beads[i].points.append(&mut next.points);
            beads[i].widths.append(&mut next.widths);
            beads.remove(k);
            i -= usize::from(k < i);
        } else {
            i += 1;
        }
    }
    beads
}

/// Zieht ein Ende bis kurz vor die Stirnseite. Die Messung endet um die halbe
/// Dicke davor, die Raupe soll nur ihre halbe Breite Abstand halten.
fn extend(w: &mut Wall, start: bool) {
    let n = w.points.len();
    let (end, before) = if start { (0, 1) } else { (n - 1, n - 2) };
    let d = minus(w.points[end], w.points[before]);
    let length = far(w.points[end], w.points[before]);
    if length > 1e-9 {
        w.points[end] = along(w.points[end], d, w.widths[end] / 2.0 / length);
    }
}

fn off(p: Spot, a: Spot, b: Spot) -> f64 {
    let d = minus(b, a);
    let share = (dot(minus(p, a), d) / dot(d, d).max(1e-12)).clamp(0.0, 1.0);
    far(p, along(a, d, share))
}

/// Lässt Messpunkte weg, die weder den Weg noch die Breite merklich ändern.
fn simplify(w: &mut Wall) {
    const WAY: f64 = 0.005;
    const WIDTH: f64 = 0.01;
    let n = w.points.len();
    if n < 3 {
        return;
    }
    let mut keep = vec![false; n];
    keep[0] = true;
    keep[n - 1] = true;
    let mut open = vec![(0, n - 1)];
    while let Some((from, to)) = open.pop() {
        let (a, b) = (w.points[from], w.points[to]);
        let whole = far(a, b).max(1e-9);
        let worst = (from + 1..to)
            .map(|i| {
                let share = (far(a, w.points[i]) / whole).min(1.0);
                let width = w.widths[from] + (w.widths[to] - w.widths[from]) * share;
                let error = (off(w.points[i], a, b) / WAY).max((w.widths[i] - width).abs() / WIDTH);
                (i, error)
            })
            .max_by(|a, b| a.1.total_cmp(&b.1));
        if let Some((i, error)) = worst.filter(|w| w.1 > 1.0) {
            debug_assert!(error.is_finite());
            keep[i] = true;
            open.extend([(from, i), (i, to)]);
        }
    }
    let mut k = keep.iter();
    w.points.retain(|_| *k.next().unwrap_or(&true));
    let mut k = keep.iter();
    w.widths.retain(|_| *k.next().unwrap_or(&true));
}

#[cfg(test)]
#[path = "adaptive_tests.rs"]
mod tests;
