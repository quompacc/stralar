//! Bäume, nach der Methode der Einflussbereiche, die auch Cura, Orca und Bambu
//! Studio benutzen. Beschrieben ist sie in `docs/KERN.md`, der Code ist eigener.
//!
//! 1. Von oben nach unten (`spread`): Für jeden Ast wird der ganze Bereich
//!    mitgeführt, in dem seine Mitte liegen könnte. Er wächst mit jeder Schicht. Wo
//!    zwei Bereiche sich treffen, wird aus zwei Ästen einer.
//! 2. Von unten nach oben (`settle`): Jeder Ast bekommt seinen Ort, so nah wie
//!    möglich an dem darunter.
//! 3. Der ganze Baum wird geglättet (`smooth`).

use super::room::Room;
use super::{Ground, Shape, Support};
use crate::Watch;
use crate::cut::Cut;
use crate::region::{Region, Spot, disk};
use crate::thin::{along, far, minus};

/// Abstand der Astspitzen unter einer dichten Schicht. Sie überspannt das.
const SPACING: f64 = 3.4;
/// So weit öffnet sich ein Ast an der Spitze. Nachbarn bleiben knapp getrennt, sonst würde
/// aus den Röhren eine Platte.
const MOUTH: f64 = 1.4;
/// Diesen Anteil einer Fläche müssen Spitzen treffen, bei großen gemessen an dem, was eine
/// Spitze trägt, in mm².
const CARRIED: f64 = 0.2;
const HELD_BY_ONE: f64 = 6.0;
/// So viele Spitzen sammelt ein Stamm zügig ein. Danach läuft er ruhig nach unten.
const GATHER: f64 = 4.0;
/// Ohne dichte Schicht tragen die Spitzen das Teil selbst.
const SPACING_BARE: f64 = 2.2;
/// Radien für Spitzen, wo die volle Dicke keinen Platz hat.
const TIPS: [f64; 2] = [0.5, 0.3];
/// Neigung in Grad, mit der sich Äste aufeinander zu bewegen. Steiler geht es nur,
/// wenn sie einem Hindernis ausweichen müssen.
const CALM: f64 = 20.0;
/// Zunahme des Radius je Millimeter Weg nach unten: von der Spitze zum Ast, danach etwa 3°.
const SLENDER: f64 = 0.2;
const THICKEN: f64 = 0.05;
/// Dicker wird kein Stamm im Radius.
const THICKEST: f64 = 10.0;
/// Zum Druckbett hin wird der Stamm auf dieser Höhe um so viel breiter.
const FLARE: f64 = 4.0;
const FLARE_BY: f64 = 1.2;
/// So weit steht die Standfläche der ersten Schicht über.
const FOOT: f64 = 2.0;
/// Durchgänge beim Glätten, und wie weit jeder über das Ziel hinausgeht. So kommt auch ein
/// langer Stamm gerade.
const ROUNDS: usize = 80;
const EAGER: f64 = 1.8;
/// So viel Spielraum in mm² behält ein Ast. Aus einem Splitter käme er nicht mehr heraus.
const LEEWAY: f64 = 0.03;
/// Genauigkeit der Bereiche.
const DETAIL: f64 = 0.02;

/// Ein Ast in einer Schicht.
struct Node {
    /// Hier darf seine Mitte liegen.
    area: Region,
    radius: f64,
    /// Kommt bis zum Druckbett.
    plate: bool,
    /// Steht schon über seinem Platz auf dem Teil und geht nur noch gerade hinunter.
    lands: bool,
    /// Wunschort: Mitte der Spitzen, die er trägt.
    hint: Spot,
    /// Zahl der Spitzen darüber.
    tips: f64,
    /// Äste der Schicht darüber, die auf ihm stehen.
    above: Vec<usize>,
    /// Ast der Schicht darunter, auf dem er steht.
    below: Option<usize>,
    at: Option<Spot>,
}

