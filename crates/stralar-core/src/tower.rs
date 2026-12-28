//! Reinigungsturm: Dort läuft jedes neue Material erst gleichmäßig an, bevor es ins Teil geht.
//!
//! Die Wände des Turms druckt immer das Material des Teils. Zwei Materialien, die
//! nicht aneinander haften, können ihn so nicht auseinanderfallen lassen.

use crate::bead::Bead;
use crate::order::{Kind, Path};
use crate::plan::LayerPlan;
use crate::region::{Region, Spot};
use crate::thin::{along, minus};

/// Vorgaben für den Turm. Längen in Millimetern.
#[derive(Debug, Clone, PartialEq)]
pub struct Tower {
    pub width: f64,
    /// Rand auf dem Druckbett.
    pub brim: f64,
    /// Abstand der Linien.
    pub line: f64,
    /// So viel Material läuft je Wechsel in den Turm, in mm³. Der Platz im Feld ist die
    /// Nummer des Materials.
    pub prime: Vec<f64>,
    /// Doppelt so dicht gefüllt, wo nichts gewechselt wird.
    pub ribs: bool,
    /// Die Düse streift zum Schluss noch einmal über das frische Material.
    pub iron: bool,
    /// Druckbett, von 0 bis hier.
    pub bed: Spot,
    /// Gesperrte Ecke des Betts.
    pub excluded: Vec<Spot>,
    /// Gewünschte Mitte. Ist dort kein Platz, wird es der nächste freie daneben.
    pub at: Option<Spot>,
}

/// Der Turm in einer Schicht.
#[derive(Debug, Clone, Default)]
pub(crate) struct Slice {
    /// Je Wechsel eine Fläche, in der Folge der Wechsel.
    pub patches: Vec<Path>,
    /// Wände und Füllung, dazu gehört [`Self::by`].
    pub frame: Vec<Path>,
    pub by: usize,
}

/// Abstand zum Teil und zum Rand des Betts.
const AWAY: f64 = 5.0;
const EDGE: f64 = 2.0;
/// Raster, auf dem ein Platz gesucht wird.
const GRID: f64 = 4.0;
/// Linienabstand der Füllung, wo nichts gewechselt wird.
const OPEN: f64 = 6.0;
/// So viele Schichten vor einem Wechsel wird die Füllung dichter, damit er aufliegt.
const LEAD: usize = 3;
/// Tiefe je Höhe, damit der Turm nicht kippt, und ihre Grenzen.
const SLIM: f64 = 0.15;
const DEPTH: (f64, f64) = (8.0, 40.0);
/// Anteil des Materials beim Abstreifen.
const WIPING: f64 = 0.05;
/// Hier setzt die Düse nach einem Wechsel auf, als Anteil der Breite, und zieht zur Ecke. Was
/// an ihr hängt, kommt so unter die Linien. An der Kante fiel es über den Rand.
const LANDING: f64 = 0.4;
/// So viele Linien weit streift die Düse ab.
const WIPED: usize = 3;

