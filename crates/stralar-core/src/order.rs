//! Reihenfolge: aus den Bahnen einer Schicht wird ein Weg für die Düse.
//!
//! Umrandung, Rand, Stützen, dann ein Stück des Teils nach dem anderen. Der Weg geht
//! immer zum Nächstliegenden, soweit nichts dagegen spricht.

use crate::infill::Line;
use crate::overhang::Below;
use crate::params::Params;
use crate::plan::LayerPlan;
use crate::region::{Region, Spot};
use crate::seam::{Scarf, nearest, seams, turn};
use crate::thin::far;
use crate::tools::Tools;
use crate::tower::{changes, tower};
use crate::travel::Ways;
use crate::walls::Wall;

/// Was eine Bahn druckt.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Kind {
    Skirt,
    Brim,
    OuterWall,
    InnerWall,
    Gap,
    Sparse,
    Solid,
    Bridge,
    /// Unterste volle Schicht über Füllung.
    InnerBridge,
    Top,
    Support,
    Interface,
    Tower,
}

/// Ein Punkt einer Bahn.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Bead {
    pub at: Spot,
    pub width: f64,
    /// Höhe der Düse in der Schicht: 0 unten, 1 oben. Sonst immer 1.
    pub rise: f64,
    /// Anteil des Materials einer vollen Bahn.
    pub flow: f64,
    /// Wie weit das Stück bis zum nächsten Punkt übersteht: 0 gar nicht, 1 bis 4 je ein
    /// Viertel der Breite mehr, 5 frei in der Luft. Nur bei Wänden gemessen.
    pub over: u8,
}

impl Bead {
    /// Ein Punkt einer ganz normalen Bahn.
    pub(crate) fn plain(at: Spot, width: f64) -> Self {
        Self {
            at,
            width,
            rise: 1.0,
            flow: 1.0,
            over: 0,
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Path {
    pub kind: Kind,
    pub beads: Vec<Bead>,
}

/// Eine Leerfahrt und die Bahn danach.
#[derive(Debug, Clone, PartialEq)]
pub struct Step {
    /// Punkte der Leerfahrt. Der letzte ist der Anfang der Bahn.
    pub way: Vec<Spot>,
    /// Die Fahrt führt über Luft, eine Wand oder eine sichtbare Fläche. Dort muss das
    /// Filament zurück.
    pub open: bool,
    /// Material der Bahn. Ist es ein anderes als davor, gilt [`Self::way`] nicht: Die Düse
    /// kommt dann vom Wechsel.
    pub tool: usize,
    pub path: Path,
}

/// Warum es keine Wege gibt.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Halt {
    Cancelled,
    /// Der Reinigungsturm passt nicht mehr auf das Bett.
    NoRoom,
}

/// So viel vor dem Schluss hört eine geschlossene Wand auf, in Bahnbreiten. Sonst
/// drückt das doppelte Material an der Naht einen Buckel heraus.
const SEAM_GAP: f64 = 0.15;
/// Öfter wird eine Runde nicht verbessert.
const ROUNDS: usize = 12;

/// Linien, die in dieser Reihenfolge bleiben. Umkehren lässt sich nur alles zusammen.
#[derive(Clone, Copy)]
struct Sheet<'a> {
    kind: Kind,
    lines: &'a [Line],
}

/// Bahnen, die gemeinsam an der Reihe sind: erst die Wände, dann die Linien.
#[derive(Clone)]
struct Group<'a> {
    kind: Kind,
    walls: Vec<(&'a Wall, Option<Spot>)>,
    sheets: Vec<Sheet<'a>>,
}

/// Ein zusammenhängendes Stück einer Schicht.
struct Place<'a> {
    region: Region,
    groups: Vec<Group<'a>>,
}