pub fn shapes(
    contacts: &[Region],
    mut room: Room,
    ground: &Ground,
    cuts: &[Cut],
    s: &Support,
    width: f64,
    watch: Watch,
) -> Option<Vec<Shape>> {
    let mut tree = spread(contacts, &mut room, cuts, s, watch.part(0.0, 0.6))?;
    settle(&mut tree, ground, s.plate_only);
    smooth(&mut tree, &mut room, watch.part(0.6, 0.8))?;
    crate::parallel(contacts.len(), watch.part(0.8, 1.0), |i| {
        let mut out = Shape::default();
        for (k, contact) in contacts[i..].iter().take(s.roof).enumerate() {
            let part = contact.minus(&room.closed[i]).without_narrow(width / 2.0);
            if !part.is_empty() {
                out.add_dense(&part, k);
            }
        }
        // Auf dem Teil steht der Ast auf einer dichten Scheibe
        let ends = |k: usize| {
            let ends = tree[i - k]
                .iter()
                .filter(move |n| n.lands || n.below.is_none() && i > k);
            let disks = ends.filter_map(|n| Some(disk(n.at?, n.radius + 0.5)));
            Region::all(&disks.collect::<Vec<_>>())
        };
        for k in 0..s.floor.min(i + 1) {
            let mut disks = ends(k).minus(&room.closed[i]);
            if let Some(g) = ground.at(i - k).filter(|_| !disks.is_empty()) {
                disks = disks.within(&g.grown(room.steps[i] * k as f64));
            }
            if !disks.is_empty() {
                out.add_dense(&disks, k);
            }
        }
        let height = cuts[i].z - cuts[0].z;
        let disks: Vec<Region> = tree[i]
            .iter()
            .filter_map(|n| Some(disk(n.at?, n.radius + flare(height, n.plate))))
            .collect();
        let mouths = mouths(&tree, contacts, room.steps[i], i, s);
        out.base = Region::all(disks.iter().chain([&mouths]))
            .minus(&room.closed[i])
            .minus(&out.dense)
            .without_narrow(width / 2.0);
        if i == 0 {
            out.foot = out.base.grown(FOOT).minus(&room.closed[0]);
            out.base = out.foot.clone();
        }
        out
    })
}

/// Trichter unter der dichten Schicht: Nach oben wird jeder Ast breiter, so schnell es die
/// Schicht darunter trägt.
fn mouths(tree: &[Vec<Node>], contacts: &[Region], step: f64, i: usize, s: &Support) -> Region {
    let mut all = Vec::new();
    for down in 0.. {
        let radius = MOUTH - down as f64 * step;
        let top = i + down;
        let (Some(nodes), Some(contact)) = (tree.get(top), contacts.get(top + s.roof)) else {
            break;
        };
        if s.roof == 0 || radius < TIPS[1] {
            break;
        }
        let tips = nodes.iter().filter(|n| n.above.is_empty());
        let disks: Vec<Region> = tips.filter_map(|n| Some(disk(n.at?, radius))).collect();
        if !disks.is_empty() {
            all.push(Region::all(&disks).within(contact));
        }
    }
    Region::all(&all)
}

fn flare(z: f64, plate: bool) -> f64 {
    let t = (1.0 - z / FLARE).max(0.0);
    if plate { FLARE_BY * t * t } else { 0.0 }
}

