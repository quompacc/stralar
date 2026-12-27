//! Füllt eine ebene Fläche mit Löchern vollständig mit Dreiecken.
//!
//! Alle Ecken des Randes bleiben Ecken: Nur so schließt die Fläche dicht an ihre Nachbarn an.

type Spot = [f32; 2];

/// Doppelte Fläche des Dreiecks, positiv gegen den Uhrzeigersinn.
fn twist(a: Spot, b: Spot, c: Spot) -> f64 {
    let [a, b, c] = [a, b, c].map(|p| p.map(f64::from));
    (b[0] - a[0]) * (c[1] - a[1]) - (b[1] - a[1]) * (c[0] - a[0])
}

/// Fläche eines Rands, negativ im Uhrzeigersinn.
pub fn area(ring: &[Spot]) -> f64 {
    let o = ring[0];
    ring.windows(2).map(|w| twist(o, w[0], w[1])).sum::<f64>() / 2.0
}

fn contains(ring: &[Spot], p: Spot) -> bool {
    let mut inside = false;
    for (i, b) in ring.iter().enumerate() {
        let a = ring[(i + ring.len() - 1) % ring.len()];
        if (a[1] > p[1]) != (b[1] > p[1]) && (twist(a, *b, p) > 0.0) == (b[1] > a[1]) {
            inside = !inside;
        }
    }
    inside
}

/// Ränder gegen den Uhrzeigersinn sind Flächen, die anderen Löcher darin. `None`, wenn
/// sich Ränder so überschneiden, dass keine saubere Fläche herauskommt.
pub fn fill(rings: Vec<Vec<Spot>>) -> Option<Vec<[Spot; 3]>> {
    let (outer, holes): (Vec<_>, Vec<_>) = rings
        .into_iter()
        .filter(|r| r.len() >= 3 && area(r) != 0.0)
        .partition(|r| area(r) > 0.0);
    let mut faces: Vec<(Vec<Spot>, Vec<Vec<Spot>>)> =
        outer.into_iter().map(|r| (r, Vec::new())).collect();
    for h in holes {
        // Bei ineinanderliegenden Flächen gehört ein Loch zur kleinsten um es herum
        let around = |r: &[Spot]| h.iter().filter(|p| contains(r, **p)).count() * 2 > h.len();
        let own = faces
            .iter_mut()
            .filter(|f| around(&f.0))
            .min_by(|a, b| area(&a.0).total_cmp(&area(&b.0)))?;
        own.1.push(h);
    }
    let mut out = Vec::new();
    for (ring, holes) in faces {
        let want = area(&ring) + holes.iter().map(|h| area(h)).sum::<f64>();
        let from = out.len();
        clip(&bridge(ring, holes)?, &mut out);
        let got: f64 = out[from..].iter().map(|t| area(t)).sum();
        if (got - want).abs() > want.abs() * 1e-3 + 1e-3 {
            return None;
        }
    }
    Some(out)
}

/// Verbindet die Löcher durch je einen hin und zurück laufenden Strich mit dem Rand.
fn bridge(mut ring: Vec<Spot>, mut holes: Vec<Vec<Spot>>) -> Option<Vec<Spot>> {
    let right = |h: &[Spot]| h.iter().map(|p| p[0]).fold(f32::MIN, f32::max);
    holes.sort_by(|a, b| right(b).total_cmp(&right(a)));
    while !holes.is_empty() {
        let hole = holes.remove(0);
        let at = (0..hole.len()).max_by(|a, b| hole[*a][0].total_cmp(&hole[*b][0]))?;
        let m = hole[at];
        let mut near: Vec<usize> = (0..ring.len()).collect();
        near.sort_by(|a, b| away(ring[*a], m).total_cmp(&away(ring[*b], m)));
        let free = |v: Spot| {
            [&ring, &hole]
                .into_iter()
                .chain(&holes)
                .all(|r| edges(r).all(|(a, b)| !blocks(m, v, a, b)))
        };
        let to = near.into_iter().find(|i| {
            let v = ring[*i];
            v == m || (faces(&ring, *i, m) && faces(&hole, at, v) && free(v))
        })?;
        let mut way: Vec<Spot> = ring[..=to].to_vec();
        way.extend_from_slice(&hole[at..]);
        way.extend_from_slice(&hole[..=at]);
        way.extend_from_slice(&ring[to..]);
        ring = way;
    }
    Some(ring)
}

fn away(a: Spot, b: Spot) -> f32 {
    (a[0] - b[0]).hypot(a[1] - b[1])
}

fn edges(ring: &[Spot]) -> impl Iterator<Item = (Spot, Spot)> + '_ {
    (0..ring.len()).map(|i| (ring[i], ring[(i + 1) % ring.len()]))
}

