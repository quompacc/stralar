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
/// Kleinere Verdickungen gelten als Teil der schmalen Stellen ringsum.
const KNOT: f64 = 5.0;
/// Abstand der Messpunkte und etwas Spielraum: So viel früher als nötig kann eine Messung
/// enden, in Bahnbreiten.
const STEP: f64 = 0.6;
/// Schmalere Löcher zwischen Raupen schließen sich beim Drucken von selbst. Der erste echte
/// Druck zeigte Schlitze, wo 0,15 mm offen geblieben waren.
const HOLE: f64 = 0.2;

/// Jedes Stück wird für sich gerechnet. Sie beeinflussen sich nicht, und bei Tausenden Zweigen
/// einer Stütze wäre jedes gegen jedes zu langsam.
pub fn adaptive(region: &Region, shell: &Shell) -> Walls {
    let each = region.islands();
    let each: Vec<Walls> = each.iter().map(|r| island(r, shell)).collect();
    Walls {
        inside: Region::all(each.iter().map(|w| &w.inside)),
        plugs: each.iter().flat_map(|w| w.plugs.clone()).collect(),
        walls: each.into_iter().flat_map(|w| w.walls).collect(),
    }
}

fn island(region: &Region, shell: &Shell) -> Walls {
    let (mut walls, mut plugs) = (Vec::new(), Vec::new());
    let mut rest = region.clone();
    for i in 0..shell.count {
        let width = shell.width(i);
        let wide = wide_parts(&rest, width);
        let mut round = rings(&wide, width / 2.0, i, width);
        // Das Verkleinern und Vergrößern läuft an engen Ecken etwas über den Rand hinaus
        round.iter_mut().for_each(|w| pull_in(w, &rest));
        walls.extend(round);
        // Splitter an Ecken entstehen beim Verkleinern und Vergrößern von selbst
        let thin = rest.minus(&wide).without_narrow(0.1 * width);
        if !thin.is_empty() {
            let beads = thin_beads(&rest, &wide, i, width);
            // Zu dünne Rippen fallen ganz weg, statt Klümpchen zu geben. Gemessen am Ganzen,
            // sonst verschwänden auch schmale Reste neben einer breiten Stelle.
            let real = rest.without_narrow(THINNEST * width).within(&thin);
            let holes = holes(&real, &beads, width);
            walls.extend(beads);
            plugs.extend(holes.iter().filter_map(|h| plug(h, i, width)));
        }
        let last = i + 1 == shell.count;
        let inset = if last { width - shell.overlap } else { width };
        rest = wide.grown(-inset.max(0.0));
        if rest.is_empty() {
            break;
        }
    }
    // Ein Stück ohne jede Bahn fehlte in dieser Schicht, und was darauf steht, schwebte.
    // Spitzen sind manchmal dünner, als eine Bahn breit ist
    if walls.is_empty() {
        walls.append(&mut plugs);
    }
    if walls.is_empty() && region.area() > (THINNEST * shell.outer).powi(2) {
        walls.extend(plug(region, 0, shell.outer));
    }
    Walls {
        walls,
        plugs,
        inside: rest,
    }
}

/// Was breit genug für zwei Raupen und mehr ist. Eine kleine Verdickung an einer
/// Abzweigung zählt nicht: Ein Ring darin wäre zu eng, und die Bahnen brächen dort ab.
fn wide_parts(rest: &Region, width: f64) -> Region {
    let wide = rest.without_narrow(ROOM * width);
    let small = |r: &Region| {
        r.bounds()
            .is_some_and(|(a, b)| (b[0] - a[0]).max(b[1] - a[1]) < KNOT * width)
    };
    let (knots, mut good): (Vec<_>, Vec<_>) = wide.islands().into_iter().partition(small);
    if knots.is_empty() {
        return wide;
    }
    let thin = rest.minus(&wide).without_narrow(NARROWEST * width);
    good.extend(knots.into_iter().filter(|k| {
        // Steht sie für sich, bekommt sie ihren Ring
        k.grown(0.1 * width).within(&thin).is_empty()
    }));
    Region::all(&good)
}

/// Stellen, die keine der Raupen erreicht und die groß genug zum Füllen sind.
fn holes(thin: &Region, beads: &[Wall], width: f64) -> Vec<Region> {
    let covered: Vec<Region> = beads
        .iter()
        .flat_map(Wall::pieces)
        .map(|([a, b], [v, w])| trace(a, b, v / 2.0, w / 2.0))
        .collect();
    let left = thin.minus(&Region::all(&covered));
    let left = left.without_narrow(HOLE * width);
    let islands = left.islands().into_iter();
    islands
        .filter(|h| h.area() > (HOLE * width).powi(2) * 2.0)
        .collect()
}

/// Fläche einer Raupe von `a` nach `b` mit den halben Breiten `r` und `s`.
pub(crate) fn trace(a: Spot, b: Spot, r: f64, s: f64) -> Region {
    let d = minus(b, a);
    let turn = d[1].atan2(d[0]);
    let arc = |at: Spot, r: f64, from: f64| {
        (0..=6).map(move |k| {
            let angle = from + f64::from(k) * std::f64::consts::PI / 6.0;
            [at[0] + r * angle.cos(), at[1] + r * angle.sin()]
        })
    };
    let half = std::f64::consts::FRAC_PI_2;
    Region::new([arc(b, s, turn - half)
        .chain(arc(a, r, turn + half))
        .collect()])
}