/// Führt die Bereiche aller Äste nach unten und vereint sie, wo sie sich treffen.
fn spread(
    contacts: &[Region],
    room: &mut Room,
    cuts: &[Cut],
    s: &Support,
    watch: Watch,
) -> Option<Vec<Vec<Node>>> {
    let n = contacts.len();
    let mut tree: Vec<Vec<Node>> = (0..n).map(|_| Vec::new()).collect();
    let mut tips: Vec<(Spot, f64)> = Vec::new();
    for i in (0..n).rev() {
        if watch.stopped() {
            return None;
        }
        watch.done(1.0 - i as f64 / n as f64);
        // Die Äste beginnen unter den dichten Schichten
        if let Some(contact) = contacts.get(i + s.roof).filter(|c| !c.is_empty()) {
            let z = cuts[i].z;
            for island in contact.minus(&room.closed[i]).islands() {
                let places = places(&island, s);
                let near = |(t, h): &(Spot, f64), at| far(*t, at).hypot(h - z) < 0.7 * spacing(s);
                for at in &places {
                    let mut recent = tips.iter().rev().take_while(|t| t.1 - z < spacing(s));
                    if recent.any(|t| near(t, *at)) {
                        continue;
                    }
                    if let Some(tip) = tip(room, i, *at, s, watch)? {
                        tips.push((*at, z));
                        tree[i].push(tip);
                    }
                }
                // Ein Ast in der Nähe genügt nicht, wenn die Fläche nur an ihm streift
                if carried(&island, &tips, z, s) {
                    continue;
                }
                for at in places {
                    if let Some(tip) = tip(room, i, at, s, watch)? {
                        tips.push((at, z));
                        tree[i].push(tip);
                        break;
                    }
                }
            }
        }
        if i == 0 {
            break;
        }
        let h = cuts[i].height;
        let most = room.steps[i - 1];
        let calm = most.min(h * CALM.to_radians().tan());
        let mut next: Vec<Node> = Vec::with_capacity(tree[i].len());
        for (k, node) in tree[i].iter().enumerate() {
            let calm = if node.tips < GATHER { most } else { calm };
            // Bis zur Astdicke zügig, danach langsam dicker
            let full = s.branch / 2.0;
            let radius = if node.radius < full {
                (node.radius + SLENDER * h).min(full)
            } else {
                (node.radius + THICKEN * h).min(THICKEST)
            };
            if let Some(down) = lower(node, i - 1, radius, [calm, most], room, s, watch)? {
                next.push(Node {
                    above: vec![k],
                    ..down
                });
            }
        }
        tree[i - 1] = merge(next, most, watch)?;
    }
    Some(tree)
}

/// Eine Astspitze, wenn sie hier Platz hat. Außen `None` heißt abgebrochen.
fn tip(room: &mut Room, i: usize, at: Spot, s: &Support, watch: Watch) -> Option<Option<Node>> {
    for plate in [true, false] {
        if !plate && s.plate_only {
            break;
        }
        for radius in [s.branch / 2.0].into_iter().chain(TIPS) {
            if !room.blocked(i, radius, plate, watch)?.contains(at) {
                return Some(Some(Node {
                    area: disk(at, 0.05),
                    radius,
                    plate,
                    lands: false,
                    hint: at,
                    tips: 1.0,
                    above: Vec::new(),
                    below: None,
                    at: None,
                }));
            }
        }
    }
    Some(None)
}

/// Der Ast eine Schicht tiefer. Innen `None`, wenn er dort nirgends Platz hat.
fn lower(
    node: &Node,
    layer: usize,
    thicker: f64,
    speeds: [f64; 2],
    room: &mut Room,
    s: &Support,
    watch: Watch,
) -> Option<Option<Node>> {
    let same = |area: Region| Node {
        area,
        radius: node.radius,
        plate: false,
        lands: true,
        hint: node.hint,
        tips: node.tips,
        above: Vec::new(),
        below: None,
        at: None,
    };
    if node.lands {
        // Das Teil schneidet den Fuß zurecht, bis nichts mehr übrig ist
        let left = node.area.minus(&room.closed[layer].grown(-node.radius));
        return Some((!left.is_empty()).then(|| same(node.area.clone())));
    }
    if !node.plate && !s.plate_only {
        let firm = node.area.within(room.firm(layer + 1, node.radius, watch)?);
        if firm.area() > 1e-3 {
            return Some(Some(same(firm)));
        }
    }
    let reach = speeds.map(|by| node.area.rounded(by, DETAIL));
    for plate in [true, false] {
        if (plate && !node.plate) || (!plate && s.plate_only) {
            continue;
        }
        // Lieber ruhig und dünn als hastig und dick, aber nie in eine Sackgasse
        for (radius, reach, least) in [
            (thicker, &reach[0], LEEWAY),
            (node.radius, &reach[0], LEEWAY),
            (thicker, &reach[1], LEEWAY),
            (node.radius, &reach[1], 1e-4),
        ] {
            let area = reach.minus(room.blocked(layer, radius, plate, watch)?);
            if area.area() > least {
                return Some(Some(Node {
                    area,
                    radius,
                    plate,
                    lands: false,
                    hint: node.hint,
                    tips: node.tips,
                    above: Vec::new(),
                    below: None,
                    at: None,
                }));
            }
        }
    }
    // Eng und noch kein Boden darunter: Lieber spitz zulaufen, als in der Luft zu enden
    let least = if node.tips > 1.0 {
        s.branch / 2.0
    } else {
        TIPS[1]
    };
    let slim = (node.radius - speeds[1]).max(least);
    if !s.plate_only
        && slim < node.radius
        && node
            .area
            .within(room.firm(layer + 1, TIPS[1], watch)?)
            .is_empty()
    {
        let area = reach[1].minus(room.blocked(layer, slim, false, watch)?);
        if area.area() > 1e-4 {
            return Some(Some(Node {
                radius: slim,
                lands: false,
                ..same(area)
            }));
        }
    }
    Some(None)
}