/// Die Wege aller Schichten.
pub fn order(
    plans: &[LayerPlan],
    p: &Params,
    stop: &(dyn Fn() -> bool + Sync),
) -> Result<Vec<Vec<Step>>, Halt> {
    let turns = p.tools.turns(plans);
    let tower = match &p.tower {
        Some(t) => tower(plans, &turns, p.tools.model, t).ok_or(Halt::NoRoom)?,
        None => Vec::new(),
    };
    let changes = changes(&turns);
    let seams = seams(plans, &p.seam, stop).ok_or(Halt::Cancelled)?;
    let places = crate::parallel(plans.len(), stop, |i| {
        let l = &plans[i];
        let work = |tool: &usize| {
            let supports = places(&l.support.area, supports(l, *tool, &p.tools));
            let own = (*tool == p.tools.model).then(|| parts(l, &seams[i], p));
            let parts = own.map_or(Vec::new(), |g| places(&l.outline, g));
            (*tool, [supports, parts])
        };
        turns[i].iter().map(work).collect::<Vec<_>>()
    })
    .ok_or(Halt::Cancelled)?;
    // Jede Schicht fängt da an, wo die vorige aufhört, das geht nur nacheinander
    let mut at = [0.0; 2];
    let mut paths = Vec::with_capacity(plans.len());
    for (i, work) in places.into_iter().enumerate() {
        if stop() {
            return Err(Halt::Cancelled);
        }
        let start = at;
        let mut hand = Hand {
            at: &mut at,
            layer: i,
            p,
            tool: 0,
            out: Vec::new(),
        };
        let slice = tower.get(i).cloned().unwrap_or_default();
        let mut patches = slice.patches.into_iter();
        let mut new = changes[i].iter().peekable();
        for (tool, places) in work {
            hand.tool = tool;
            if new.next_if_eq(&&tool).is_some() {
                hand.ready(patches.next());
            }
            if tool == slice.by {
                hand.ready(slice.frame.iter().cloned());
            }
            hand.layer(&plans[i], places);
        }
        paths.push((start, hand.out));
    }
    crate::parallel(plans.len(), stop, |i| {
        let (start, paths) = &paths[i];
        let detour = p.avoid_walls.then_some(p.longest_detour);
        let ways = Ways::new(&plans[i], p.line_width, detour);
        // Auf dem Bett und auf einem Floß hängt nichts über
        let below = i.checked_sub(1).map(|i| &plans[i]);
        let below = below.filter(|b| !b.outline.is_empty());
        // Eine anliegende Trennschicht trägt mit
        let tight = p.support.as_ref().is_some_and(|s| s.gap <= 0.0);
        let ground = below.map(|b| {
            if tight && !b.support.dense.is_empty() {
                b.outline.plus(&b.support.dense)
            } else {
                b.outline.clone()
            }
        });
        let below = ground.as_ref();
        let below = below.map(|b| Below::new(b, p.outer_wall_width));
        let mut at = *start;
        let mut out = Vec::with_capacity(paths.len());
        for (tool, path) in paths {
            let to = path.beads[0].at;
            let (way, open) = ways.go(at, to);
            at = path.beads[path.beads.len() - 1].at;
            let mut path = path.clone();
            if let (Some(below), Kind::OuterWall | Kind::InnerWall) = (&below, path.kind) {
                below.mark(&mut path.beads);
            }
            out.push(Step {
                way,
                open,
                tool: *tool,
                path,
            });
        }
        out
    })
    .ok_or(Halt::Cancelled)
}

/// Jede Linie für sich, die Reihenfolge ist frei.
fn loose(kind: Kind, lines: &[Line]) -> impl Iterator<Item = Sheet<'_>> {
    lines.iter().map(move |l| Sheet {
        kind,
        lines: std::slice::from_ref(l),
    })
}

/// Was zum Teil gehört, in Druckreihenfolge.
fn parts<'a>(l: &'a LayerPlan, seams: &[Option<Spot>], p: &Params) -> Vec<Group<'a>> {
    let sheets =
        |kind, lists: &'a [Vec<Line>]| lists.iter().map(move |lines| Sheet { kind, lines });
    let walls = Group {
        kind: Kind::OuterWall,
        walls: l.walls.iter().zip(seams.iter().copied()).collect(),
        sheets: loose(Kind::Gap, &l.gaps).collect(),
    };
    let fills = |sheets| Group {
        kind: Kind::Solid,
        walls: Vec::new(),
        sheets,
    };
    let inside = loose(Kind::Sparse, &l.sparse)
        .chain(loose(Kind::Bridge, &l.bridge))
        .chain(loose(Kind::InnerBridge, &l.inner))
        .chain(sheets(Kind::Solid, &l.solid));
    let mut inside = fills(inside.collect());
    inside.walls = l.strips.iter().map(|w| (w, None)).collect();
    let mut top = fills(sheets(Kind::Top, &l.top).collect());
    top.kind = Kind::Top;
    top.walls = l.top_strips.iter().map(|w| (w, None)).collect();
    if p.infill_first {
        vec![inside, walls, top]
    } else {
        vec![walls, inside, top]
    }
}