/// Eine kurze Raupe längs durch die Mitte von `hole`, mit genau so viel Material, wie dort
/// fehlt. Ist die Fläche so krumm, dass die Raupe daneben läge, gibt es keine.
fn plug(hole: &Region, index: usize, width: f64) -> Option<Wall> {
    let (at, turn) = axis(hole);
    let (low, high) = hole.bounds()?;
    let d = [turn.cos(), turn.sin()];
    let reach = far(low, high);
    let line = vec![along(at, d, -reach), along(at, d, reach)];
    let parts = hole.grown(0.05 * width).clip_lines(&[line]);
    let (a, b) = parts
        .iter()
        .map(|l| (l[0], l[l.len() - 1]))
        .max_by(|(a, b), (p, q)| far(*a, *b).total_cmp(&far(*p, *q)))?;
    // Schmaler als die Düse es kann, wird sie kürzer statt dünner
    let wide = (hole.area() / far(a, b)).max(NARROWEST * width);
    let share = hole.area() / wide / far(a, b);
    let whole = minus(b, a);
    Some(Wall {
        points: vec![
            along(a, whole, (1.0 - share) / 2.0),
            along(a, whole, (1.0 + share) / 2.0),
        ],
        widths: vec![wide; 2],
        index,
        closed: false,
    })
}

/// Schwerpunkt einer Fläche und der Winkel, in dem sie am längsten ist.
fn axis(r: &Region) -> (Spot, f64) {
    // Von einem Punkt der Fläche aus gerechnet, sonst verliert sich Winziges in großen Zahlen
    let from = r.loops().flatten().next().unwrap_or_default();
    let (mut area, mut first, mut xx, mut yy, mut xy) = (0.0, [0.0; 2], 0.0, 0.0, 0.0);
    for l in r.loops() {
        for (i, p) in l.iter().enumerate() {
            let (p, q) = (minus(*p, from), minus(l[(i + 1) % l.len()], from));
            let cross = p[0] * q[1] - q[0] * p[1];
            area += cross / 2.0;
            first = [
                first[0] + cross * (p[0] + q[0]) / 6.0,
                first[1] + cross * (p[1] + q[1]) / 6.0,
            ];
            xx += cross * (p[0] * p[0] + p[0] * q[0] + q[0] * q[0]) / 12.0;
            yy += cross * (p[1] * p[1] + p[1] * q[1] + q[1] * q[1]) / 12.0;
            xy += cross * (p[0] * q[1] + 2.0 * (p[0] * p[1] + q[0] * q[1]) + q[0] * p[1]) / 24.0;
        }
    }
    let c = [first[0] / area, first[1] / area];
    let (xx, yy) = (xx - area * c[0] * c[0], yy - area * c[1] * c[1]);
    let turn = (2.0 * (xy - area * c[0] * c[1])).atan2(xx - yy) / 2.0;
    ([from[0] + c[0], from[1] + c[1]], turn)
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
    let mut out = around_the_end(doubles, rest, width);
    for mut w in center_beads(singles, index, width) {
        if !w.closed && w.points.len() > 1 {
            let most = |w: f64| w / 2.0 + STEP * width;
            extend(&mut w, true, rest, most);
            extend(&mut w, false, rest, most);
        }
        out.push(w);
    }
    for w in &mut out {
        pull_in(w, rest);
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
fn around_the_end(mut beads: Vec<Wall>, rest: &Region, width: f64) -> Vec<Wall> {
    let most = |w: f64| w + STEP * width;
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
            extend(&mut beads[i], true, rest, most);
            extend(&mut beads[i], false, rest, most);
            beads[i].closed = true;
            i += 1;
        } else if let Some(k) =
            (0..beads.len()).find(|k| *k != i && !beads[*k].closed && near(&beads[i], &beads[*k]))
        {
            let mut next = beads[k].clone();
            extend(&mut beads[i], false, rest, most);
            extend(&mut next, true, rest, most);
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

/// Zieht ein Ende bis kurz vor die Stirnseite, sodass die Raupe sie gerade berührt. Die
/// Messung endet ungefähr um die halbe Dicke davor. Liegt sie weiter als `most` von der
/// Breite am Ende, geht dort eine andere Raupe weiter, und es bleibt.
fn extend(w: &mut Wall, start: bool, rest: &Region, most: impl Fn(f64) -> f64) {
    let n = w.points.len();
    let (end, before) = if start { (0, 1) } else { (n - 1, n - 2) };
    let (p, width) = (w.points[end], w.widths[end]);
    let d = minus(p, w.points[before]);
    let length = far(p, w.points[before]);
    if length < 1e-9 {
        return;
    }
    let ahead = along(p, d, most(width) / length);
    let free = rest.clip_lines(&[vec![p, ahead]]);
    // Das Stück, das am Ende der Raupe beginnt
    let near = |q: &Spot| far(p, *q);
    let free = free.iter().filter(|l| l.iter().any(|q| near(q) < 1e-3));
    let free = free.flatten().map(near).fold(0.0, f64::max);
    if free < 0.99 * most(width) {
        w.points[end] = along(p, d, (free - width / 2.0).max(0.0) / length);
    }
}

/// Holt Punkte zurück, die neben der Fläche liegen. An einer Innenecke kann ein Messpunkt auf
/// der Winkelhalbierenden zu weit springen.
fn pull_in(w: &mut Wall, rest: &Region) {
    for p in w.points.iter_mut().filter(|p| !rest.contains(**p)) {
        *p = rest.nearest(*p).unwrap_or(*p);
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
