//! Bäume: Unter dem Überhang beginnen viele dünne Äste. Auf dem Weg nach unten
//! neigen sie sich zueinander, vereinen sich und werden dicker.

use super::room::Room;
use super::{Shape, Support};
use crate::cut::Cut;
use crate::region::{Region, Spot, disk};
use crate::thin::{along, dot, far, minus};

/// Abstand der Astspitzen unter einer dichten Schicht. Sie überspannt das.
const SPACING: f64 = 4.0;
/// Ohne dichte Schicht tragen die Spitzen das Teil selbst.
const SPACING_BARE: f64 = 2.2;
/// Radius einer Spitze, und der kleinste, wo es eng ist.
const TIP: f64 = 0.6;
const TIP_NARROW: f64 = 0.3;
/// Oben öffnet sich der Ast wie ein Trichter bis zu diesem Radius.
const HEAD: f64 = 1.3;
/// Nach diesem Anteil der Resthöhe sollen sich zwei Nachbarn treffen. So verzweigt
/// sich der Baum unten schnell und oben immer feiner.
const MEET: f64 = 0.3;
/// Radius je Millimeter Weg nach unten, 2,5°.
const THICKEN: f64 = 0.044;
/// So viel vom Querschnitt eines Astes kommt im Stamm dazu.
const SHARE: f64 = 0.6;
/// Dicker als das Dreifache der Astdicke wird kein Stamm im Radius.
const THICKEST: f64 = 3.0;
/// Höhe, auf der ein Stamm zum Druckbett hin breiter wird, und um wie viel.
const FLARE: f64 = 4.0;
const FLARE_BY: f64 = 0.4;
/// So weit steht die Standfläche der ersten Schicht über.
const FOOT: f64 = 1.5;

struct Branch {
    at: Spot,
    radius: f64,
    /// Summe der Querschnitte aller Äste darin, als Quadrat des Radius.
    load: f64,
    /// Weg seit der längsten Spitze.
    depth: f64,
    /// Kommt bis zum Druckbett.
    plate: bool,
    /// Seine Scheiben in `disks`, damit er sich ganz entfernen lässt.
    id: usize,
}

struct Disk {
    layer: usize,
    at: Spot,
    radius: f64,
    id: usize,
}

struct Tip {
    at: Spot,
    z: f64,
}