/// Was ein Material an den Stützen druckt.
fn supports<'a>(l: &'a LayerPlan, tool: usize, t: &Tools) -> Vec<Group<'a>> {
    let s = &l.support;
    [
        (Kind::Support, t.support, &s.walls, &s.lines),
        (
            Kind::Interface,
            t.interface_in(l),
            &s.dense_walls,
            &s.dense_lines,
        ),
    ]
    .into_iter()
    .filter(|g| g.1 == tool)
    .map(|(kind, _, walls, lines)| Group {
        kind,
        walls: walls.iter().map(|w| (w, None)).collect(),
        sheets: loose(kind, lines).collect(),
    })
    .collect()
}

/// Verteilt die Bahnen auf die einzelnen Stücke einer Fläche.
fn places<'a>(area: &Region, groups: Vec<Group<'a>>) -> Vec<Place<'a>> {
    let mut regions = area.islands();
    if regions.len() < 2 {
        let region = regions.pop().unwrap_or_default();
        return vec![Place { region, groups }];
    }
    let bounds: Vec<_> = regions.iter().map(Region::bounds).collect();
    let home = |p: Spot| -> usize {
        let boxed = |i: &usize| {
            bounds[*i].is_some_and(|(a, b)| (0..2).all(|k| a[k] <= p[k] && p[k] <= b[k]))
        };
        let near: Vec<usize> = (0..regions.len()).filter(boxed).collect();
        let inside = near.iter().find(|i| regions[**i].contains(p));
        inside.or(near.first()).copied().unwrap_or(0)
    };
    let empty = |g: &Group<'a>| Group {
        walls: Vec::new(),
        sheets: Vec::new(),
        ..g.clone()
    };
    let mut out: Vec<Vec<Group>> = regions
        .iter()
        .map(|_| groups.iter().map(empty).collect())
        .collect();
    for (k, g) in groups.iter().enumerate() {
        for w in &g.walls {
            out[home(w.0.points[0])][k].walls.push(*w);
        }
        for s in &g.sheets {
            let l = &s.lines[0];
            let middle = [0, 1].map(|k| (l[0][k] + l[1][k]) / 2.0);
            out[home(middle)][k].sheets.push(*s);
        }
    }
    regions
        .into_iter()
        .zip(out)
        .map(|(region, groups)| Place { region, groups })
        .collect()
}

/// Bringt die Stücke in eine kurze Runde ab `from`.
fn round_trip(places: Vec<Place>, from: Spot) -> Vec<Place> {
    let middle = |p: &Place| {
        let (a, b) = p.region.bounds().unwrap_or_default();
        [0, 1].map(|k| (a[k] + b[k]) / 2.0)
    };
    let mut left: Vec<(Spot, Place)> = places.into_iter().map(|p| (middle(&p), p)).collect();
    let mut at = from;
    let mut tour = Vec::with_capacity(left.len());
    while let Some(next) = take(&mut left, |p| far(p.0, at)) {
        at = next.0;
        tour.push(next);
    }
    // Solange ein Abschnitt andersherum kürzer ist, umdrehen. Das löst Kreuzungen auf
    let spot = |tour: &[(Spot, Place)], i: usize| if i == 0 { from } else { tour[i - 1].0 };
    for _ in 0..ROUNDS {
        let mut better = false;
        for i in 0..tour.len() {
            for j in i + 1..tour.len() {
                let (a, b, c) = (spot(&tour, i), tour[i].0, tour[j].0);
                let after = tour.get(j + 1).map(|d| d.0);
                let old = far(a, b) + after.map_or(0.0, |d| far(c, d));
                let new = far(a, c) + after.map_or(0.0, |d| far(b, d));
                if new < old - 1e-6 {
                    tour[i..=j].reverse();
                    better = true;
                }
            }
        }
        if !better {
            break;
        }
    }
    tour.into_iter().map(|p| p.1).collect()
}