/// Ob es von Ecke `i` aus in Richtung `to` durch die Fläche geht.
fn faces(ring: &[Spot], i: usize, to: Spot) -> bool {
    let n = ring.len();
    let (before, at, after) = (ring[(i + n - 1) % n], ring[i], ring[(i + 1) % n]);
    let (a, b) = (twist(before, at, to) > 0.0, twist(at, after, to) > 0.0);
    if twist(before, at, after) > 0.0 {
        a && b
    } else {
        a || b
    }
}

/// Ob die Kante `a`–`b` dem Strich `p`–`q` im Weg ist. Gemeinsame Enden stören nicht.
fn blocks(p: Spot, q: Spot, a: Spot, b: Spot) -> bool {
    let on = |s: Spot| {
        s != p
            && s != q
            && twist(p, q, s) == 0.0
            && (0..2).all(|i| s[i] >= p[i].min(q[i]) && s[i] <= p[i].max(q[i]))
    };
    if on(a) || on(b) {
        return true;
    }
    if [a, b].iter().any(|s| *s == p || *s == q) {
        return false;
    }
    twist(p, q, a) * twist(p, q, b) < 0.0 && twist(a, b, p) * twist(a, b, q) <= 0.0
}

/// Schneidet nacheinander Ecken ab, in denen keine andere liegt.
fn clip(ring: &[Spot], out: &mut Vec<[Spot; 3]>) {
    let mut left: Vec<Spot> = ring.to_vec();
    let mut i = 0;
    let mut tried = 0;
    while left.len() >= 3 {
        let n = left.len();
        i %= n;
        let t = [left[(i + n - 1) % n], left[i], left[(i + 1) % n]];
        let round = tried >= n;
        // Nach einer Runde ohne freie Ecke bleiben nur Punkte auf einer Geraden
        if twist(t[0], t[1], t[2]) > 0.0 && free(&t, &left) {
            out.push(t);
        } else if !(round && twist(t[0], t[1], t[2]) == 0.0) {
            if tried > 2 * n {
                return;
            }
            i += 1;
            tried += 1;
            continue;
        }
        left.remove(i);
        // Eine Ecke weiter, sonst entsteht ein Fächer aus lauter Splittern
        i += 1;
        tried = 0;
    }
}

fn free(t: &[Spot; 3], points: &[Spot]) -> bool {
    let low = [0, 1].map(|k| t[0][k].min(t[1][k]).min(t[2][k]));
    let high = [0, 1].map(|k| t[0][k].max(t[1][k]).max(t[2][k]));
    points.iter().all(|p| {
        p[0] < low[0]
            || p[0] > high[0]
            || p[1] < low[1]
            || p[1] > high[1]
            || t.contains(p)
            || (0..3).any(|k| twist(t[k], t[(k + 1) % 3], *p) < 0.0)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn circle(at: Spot, r: f32, n: i32) -> Vec<Spot> {
        (0..n.abs())
            .map(|i| {
                let a = i as f32 / n as f32 * std::f32::consts::TAU;
                [at[0] + r * a.cos(), at[1] + r * a.sin()]
            })
            .collect()
    }

    /// Jede Randkante gehört zu genau einem Dreieck, jede innere zu zweien.
    fn tight(rings: &[Vec<Spot>], faces: &[[Spot; 3]]) {
        let mut open: Vec<(Spot, Spot)> = faces.iter().flat_map(|t| edges(t)).collect();
        for r in rings {
            for e in edges(r) {
                let i = open.iter().position(|o| *o == e).expect("the border stays");
                open.swap_remove(i);
            }
        }
        while let Some((a, b)) = open.pop() {
            let i = open.iter().position(|o| *o == (b, a)).expect("a partner");
            open.swap_remove(i);
        }
    }

    #[test]
    fn a_plate_with_holes_is_filled_exactly() {
        let mut rings = vec![vec![[0.0, 0.0], [90.0, 0.0], [90.0, 60.0], [0.0, 60.0]]];
        for x in [15.0, 45.0, 75.0] {
            for y in [15.0, 45.0] {
                rings.push(circle([x, y], 9.0, -40));
            }
        }
        // Eine Insel in einem Loch und eine Fläche daneben
        rings.push(circle([45.0, 45.0], 5.0, 24));
        rings.push(circle([130.0, 30.0], 20.0, 60));
        tight(&rings, &fill(rings.clone()).unwrap());
    }

    #[test]
    fn a_comb_is_filled_exactly() {
        let mut ring = vec![[0.0, 0.0], [100.0, 0.0]];
        for i in (0..50).rev() {
            let x = i as f32 * 2.0;
            ring.extend([[x + 1.5, 30.0], [x + 0.5, 1.0]]);
        }
        let rings = vec![ring];
        tight(&rings, &fill(rings.clone()).unwrap());
    }

    #[test]
    fn a_crossed_border_is_refused() {
        let bow = vec![[0.0, 0.0], [20.0, 10.0], [20.0, 0.0], [0.0, 9.0]];
        let hole = circle([200.0, 0.0], 3.0, -12);
        assert!(fill(vec![bow, hole]).is_none());
    }
}