/// Baut den Turm bis zum letzten Wechsel. Leer ohne Wechsel, `None` ohne freien Platz.
pub(crate) fn tower(
    plans: &[LayerPlan],
    turns: &[Vec<usize>],
    model: usize,
    t: &Tower,
) -> Option<Vec<Slice>> {
    let changes = changes(turns);
    let Some(top) = changes.iter().rposition(|c| !c.is_empty()) else {
        return Some(Vec::new());
    };
    let inner = t.width - 2.0 * t.line;
    let rows = |tool: usize, height: f64| {
        let prime = t.prime.get(tool).copied().unwrap_or(0.0);
        (prime / (inner * t.line * height)).ceil().max(2.0) as usize
    };
    let need = |i: usize| -> usize {
        let one = |c: &usize| rows(*c, plans[i].height);
        changes[i].iter().map(one).sum()
    };
    let most = (0..=top).map(need).max().unwrap_or(0) as f64 * t.line;
    let depth = (plans[top].z * SLIM).clamp(DEPTH.0, DEPTH.1).max(most) + 2.0 * t.line;
    let (at, size) = place(plans, t, [t.width, depth])?;
    // Der Turm liegt quer, wenn er nur so passt. Gerechnet wird er immer längs
    let turned = size[0] != t.width;
    let spot = |x: f64, y: f64| {
        let [x, y] = if turned { [y, x] } else { [x, y] };
        [at[0] + x, at[1] + y]
    };
    let path = |spots: Vec<Spot>, flow: f64| {
        let bead = |at| Bead {
            flow,
            ..Bead::plain(at, t.line)
        };
        Path {
            kind: Kind::Tower,
            beads: spots.into_iter().map(bead).collect(),
        }
    };
    let ring = |out: f64| {
        let (a, w, d) = (0.5 * t.line - out, t.width - 0.5 * t.line + out, depth);
        let d = d - 0.5 * t.line + out;
        path(
            vec![spot(a, a), spot(w, a), spot(w, d), spot(a, d), spot(a, a)],
            1.0,
        )
    };
    // Linien hin und her von `from` an, jede `gap` weiter
    let rows_from = |from: f64, count: usize, gap: f64| {
        let mut out = Vec::with_capacity(count * 2);
        for n in 0..count {
            let y = from + n as f64 * gap;
            let ends = [1.5 * t.line, t.width - 1.5 * t.line];
            let ends = if n % 2 == 0 { ends } else { [ends[1], ends[0]] };
            out.extend(ends.map(|x| spot(x, y)));
        }
        out
    };
    // Kurze Stege quer dazu. Sie halten die langen Wände, und die Linien darüber liegen auf
    let across = |from: f64, to: f64, gap: f64| {
        let (a, b) = (1.5 * t.line, t.width - 1.5 * t.line);
        let count = ((b - a) / gap).round().max(1.0) as usize;
        let step = (b - a) / count as f64;
        (0..=count)
            .flat_map(|n| {
                let ends = if n % 2 == 0 { [from, to] } else { [to, from] };
                ends.map(|y| spot(a + n as f64 * step, y))
            })
            .collect()
    };
    let slices = (0..=top).map(|i| {
        let mut slice = Slice {
            by: if turns[i].contains(&model) {
                model
            } else {
                turns[i].first().copied().unwrap_or(model)
            },
            ..Slice::default()
        };
        let mut y = 1.5 * t.line;
        for tool in &changes[i] {
            let count = rows(*tool, plans[i].height);
            let mut patch = path(rows_from(y, count, t.line), 1.0);
            let light = |at| Bead {
                flow: WIPING,
                ..Bead::plain(at, t.line)
            };
            let landing = spot(LANDING * t.width, y + t.line);
            let corner = patch.beads[0].at;
            // Kurz vor der Ecke, denn zwischen zwei Punkten wird der Fluss gemittelt
            let near = along(corner, minus(landing, corner), 0.05);
            patch.beads.splice(0..0, [light(landing), light(near)]);
            if t.iron {
                let back = patch.beads.iter().rev().take(2 * WIPED);
                let back: Vec<Bead> = back.map(|b| Bead { flow: WIPING, ..*b }).collect();
                patch.beads.extend(back);
            }
            slice.patches.push(patch);
            y += count as f64 * t.line;
        }
        if turns[i].is_empty() {
            return slice;
        }
        if i == 0 {
            let loops = (t.brim / t.line).round() as usize;
            slice
                .frame
                .extend((1..=loops).rev().map(|n| ring(n as f64 * t.line)));
        }
        slice.frame.push(ring(0.0));
        let soon = (i + 1..=top.min(i + LEAD)).any(|n| !changes[n].is_empty());
        let gap = match (soon, t.ribs) {
            (true, _) => OPEN / 3.0,
            (_, true) => OPEN / 2.0,
            _ => OPEN,
        };
        // Von `y` bis zur Wand gegenüber
        let end = depth - 1.5 * t.line;
        if i == 0 {
            let count = ((end - y) / t.line).floor().max(0.0) as usize + 1;
            slice.frame.push(path(rows_from(y, count, t.line), 1.0));
        } else if end - y > t.line {
            slice.frame.push(path(across(y, end, gap), 1.0));
        }
        slice
    });
    Some(slices.collect())
}

