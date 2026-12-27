//! Schneidet Körper in Schichten.

use crate::region::{Region, Spot};
use std::collections::HashMap;
use stralar_mesh::{Point, Triangle};

/// Wo in der Schicht geschnitten wird.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Sample {
    /// In der Mitte: Schrägen werden im Mittel genau so groß wie gezeichnet.
    #[default]
    Middle,
    /// An der Oberkante, so schnitt der alte Kern.
    Top,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Cut {
    /// Oberkante der Schicht.
    pub z: f64,
    pub height: f64,
    pub region: Region,
}

/// Offene Stellen im Netz bis zu dieser Breite werden geschlossen.
const GAP: f64 = 0.2;

/// Oberkante und Höhe jeder Schicht.
pub fn heights(top: f64, first: f64, height: f64) -> Vec<(f64, f64)> {
    if first <= 0.0 || height <= 0.0 || top <= 0.0 || top.is_nan() {
        return Vec::new();
    }
    // Eine angefangene letzte Schicht zählt ab der halben Höhe
    let more = ((top - first) / height + 0.5 - 1e-6).floor().max(0.0) as usize;
    (0..=more)
        .map(|i| {
            let h = if i == 0 { first } else { height };
            (first + i as f64 * height, h)
        })
        .collect()
}

/// `None`, wenn `stop` abbricht.
pub fn cut(
    triangles: &[Triangle],
    layers: &[(f64, f64)],
    sample: Sample,
    stop: &(dyn Fn() -> bool + Sync),
) -> Option<Vec<Cut>> {
    let planes: Vec<f64> = layers
        .iter()
        .map(|(z, h)| match sample {
            Sample::Middle => z - h / 2.0,
            Sample::Top => z - 1e-6,
        })
        .collect();
    // Je Schicht nur die Dreiecke, die sie berühren
    let mut touching: Vec<Vec<u32>> = vec![Vec::new(); planes.len()];
    for (i, t) in triangles.iter().enumerate() {
        let (low, high) = t
            .iter()
            .fold((f32::MAX, f32::MIN), |(a, b), p| (a.min(p[2]), b.max(p[2])));
        let from = planes.partition_point(|z| *z < f64::from(low));
        let to = planes.partition_point(|z| *z <= f64::from(high));
        for list in touching.get_mut(from..to).into_iter().flatten() {
            list.push(i as u32);
        }
    }
    crate::parallel(planes.len(), stop, |i| Cut {
        z: layers[i].0,
        height: layers[i].1,
        region: slice(triangles, &touching[i], planes[i]),
    })
}

/// Eine Kante des Netzes, unabhängig von der Richtung.
type Edge = ([u32; 3], [u32; 3]);

/// Schnitt durch ein Dreieck: von einer seiner Kanten zur nächsten, das Material links.
struct Piece {
    edge: Edge,
    from: Spot,
    next: Edge,
    to: Spot,
}

fn slice(triangles: &[Triangle], touching: &[u32], z: f64) -> Region {
    // Jedes Dreieck gibt höchstens ein Stück. Eine Ecke genau auf der Ebene gilt
    // als darüber, dadurch gibt es keine Sonderfälle. Nachbarn teilen sich eine
    // Kante und treffen dort exakt denselben Punkt.
    let mut starts: HashMap<Edge, Vec<usize>> = HashMap::new();
    let mut pieces: Vec<Piece> = Vec::new();
    for i in touching {
        let t = &triangles[*i as usize];
        let above = t.map(|p| f64::from(p[2]) >= z);
        let (mut down, mut up) = (None, None);
        for k in 0..3 {
            let n = (k + 1) % 3;
            if above[k] != above[n] {
                let hit = Some(crossing(t[k], t[n], z));
                *(if above[n] { &mut up } else { &mut down }) = hit;
            }
        }
        if let (Some((edge, from)), Some((next, to))) = (down, up) {
            starts.entry(edge).or_default().push(pieces.len());
            pieces.push(Piece {
                edge,
                from,
                next,
                to,
            });
        }
    }
    let (mut loops, loose) = trace(&pieces, &starts);
    loops.extend(close(loose));
    Region::new(loops)
}

