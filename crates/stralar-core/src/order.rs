//! Reihenfolge: aus den Bahnen einer Schicht wird ein Weg für die Düse.
//!
//! Umrandung, Rand, Stützen, dann ein Stück des Teils nach dem anderen. Der Weg geht
//! immer zum Nächstliegenden, soweit nichts dagegen spricht.

use crate::Watch;
use crate::bead::{Bead, mix, part, scarf};
use crate::fuzzy::roughen;
use crate::infill::Line;
use crate::overhang::Below;
use crate::params::Params;
use crate::plan::LayerPlan;
use crate::region::{Region, Spot};
use crate::seam::{nearest, seams, turn};
use crate::share::Share;
use crate::thin::far;
use crate::tower::{changes, tower};
use crate::travel::Ways;
use crate::vase::Turn;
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
    /// Glättet die Oberseite mit wenig Material.
    Ironing,
    Support,
    Interface,
    Tower,
    /// Turm auf einem Material, an dem dieses nicht haftet.
    LooseTower,
}

impl Kind {
    pub fn is_tower(self) -> bool {
        matches!(self, Self::Tower | Self::LooseTower)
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
/// So viele Millimeter fährt ein Ring einer Stütze noch einmal über seinen Anfang, mit so viel
/// vom Material. Nach dem Rückzug kommt es dort verspätet.
const LAP: f64 = 1.0;
const LAP_FLOW: f64 = 0.5;
/// Um diesen Anteil des Umfangs wandert der Anfang je Schicht. Mit dem Goldenen Schnitt liegt
/// er nie bald wieder an derselben Stelle.
const WANDER: f64 = 0.382;
/// Öfter wird eine Runde nicht verbessert.
const ROUNDS: usize = 12;

/// Linien, die in dieser Reihenfolge bleiben. Umkehren lässt sich nur alles zusammen.
#[derive(Clone, Copy)]
struct Sheet<'a> {
    kind: Kind,
    lines: &'a [Line],
    width: f64,
    /// Material im Verhältnis zu einer Bahn mit der Höhe der Schicht.
    flow: f64,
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
pub fn order(plans: &[LayerPlan], p: &Params, watch: Watch) -> Result<Vec<Vec<Step>>, Halt> {
    let turns = p.tools.turns(plans);
    let tower = match &p.tower {
        Some(t) => tower(plans, &turns, p.tools.model, t).ok_or(Halt::NoRoom)?,
        None => Vec::new(),
    };
    let changes = changes(&turns);
    let seams = seams(plans, &p.seam, watch.part(0.0, 0.1)).ok_or(Halt::Cancelled)?;
    let places = crate::parallel(plans.len(), watch.part(0.1, 0.2), |i| {
        let l = &plans[i];
        let work = |tool: &usize| {
            let supports = places(&l.support.area, supports(l, *tool, p, i));
            // Die Nähte stehen in der Reihenfolge aller Wände der Schicht
            let mut from = 0;
            let mut own = Vec::new();
            for s in &l.shares {
                if s.tool == *tool {
                    own = parts(s, &seams[i][from..], p, i);
                }
                from += s.walls.len();
            }
            let parts = if own.is_empty() {
                Vec::new()
            } else {
                places(&l.outline, own)
            };
            (*tool, [supports, parts])
        };
        turns[i].iter().map(work).collect::<Vec<_>>()
    })
    .ok_or(Halt::Cancelled)?;
    // Jede Schicht fängt da an, wo die vorige aufhört, das geht nur nacheinander
    let mut at = [0.0; 2];
    let mut paths = Vec::with_capacity(plans.len());
    for (i, work) in places.into_iter().enumerate() {
        watch.part(0.2, 0.7).done(i as f64 / plans.len() as f64);
        if watch.stopped() {
            return Err(Halt::Cancelled);
        }
        let start = at;
        let mut hand = Hand {
            at: &mut at,
            layer: i,
            p,
            tool: 0,
            turn: Turn::of(plans, i),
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
    crate::parallel(plans.len(), watch.part(0.7, 1.0), |i| {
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
            if let Some(f) = p.fuzzy.as_ref().filter(|f| i > 0 && f.wants(path.kind)) {
                roughen(&mut path.beads, f, [i, out.len()]);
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

/// Baut die Linien einer Schicht zusammen.
struct Lines<'a> {
    p: &'a Params,
    layer: usize,
}

impl Lines<'_> {
    /// Jede Linie für sich, die Reihenfolge ist frei.
    fn loose<'b>(
        &self,
        kind: Kind,
        lines: &'b [Line],
    ) -> impl Iterator<Item = Sheet<'b>> + use<'b> {
        let width = self.p.width(kind, self.layer);
        loose(kind, lines, width, 1.0)
    }

    fn sheets<'b>(
        &self,
        kind: Kind,
        lists: &'b [Vec<Line>],
        flow: f64,
    ) -> impl Iterator<Item = Sheet<'b>> + use<'b> {
        let width = self.p.width(kind, self.layer);
        lists.iter().map(move |lines| Sheet {
            kind,
            lines,
            width,
            flow,
        })
    }
}

fn loose(kind: Kind, lines: &[Line], width: f64, flow: f64) -> impl Iterator<Item = Sheet<'_>> {
    lines.iter().map(move |l| Sheet {
        kind,
        lines: std::slice::from_ref(l),
        width,
        flow,
    })
}

/// Was zum Teil gehört, in Druckreihenfolge.
fn parts<'a>(l: &'a Share, seams: &[Option<Spot>], p: &Params, layer: usize) -> Vec<Group<'a>> {
    let make = Lines { p, layer };
    let walls = Group {
        kind: Kind::OuterWall,
        walls: l.walls.iter().zip(seams.iter().copied()).collect(),
        sheets: make.loose(Kind::Gap, &l.gaps).collect(),
    };
    let group = |kind, strips: &'a [Wall], sheets| Group {
        kind,
        walls: strips.iter().map(|w| (w, None)).collect(),
        sheets,
    };
    let sparse = l.sparse.iter();
    let inside = sparse
        .flat_map(|f| loose(Kind::Sparse, &f.lines, f.width, f.flow))
        .chain(make.loose(Kind::Bridge, &l.bridge))
        .chain(make.loose(Kind::InnerBridge, &l.inner))
        .chain(make.sheets(Kind::Solid, &l.solid, 1.0));
    let inside = group(Kind::Solid, &l.strips, inside.collect());
    let top = make.sheets(Kind::Top, &l.top, 1.0).collect();
    let top = group(Kind::Top, &l.top_strips, top);
    let flow = p.iron.as_ref().map_or(0.0, |i| i.flow);
    let ironed = make.sheets(Kind::Ironing, &l.ironed, flow).collect();
    let ironed = group(Kind::Ironing, &[], ironed);
    if p.infill_first {
        vec![inside, walls, top, ironed]
    } else {
        vec![walls, inside, top, ironed]
    }
}