/// Nimmt das Stück heraus, für das `away` am kleinsten ist.
fn take<T>(list: &mut Vec<T>, away: impl Fn(&T) -> f64) -> Option<T> {
    let all: Vec<f64> = list.iter().map(away).collect();
    let best = (0..all.len()).min_by(|a, b| all[*a].total_cmp(&all[*b]))?;
    Some(list.remove(best))
}

/// Die Düse in einer Schicht.
struct Hand<'a> {
    at: &'a mut Spot,
    layer: usize,
    p: &'a Params,
    tool: usize,
    out: Vec<(usize, Path)>,
}

impl Hand<'_> {
    fn layer(&mut self, l: &LayerPlan, places: [Vec<Place>; 2]) {
        if self.tool == self.p.tools.model {
            for (walls, kind) in [(&l.skirt, Kind::Skirt), (&l.brim, Kind::Brim)] {
                for w in walls {
                    self.wall(w, *self.at, kind);
                }
            }
        }
        for places in places {
            for g in round_trip(places, *self.at)
                .into_iter()
                .flat_map(|p| p.groups)
            {
                self.walls(g.walls, g.kind);
                self.sheets(g.sheets);
            }
        }
    }

    /// Jede Außenwand mit den Innenwänden, die zu ihr gehören, von innen nach außen.
    /// So lehnt sich die sichtbare Wand an etwas an.
    fn walls(&mut self, walls: Vec<(&Wall, Option<Spot>)>, kind: Kind) {
        let (outer, inner): (Vec<_>, Vec<_>) = walls.into_iter().partition(|w| w.0.index == 0);
        let mut sets: Vec<Vec<_>> = outer.into_iter().map(|w| vec![w]).collect();
        for w in inner {
            let away = |s: &[(&Wall, _)]| nearest(&s[0].0.points, w.0.points[0]).2;
            let all: Vec<f64> = match sets.len() {
                0 | 1 => vec![0.0; sets.len()],
                _ => sets.iter().map(|s| away(s)).collect(),
            };
            match (0..all.len()).min_by(|a, b| all[*a].total_cmp(&all[*b])) {
                Some(i) => sets[i].push(w),
                None => sets.push(vec![w]),
            }
        }
        let start = |at: Spot, w: &Wall| nearest(&w.points, at).2;
        let deepest = |s: &[(&Wall, _)]| s.iter().map(|w| w.0.index).max().unwrap_or(0);
        while let Some(mut set) = take(&mut sets, |s| {
            let first = s.iter().filter(|w| w.0.index == deepest(s));
            first.map(|w| start(*self.at, w.0)).fold(f64::MAX, f64::min)
        }) {
            let seam = set[0].1;
            while !set.is_empty() {
                let now = deepest(&set);
                let next = take(&mut set, |w| {
                    if w.0.index == now {
                        start(*self.at, w.0)
                    } else {
                        f64::MAX
                    }
                });
                if let Some((w, _)) = next {
                    let kind = match (kind, w.index) {
                        (Kind::OuterWall, 1..) => Kind::InnerWall,
                        _ => kind,
                    };
                    self.wall(w, seam.unwrap_or(*self.at), kind);
                }
            }
        }
    }

    fn wall(&mut self, w: &Wall, near: Spot, kind: Kind) {
        let mut beads: Vec<Bead> = w
            .points
            .iter()
            .zip(&w.widths)
            .map(|(at, width)| Bead::plain(*at, *width))
            .collect();
        if !w.closed {
            if far(w.points[w.points.len() - 1], *self.at) < far(w.points[0], *self.at) {
                beads.reverse();
            }
            return self.lay(kind, beads);
        }
        let (i, t, _, _) = nearest(&w.points, near);
        let first = mix(&beads[i], &beads[(i + 1) % beads.len()], t);
        beads.rotate_left(i + 1);
        beads.insert(0, first);
        beads.push(first);
        beads.dedup_by(|a, b| far(a.at, b.at) < 1e-6);
        let sloped = self.p.seam.scarf.as_ref().filter(|s| {
            let ring: Vec<Spot> = beads[1..].iter().map(|b| b.at).collect();
            self.layer > 0
                && (kind == Kind::OuterWall || (kind == Kind::InnerWall && !s.outer_only))
                && w.length() >= s.length
                && turn(&ring, ring.len() - 1).abs() <= 180.0 - s.angle
        });
        let beads = match sloped {
            Some(s) => scarf(&beads, s),
            None => {
                let length = w.length();
                let stop = length - (SEAM_GAP * first.width).min(length / 10.0);
                part(&beads, 0.0, stop)
            }
        };
        self.lay(kind, beads);
    }

    fn sheets(&mut self, mut list: Vec<Sheet>) {
        let ends = |s: &Sheet| {
            let last = &s.lines[s.lines.len() - 1];
            [s.lines[0][0], last[last.len() - 1]]
        };
        while let Some(s) = take(&mut list, |s| {
            let [a, b] = ends(s);
            far(a, *self.at).min(far(b, *self.at))
        }) {
            let [a, b] = ends(&s);
            let back = far(b, *self.at) < far(a, *self.at);
            let width = self.p.width(s.kind, self.layer);
            for i in 0..s.lines.len() {
                let l = &s.lines[if back { s.lines.len() - 1 - i } else { i }];
                let mut beads: Vec<Bead> = l.iter().map(|at| Bead::plain(*at, width)).collect();
                if back {
                    beads.reverse();
                }
                self.lay(s.kind, beads);
            }
        }
    }

    fn lay(&mut self, kind: Kind, beads: Vec<Bead>) {
        if let [_, .., last] = beads[..] {
            *self.at = last.at;
            self.out.push((self.tool, Path { kind, beads }));
        }
    }

    /// Bahnen, die schon fertig sind.
    fn ready(&mut self, paths: impl IntoIterator<Item = Path>) {
        for p in paths {
            self.lay(p.kind, p.beads);
        }
    }
}