pub fn shapes(
    contacts: &[Region],
    mut room: Room,
    cuts: &[Cut],
    s: &Support,
    width: f64,
    stop: &(dyn Fn() -> bool + Sync),
) -> Option<Vec<Shape>> {
    let n = contacts.len();
    let (mut live, mut tips, mut disks) = (Vec::<Branch>::new(), Vec::<Tip>::new(), Vec::new());
    let mut landed: Vec<Disk> = Vec::new();
    let mut lost: Vec<usize> = Vec::new();
    // Beim Vereinen geht die Nummer des einen im anderen auf
    let mut joined: Vec<usize> = Vec::new();
    for i in (0..n).rev() {
        if stop() {
            return None;
        }
        // Die Äste beginnen unter den dichten Schichten
        if let Some(contact) = contacts.get(i + s.roof).filter(|c| !c.is_empty()) {
            for at in places(&contact.minus(&room.closed[i]), s) {
                let spacing = spacing(s);
                let near = tips
                    .iter()
                    .rev()
                    .take_while(|t| t.z - cuts[i].z < spacing)
                    .any(|t| far(t.at, at).hypot(t.z - cuts[i].z) < 0.7 * spacing);
                if near {
                    continue;
                }
                let mut found = None;
                for plate in [true, false] {
                    for r in [TIP, TIP_NARROW] {
                        if found.is_none()
                            && (plate || !s.plate_only)
                            && room.is_free(i, at, r, plate, stop)?
                        {
                            found = Some((r, plate));
                        }
                    }
                }
                if let Some((radius, plate)) = found {
                    tips.push(Tip { at, z: cuts[i].z });
                    live.push(Branch {
                        at,
                        radius,
                        load: SHARE * (s.branch / 2.0).powi(2),
                        depth: 0.0,
                        plate,
                        id: joined.len(),
                    });
                    joined.push(joined.len());
                }
            }
        }
        for b in &live {
            let head = (HEAD - b.depth).max(0.0);
            disks.push(Disk {
                layer: i,
                at: b.at,
                radius: b.radius.max(head) * flare(cuts[i].z - cuts[0].z, b.plate),
                id: b.id,
            });
        }
        if i == 0 {
            break;
        }
        let wants = lean(&live, room.steps[i - 1], cuts[i].z / cuts[i].height);
        let mut next: Vec<Branch> = Vec::with_capacity(live.len());
        for (mut b, want) in live.into_iter().zip(wants) {
            let depth = b.depth + cuts[i].height;
            let goal = (s.branch / 2.0 + depth * THICKEN)
                .max(b.load.sqrt())
                .min(THICKEST * s.branch);
            // Höchstens eine viertel Bahn je Schicht, sonst hinge der obere Rand frei
            let change = width / 4.0;
            let thicker = (b.radius + change).min(goal).max(b.radius);
            let thinner = (b.radius - change).max(TIP_NARROW);
            let mut found = None;
            for plate in [true, false] {
                if (plate && !b.plate) || (!plate && s.plate_only) {
                    continue;
                }
                for r in [thicker, b.radius, thinner] {
                    if found.is_none() {
                        let to = room.step(i - 1, [b.at, want], r, plate, stop)?;
                        found = to.map(|at| (at, r, plate));
                    }
                }
            }
            match found {
                Some((at, radius, plate)) => {
                    b = Branch {
                        at,
                        radius,
                        depth,
                        plate,
                        ..b
                    };
                    next.push(b);
                }
                None if s.plate_only => lost.push(b.id),
                None => landed.push(Disk {
                    layer: i,
                    at: b.at,
                    radius: b.radius,
                    id: b.id,
                }),
            }
        }
        live = join(next, room.steps[i - 1], &mut joined);
    }
    let home = |mut id: usize| {
        while joined[id] != id {
            id = joined[id];
        }
        id
    };
    disks.retain(|d| !lost.contains(&home(d.id)));
    let mut by_layer: Vec<Vec<Region>> = vec![Vec::new(); n];
    for d in &disks {
        by_layer[d.layer].push(disk(d.at, d.radius));
    }
    crate::parallel(n, stop, |i| {
        let mut out = Shape::default();
        for (k, contact) in contacts[i..].iter().take(s.roof).enumerate() {
            let part = contact.minus(&room.closed[i]).without_narrow(width / 2.0);
            if !part.is_empty() {
                out.add_dense(&part, k);
            }
        }
        // Auf dem Teil steht der Ast auf einer dichten Scheibe
        for d in &landed {
            if (d.layer..d.layer + s.floor).contains(&i) {
                let part = disk(d.at, d.radius + 0.5).minus(&room.closed[i]);
                out.add_dense(&part, i - d.layer);
            }
        }
        out.base = Region::all(&by_layer[i])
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

fn spacing(s: &Support) -> f64 {
    if s.roof > 0 { SPACING } else { SPACING_BARE }
}

fn flare(z: f64, plate: bool) -> f64 {
    let t = (1.0 - z / FLARE).max(0.0);
    if plate { 1.0 + FLARE_BY * t * t } else { 1.0 }
}

/// Stellen für Astspitzen: zuerst am Rand entlang, damit keine Kante frei hängt,
/// dann im Inneren.
fn places(area: &Region, s: &Support) -> Vec<Spot> {
    let spacing = spacing(s);
    let mut out = Vec::new();
    for island in area.islands() {
        let mut edge = island.grown(-TIP);
        if edge.is_empty() {
            edge = island.clone(); // schmaler als eine Spitze
        }
        for l in edge.loops() {
            let mut left = 0.0;
            for (i, a) in l.iter().enumerate() {
                let b = l[(i + 1) % l.len()];
                let length = far(*a, b);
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
        let row = spacing * 0.866;
        let rows = |v: f64| (v / row).floor() as i64;
        for k in rows(min[1])..=rows(max[1]) + 1 {
            let shift = if k % 2 == 0 { 0.0 } else { 0.5 };
            let columns = |v: f64| (v / spacing - shift).floor() as i64;
            for j in columns(min[0])..=columns(max[0]) + 1 {
                let p = [(j as f64 + shift) * spacing, k as f64 * row];
                if edge.contains(p) {
                    out.push(p);
                }
            }
        }
    }
    out
}

/// Wohin jeder Ast in der nächsten Schicht möchte: auf seinen nächsten Nachbarn zu.
/// `left` ist die Zahl der Schichten bis zum Druckbett.
fn lean(live: &[Branch], step: f64, left: f64) -> Vec<Spot> {
    live.iter()
        .enumerate()
        .map(|(i, a)| {
            if a.depth < HEAD - TIP {
                return a.at; // Solange der Trichter zuläuft, geht es gerade hinunter
            }
            let near = live
                .iter()
                .enumerate()
                .filter(|(k, b)| *k != i && a.plate == b.plate)
                .map(|(_, b)| (far(a.at, b.at), b))
                .min_by(|x, y| x.0.total_cmp(&y.0));
            let Some((d, b)) = near.filter(|(d, _)| *d > 1e-9) else {
                return a.at;
            };
            if d > 1.6 * step * left {
                return a.at; // Sie träfen sich nicht mehr
            }
            // Der dünnere geht weiter als der dicke
            let share = 2.0 * b.load / (a.load + b.load);
            let calm = d / (2.0 * MEET * left);
            let touching = d < a.radius + b.radius;
            let speed = if touching {
                step
            } else {
                calm.max(0.15 * step)
            };
            let by = (speed * share)
                .min(step)
                .min(d * b.load / (a.load + b.load));
            along(a.at, minus(b.at, a.at), by / d)
        })
        .collect()
}

/// Vereint Äste, deren Mitten fast zusammenfallen. Vorher
/// überlappen sie nur, dann steht oben alles auf dem, was darunter kommt.
fn join(live: Vec<Branch>, step: f64, joined: &mut [usize]) -> Vec<Branch> {
    let close = step / 3.0;
    let mut out: Vec<Branch> = Vec::with_capacity(live.len());
    for b in live {
        let near = out.iter_mut().find(|a| {
            let d = minus(a.at, b.at);
            a.plate == b.plate && dot(d, d) <= close * close
        });
        let Some(a) = near else {
            out.push(b);
            continue;
        };
        if b.radius > a.radius {
            (a.at, a.radius) = (b.at, b.radius);
        }
        a.load += b.load;
        a.depth = a.depth.max(b.depth);
        joined[b.id] = a.id;
    }
    out
}