/// Vereint Äste, deren Bereiche sich treffen. Der gemeinsame Bereich ist der, den
/// beide erreichen.
fn merge(nodes: Vec<Node>, most: f64, watch: Watch) -> Option<Vec<Node>> {
    // Mit ihren Kästen: Die meisten liegen weit auseinander, das zeigt sich dort sofort
    type Boxed = (Node, Option<(Spot, Spot)>);
    let mut out: Vec<Boxed> = Vec::with_capacity(nodes.len());
    let mut open = nodes;
    open.reverse();
    while let Some(b) = open.pop() {
        if watch.stopped() {
            return None;
        }
        let edge = b.area.bounds();
        let met = out.iter().enumerate().find_map(|(k, (a, bounds))| {
            if a.plate != b.plate || a.lands || b.lands {
                return None;
            }
            let (big, small) = if a.radius >= b.radius {
                (a, &b)
            } else {
                (&b, a)
            };
            // Der dickere verschluckt den dünneren schon etwas vorher
            let early = (big.radius - small.radius).min(2.0 * most);
            let (p, q) = ((*bounds)?, edge?);
            if (0..2).any(|k| p.0[k] > q.1[k] + early || q.0[k] > p.1[k] + early) {
                return None;
            }
            let both = small.area.rounded(early, DETAIL).within(&big.area);
            (both.area() > LEEWAY).then_some((k, both, big.radius))
        });
        let Some((k, area, radius)) = met else {
            out.push((b, edge));
            continue;
        };
        let (a, _) = out.remove(k);
        let mut above = a.above;
        above.extend(b.above);
        // Noch einmal prüfen, vielleicht trifft der gemeinsame den nächsten
        open.push(Node {
            area,
            radius,
            hint: along(a.hint, minus(b.hint, a.hint), b.tips / (a.tips + b.tips)),
            tips: a.tips + b.tips,
            above,
            ..b
        });
    }
    Some(out.into_iter().map(|(n, _)| n).collect())
}

/// Legt von unten nach oben fest, wo jeder Ast wirklich steht.
fn settle(tree: &mut [Vec<Node>], ground: &Ground, plate_only: bool) {
    for i in 0..tree.len() {
        let (low, high) = tree.split_at_mut(i + 1);
        for (k, node) in low[i].iter_mut().enumerate() {
            if node.below.is_none() && !(plate_only && i > 0) {
                let good = ground.at(i).filter(|_| i > 0);
                let firm = good.and_then(|g| firm(node, g));
                node.at = firm.unwrap_or_else(|| node.area.clone()).nearest(node.hint);
            }
            for above in &node.above {
                let up = &mut high[0][*above];
                up.below = Some(k);
                up.at = node.at.and_then(|at| up.area.nearest(at));
            }
        }
    }
}

/// Wo ein Ast, der auf dem Teil endet, möglichst mit dem ganzen Fuß auf `ground` steht.
fn firm(node: &Node, ground: &Region) -> Option<Region> {
    [1.0, 0.5, 0.0, -0.5]
        .iter()
        .map(|inside| node.area.within(&ground.grown(-inside * node.radius)))
        .find(|r| !r.is_empty())
}