pub(crate) fn mix(a: &Bead, b: &Bead, t: f64) -> Bead {
    let m = |a: f64, b: f64| a + (b - a) * t;
    Bead {
        at: [m(a.at[0], b.at[0]), m(a.at[1], b.at[1])],
        width: m(a.width, b.width),
        rise: m(a.rise, b.rise),
        flow: m(a.flow, b.flow),
        over: a.over,
    }
}

/// Das Stück einer Bahn zwischen zwei Längen.
fn part(beads: &[Bead], from: f64, to: f64) -> Vec<Bead> {
    let mut out = Vec::new();
    let mut upto = 0.0;
    for w in beads.windows(2) {
        let d = far(w[0].at, w[1].at);
        let next = upto + d;
        if next > from && upto < to && d > 0.0 {
            if out.is_empty() {
                out.push(mix(&w[0], &w[1], ((from - upto) / d).max(0.0)));
            }
            out.push(mix(&w[0], &w[1], ((to - upto) / d).min(1.0)));
        }
        upto = next;
    }
    out
}

/// Anfang steigt an, das Ende läuft darüber aus. Zusammen ergibt das überall genau
/// eine volle Bahn.
fn scarf(beads: &[Bead], s: &Scarf) -> Vec<Bead> {
    let length: f64 = beads.windows(2).map(|w| far(w[0].at, w[1].at)).sum();
    let ramp = s.length.min(0.45 * length);
    let mut upto = 0.0;
    let mut last = beads[0].at;
    let up: Vec<Bead> = part(beads, 0.0, ramp)
        .into_iter()
        .map(|b| {
            upto += far(last, b.at);
            last = b.at;
            let high = s.from + (1.0 - s.from) * (upto / ramp).min(1.0);
            Bead {
                rise: high,
                flow: high,
                ..b
            }
        })
        .collect();
    let down = up.iter().map(|b| Bead {
        rise: 1.0,
        flow: 1.0 - b.flow,
        ..*b
    });
    let flat = part(beads, ramp, length);
    up.iter().copied().chain(flat).chain(down).collect()
}

#[cfg(test)]
#[path = "order_tests.rs"]
mod tests;