/// Verfolgt die Stücke zu geschlossenen Rändern. Übrig bleiben offene Züge.
///
/// Netze haben oft doppelte Flächen, dann geht es an einer Kante mehrfach
/// weiter. Deshalb wird ein Rand sofort abgetrennt, sobald der Weg eine Kante
/// zum zweiten Mal erreicht: Ein falscher Zweig kostet so nie den ganzen Rand.
fn trace(pieces: &[Piece], starts: &HashMap<Edge, Vec<usize>>) -> (Vec<Vec<Spot>>, Vec<Vec<Spot>>) {
    let mut used = vec![false; pieces.len()];
    let (mut loops, mut loose) = (Vec::new(), Vec::new());
    for first in beginnings(pieces, starts) {
        if used[first] {
            continue;
        }
        let mut way: Vec<usize> = Vec::new();
        // Welche Kante an welcher Stelle des Weges überquert wurde
        let mut crossed: HashMap<Edge, usize> = HashMap::from([(pieces[first].edge, 0)]);
        let mut next = Some(first);
        while let Some(at) = next {
            used[at] = true;
            way.push(at);
            let edge = pieces[at].next;
            if let Some(from) = crossed.get(&edge).copied() {
                let ring = way.split_off(from);
                for p in &ring {
                    crossed.remove(&pieces[*p].next);
                }
                crossed.insert(edge, from);
                loops.push(ring.iter().map(|p| pieces[*p].from).collect());
            } else {
                crossed.insert(edge, way.len());
            }
            next = starts
                .get(&edge)
                .and_then(|s| s.iter().copied().find(|n| !used[*n]));
        }
        if let Some(last) = way.last() {
            let mut open: Vec<Spot> = way.iter().map(|p| pieces[*p].from).collect();
            open.push(pieces[*last].to);
            loose.push(open);
        }
    }
    (loops, loose)
}

/// Reihenfolge der Anfänge: zuerst, wo mehr abgeht als ankommt. Sonst zerfiele
/// ein offener Zug in mehrere.
fn beginnings(pieces: &[Piece], starts: &HashMap<Edge, Vec<usize>>) -> Vec<usize> {
    let mut arrives: HashMap<Edge, usize> = HashMap::new();
    for p in pieces {
        *arrives.entry(p.next).or_default() += 1;
    }
    let mut out: Vec<usize> = starts
        .iter()
        .filter(|(e, s)| arrives.get(*e).copied().unwrap_or(0) < s.len())
        .flat_map(|(_, s)| s.iter().copied())
        .collect();
    out.sort_unstable();
    out.extend(0..pieces.len());
    out
}

/// Schnitt einer Kante mit der Ebene, immer in derselben Richtung gerechnet.
fn crossing(a: Point, b: Point, z: f64) -> (Edge, Spot) {
    // Plus 0 macht aus −0 eine 0, sonst gelten gleiche Punkte als verschieden
    let bits = |p: Point| p.map(|v| (v + 0.0).to_bits());
    let (mut a, mut b) = (a, b);
    let (mut ka, mut kb) = (bits(a), bits(b));
    if ka > kb {
        std::mem::swap(&mut a, &mut b);
        std::mem::swap(&mut ka, &mut kb);
    }
    let (a, b) = (a.map(f64::from), b.map(f64::from));
    let k = (z - a[2]) / (b[2] - a[2]);
    let at = [a[0] + (b[0] - a[0]) * k, a[1] + (b[1] - a[1]) * k];
    ((ka, kb), at)
}