/// Zieht jeden Ast zwischen seine Nachbarn darüber und darunter, bis er in Bögen
/// läuft. Spitzen und Enden auf dem Teil bleiben, wo sie sind.
fn smooth(tree: &mut [Vec<Node>], room: &mut Room, watch: Watch) -> Option<()> {
    for round in 0..ROUNDS {
        watch.done(round as f64 / ROUNDS as f64);
        let layers = tree.len().saturating_sub(1);
        for i in 0..layers {
            // Abwechselnd hinauf und hinunter, dann wandert eine Änderung gleich weiter
            let i = if round % 2 == 0 { i } else { layers - 1 - i };
            let moved: Vec<Option<Spot>> = tree[i]
                .iter()
                .map(|node| {
                    if node.above.is_empty() || node.lands || (node.below.is_none() && i > 0) {
                        return None;
                    }
                    let at = node.at?;
                    let up = || node.above.iter().filter_map(|a| tree[i + 1][*a].at);
                    let count = up().count() as f64;
                    let sum = up().fold([0.0; 2], |s, p| [s[0] + p[0], s[1] + p[1]]);
                    let mut goal = sum.map(|v| v / count);
                    if let Some(low) = node.below.and_then(|b| tree[i - 1][b].at) {
                        goal = along(goal, minus(low, goal), 0.5);
                    }
                    Some(along(at, minus(goal, at), EAGER))
                })
                .collect();
            for (node, to) in tree[i].iter_mut().zip(moved) {
                // Winzige Schritte ändern nichts mehr, kosten aber die Prüfung
                if let (Some(to), Some(at)) = (to, node.at)
                    && far(at, to) > 0.002
                    && !room.blocked(i, node.radius, false, watch)?.contains(to)
                {
                    node.at = Some(to);
                }
            }
        }
        if watch.stopped() {
            return None;
        }
    }
    Some(())
}

/// Ob die Spitzen genug von `island` tragen, damit sie nicht zur Seite kippt.
fn carried(island: &Region, tips: &[(Spot, f64)], z: f64, s: &Support) -> bool {
    let recent = tips.iter().rev().take_while(|t| t.1 - z < spacing(s));
    // Was höher endet, ist hier unten nur noch der Ast selbst und trägt weniger
    let left = recent
        .map(|t| (t.0, MOUTH - (t.1 - z)))
        .filter(|t| t.1 > 0.0);
    let disks: Vec<Region> = left.map(|(at, radius)| disk(at, radius)).collect();
    island.within(&Region::all(&disks)).area() > CARRIED * island.area().min(HELD_BY_ONE)
}

fn spacing(s: &Support) -> f64 {
    if s.roof > 0 { SPACING } else { SPACING_BARE }
}

/// Stellen für Astspitzen: zuerst am Rand entlang, damit keine Kante frei hängt, dann im
/// Inneren. Was zu nah an einer früheren liegt, lässt `spread` weg.
fn places(area: &Region, s: &Support) -> Vec<Spot> {
    let spacing = spacing(s);
    let mut out = Vec::new();
    for island in area.islands() {
        let mut edge = island.grown(-s.branch / 2.0);
        if edge.is_empty() {
            edge = island.clone(); // schmaler als ein Ast
        }
        for l in edge.loops() {
            let mut left = 0.0;
            for (i, a) in l.iter().enumerate() {
                let b = l[(i + 1) % l.len()];
                let length = far(*a, b);
                if length > spacing {
                    // Gleichmäßig von Ecke zu Ecke
                    let count = (length / spacing).ceil();
                    let part = |k: usize| along(*a, minus(b, *a), k as f64 / count);
                    out.extend((0..=count as usize).map(part));
                    left = 0.0;
                    continue;
                }
                while left < length {
                    out.push(along(*a, minus(b, *a), left / length));
                    left += spacing / 2.0;
                }
                left -= length;
            }
        }
        let Some((min, max)) = edge.bounds() else {
            continue;
        };
        // Das Raster passt genau zwischen die Ränder, sonst bliebe an einer Seite ein Streifen
        // frei. Zuletzt kommen die Mitten dazwischen dran, sie füllen, was an Bögen offen bleibt
        let fit = |k: usize, most: f64| {
            let count = ((max[k] - min[k]) / most).ceil().max(1.0);
            ((max[k] - min[k]) / count, count as usize)
        };
        let ((wide, columns), (row, rows)) = (fit(0, spacing), fit(1, spacing * 0.866));
        for between in [0.0, 1.0 / 3.0, 2.0 / 3.0] {
            for k in 0..=rows {
                let shift = if k % 2 == 0 { 0.0 } else { 0.5 } + 1.5 * between;
                for j in 0..=columns {
                    let x = min[0] + (j as f64 + shift) * wide;
                    let p = [x, min[1] + (k as f64 + between) * row];
                    if edge.contains(p) {
                        out.push(p);
                    }
                }
            }
        }
    }
    out
}