/// Die Materialien, zu denen in jeder Schicht gewechselt wird.
pub(crate) fn changes(turns: &[Vec<usize>]) -> Vec<Vec<usize>> {
    let mut now = None;
    let turn = |turn: &Vec<usize>| {
        let new = |t: &&usize| now.replace(**t).is_some_and(|old| old != **t);
        turn.iter().filter(new).copied().collect()
    };
    turns.iter().map(turn).collect()
}

/// Sucht den freien Platz, der dem Wunsch oder sonst dem Teil am nächsten liegt: Ecke und Größe.
fn place(plans: &[LayerPlan], t: &Tower, size: Spot) -> Option<(Spot, Spot)> {
    let mut taken: Vec<(Spot, Spot)> = Vec::new();
    let mut whole: Option<(Spot, Spot)> = None;
    let mut add = |b: (Spot, Spot)| {
        let inside = |o: &(Spot, Spot)| (0..2).all(|k| o.0[k] <= b.0[k] && b.1[k] <= o.1[k]);
        if !taken.iter().any(inside) {
            taken.push(b);
        }
        let w = whole.get_or_insert(b);
        for k in 0..2 {
            (w.0[k], w.1[k]) = (w.0[k].min(b.0[k]), w.1[k].max(b.1[k]));
        }
    };
    for l in plans {
        let islands = [&l.outline, &l.support.area].map(Region::islands);
        for b in islands.iter().flatten().filter_map(Region::bounds) {
            add(b);
        }
        for w in l.skirt.iter().chain(&l.brim) {
            if let Some(b) = Region::new([w.points.clone()]).bounds() {
                add(b);
            }
        }
    }
    let whole = whole?;
    let blocked = Region::new([t.excluded.clone()]);
    let room = t.brim + EDGE;
    let gap = AWAY + t.brim;
    let free = |a: Spot, size: Spot| {
        let b = [a[0] + size[0], a[1] + size[1]];
        let hits = |o: &(Spot, Spot)| (0..2).all(|k| a[k] - gap < o.1[k] && o.0[k] < b[k] + gap);
        let box_ = [
            [a[0] - room, a[1] - room],
            [b[0] + room, a[1] - room],
            [b[0] + room, b[1] + room],
            [a[0] - room, b[1] + room],
        ];
        !taken.iter().any(hits) && blocked.within(&Region::new([box_.to_vec()])).is_empty()
    };
    let middle =
        t.at.unwrap_or([0, 1].map(|k| (whole.0[k] + whole.1[k]) / 2.0));
    let mut best: Option<(f64, Spot, Spot)> = None;
    for size in [size, [size[1], size[0]]] {
        let steps = [0, 1].map(|k| ((t.bed[k] - size[k] - 2.0 * room) / GRID).floor());
        if steps.iter().any(|s| *s < 0.0) {
            continue;
        }
        if t.at.is_some() {
            let most = [0, 1].map(|k| t.bed[k] - size[k] - room);
            let a = [0, 1].map(|k| (middle[k] - size[k] / 2.0).clamp(room, most[k]));
            if free(a, size) {
                return Some((a, size));
            }
        }
        for i in 0..=steps[0] as usize {
            for j in 0..=steps[1] as usize {
                let a = [room + i as f64 * GRID, room + j as f64 * GRID];
                let away = [0, 1].map(|k| a[k] + size[k] / 2.0 - middle[k]);
                let away = away[0].hypot(away[1]);
                if best.is_none_or(|b| away < b.0) && free(a, size) {
                    best = Some((away, a, size));
                }
            }
        }
    }
    best.map(|(_, at, size)| (at, size))
}