/// Fügt offene Züge eines undichten Netzes zusammen. Was zu weit
/// auseinanderliegt, fällt weg: lieber eine Lücke als eine erfundene Wand.
fn close(mut loose: Vec<Vec<Spot>>) -> Vec<Vec<Spot>> {
    let far = |a: Spot, b: Spot| (a[0] - b[0]).hypot(a[1] - b[1]);
    let mut out = Vec::new();
    while let Some(mut chain) = loose.pop() {
        loop {
            let end = chain[chain.len() - 1];
            let own = far(end, chain[0]);
            let best = loose
                .iter()
                .enumerate()
                .map(|(i, l)| (i, far(end, l[0])))
                .min_by(|a, b| a.1.total_cmp(&b.1))
                .filter(|(_, d)| *d <= GAP && (*d < own || chain.len() < 3));
            if let Some((i, _)) = best {
                chain.extend(loose.swap_remove(i));
            } else {
                if own <= GAP && chain.len() >= 3 {
                    out.push(chain);
                }
                break;
            }
        }
    }
    out
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    pub fn cuboid(a: [f32; 3], b: [f32; 3]) -> Vec<Triangle> {
        let p = |i: usize| -> Point {
            std::array::from_fn(|k| if i >> k & 1 == 1 { b[k] } else { a[k] })
        };
        [
            [0, 2, 3, 1],
            [4, 5, 7, 6],
            [0, 1, 5, 4],
            [2, 6, 7, 3],
            [0, 4, 6, 2],
            [1, 3, 7, 5],
        ]
        .iter()
        .flat_map(|q| [[p(q[0]), p(q[1]), p(q[2])], [p(q[0]), p(q[2]), p(q[3])]])
        .collect()
    }

    fn all(t: &[Triangle], sample: Sample) -> Vec<Cut> {
        let top = t.iter().flatten().map(|p| p[2]).fold(0.0, f32::max);
        cut(t, &heights(f64::from(top), 0.2, 0.2), sample, &|| false).unwrap()
    }

    #[test]
    fn a_cuboid_gives_equal_layers() {
        let layers = all(&cuboid([1.0, 2.0, 0.0], [11.0, 7.0, 4.0]), Sample::Middle);
        assert_eq!(layers.len(), 20);
        for l in &layers {
            assert!((l.region.area() - 50.0).abs() < 1e-3);
        }
        assert!((layers[19].z - 4.0).abs() < 1e-9);
    }

    #[test]
    fn an_edge_exactly_on_the_plane_is_no_problem() {
        // Zwei Quader stoßen genau in der Schnittebene aneinander
        let mut t = cuboid([0.0, 0.0, 0.0], [10.0, 10.0, 0.5]);
        t.extend(cuboid([2.0, 2.0, 0.5], [8.0, 8.0, 1.0]));
        let l = cut(&t, &[(0.6, 0.2)], Sample::Middle, &|| false).unwrap();
        let a = l[0].region.area();
        assert!((a - 100.0).abs() < 1e-3 || (a - 36.0).abs() < 1e-3, "{a}");
    }

    #[test]
    fn overlapping_bodies_become_one() {
        let mut t = cuboid([0.0, 0.0, 0.0], [10.0, 10.0, 1.0]);
        t.extend(cuboid([5.0, 0.0, 0.0], [15.0, 10.0, 1.0]));
        for l in all(&t, Sample::Middle) {
            assert!((l.region.area() - 150.0).abs() < 1e-3);
            assert_eq!(l.region.loops().count(), 1);
        }
    }

    #[test]
    fn a_small_leak_in_the_mesh_is_closed_and_a_large_one_not_invented() {
        let mut t = cuboid([0.0, 0.0, 0.0], [10.0, 10.0, 1.0]);
        // Eine Ecke eines Dreiecks leicht verschoben: Die Kante passt nicht mehr
        t[4][1][0] += 0.05;
        for l in all(&t, Sample::Middle) {
            assert!((l.region.area() - 100.0).abs() < 1.0, "{}", l.region.area());
        }
        let mut t = cuboid([0.0, 0.0, 0.0], [10.0, 10.0, 1.0]);
        t.truncate(6);
        assert!(all(&t, Sample::Middle).iter().all(|l| l.region.is_empty()));
    }

    #[test]
    fn a_doubled_face_does_not_cost_the_outline() {
        for face in 4..12 {
            let mut t = cuboid([0.0, 0.0, 0.0], [10.0, 10.0, 1.0]);
            t.insert(0, t[face]);
            for l in all(&t, Sample::Middle) {
                assert!((l.region.area() - 100.0).abs() < 1e-3, "face {face}");
            }
        }
    }

    #[test]
    fn the_last_layer_counts_from_half_its_height() {
        assert_eq!(heights(1.0, 0.2, 0.2).len(), 5);
        assert_eq!(heights(1.05, 0.2, 0.2).len(), 5);
        assert_eq!(heights(1.15, 0.2, 0.2).len(), 6);
        assert_eq!(heights(0.05, 0.2, 0.2).len(), 1);
        assert!(heights(f64::NAN, 0.2, 0.2).is_empty());
    }

    #[test]
    fn it_can_be_stopped() {
        let t = cuboid([0.0, 0.0, 0.0], [10.0, 10.0, 1.0]);
        assert_eq!(
            cut(&t, &heights(1.0, 0.2, 0.2), Sample::Middle, &|| true),
            None
        );
    }
}