/// Was ein Material an den Stützen druckt.
fn supports<'a>(l: &'a LayerPlan, tool: usize, p: &Params, layer: usize) -> Vec<Group<'a>> {
    let (s, t) = (&l.support, &p.tools);
    [
        (Kind::Support, t.support_in(l), &s.walls, &s.lines),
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
        sheets: Lines { p, layer }.loose(kind, lines).collect(),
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

/// Längster Abschnitt, der beim Kürzen der Runde umgedreht wird. Bei Tausenden Zweigen wäre
/// jeder mögliche zu viel.
const REACH: usize = 200;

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
            for j in i + 1..tour.len().min(i + 1 + REACH) {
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

/// Ein geschlossener Ring einer Stütze. Lägen die Anfänge übereinander, bliebe dort im Stamm ein
/// Schlitz: Wo unten etwas fehlt, hält auch der nächste Anfang nicht.
fn wandering(mut ring: Vec<Bead>, layer: usize) -> Vec<Bead> {
    ring.push(ring[0]);
    let length: f64 = ring.windows(2).map(|w| far(w[0].at, w[1].at)).sum();
    let start = (layer as f64 * WANDER).fract() * length;
    let mut out = part(&ring, start, length);
    out.extend(part(&ring, 0.0, start));
    let lap = part(&out, 0.0, LAP.min(length / 4.0));
    out.extend(lap.into_iter().map(|b| Bead {
        flow: LAP_FLOW,
        ..b
    }));
    out.dedup_by(|a, b| far(a.at, b.at) < 1e-6 && a.flow == b.flow);
    out
}

/// Die Düse in einer Schicht.
struct Hand<'a> {
    at: &'a mut Spot,
    layer: usize,
    p: &'a Params,
    tool: usize,
    /// Die Außenwand steigt hier ohne Naht an.
    turn: Option<Turn<'a>>,
    out: Vec<(usize, Path)>,
}

impl Hand<'_> {
    fn layer(&mut self, l: &LayerPlan, places: [Vec<Place>; 2]) {
        if self.tool == self.p.tools.base_in(l) {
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
        if matches!(kind, Kind::Support | Kind::Interface) {
            return self.lay(kind, wandering(beads, self.layer));
        }
        let spiral = self.turn.filter(|_| kind == Kind::OuterWall);
        let near = if spiral.is_some() { *self.at } else { near };
        let (i, t, _, _) = nearest(&w.points, near);
        let first = mix(&beads[i], &beads[(i + 1) % beads.len()], t);
        beads.rotate_left(i + 1);
        beads.insert(0, first);
        beads.push(first);
        beads.dedup_by(|a, b| far(a.at, b.at) < 1e-6);
        if let Some(turn) = spiral {
            return self.lay(kind, turn.climb(&beads));
        }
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
            for i in 0..s.lines.len() {
                let l = &s.lines[if back { s.lines.len() - 1 - i } else { i }];
                let bead = |at: &Spot| Bead {
                    flow: s.flow,
                    ..Bead::plain(*at, s.width)
                };
                let mut beads: Vec<Bead> = l.iter().map(bead).collect();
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

#[cfg(test)]
#[path = "order_tests.rs"]
mod tests;
