//! Zerlegt eine Fläche mit Löchern in Dreiecke, ohne eine Ecke auszulassen.
//!
//! Anders als [`crate::fill`] gibt es hier immer ein Ergebnis: Rutschen Ecken durch Rundung
//! übereinander, entstehen winzige verdrehte Dreiecke, aber nie ein Loch.

type Spot = [f64; 2];

/// Eine Ecke: Nummer und Ort.
pub type Corner = (usize, Spot);

fn twist(a: Spot, b: Spot, c: Spot) -> f64 {
    (b[0] - a[0]) * (c[1] - a[1]) - (b[1] - a[1]) * (c[0] - a[0])
}

fn area(r: &[Corner]) -> f64 {
    let o = r[0].1;
    r.windows(2).map(|w| twist(o, w[0].1, w[1].1)).sum()
}

fn inside(r: &[Corner], p: Spot) -> bool {
    let mut hit = false;
    for (i, (_, b)) in r.iter().enumerate() {
        let a = r[(i + r.len() - 1) % r.len()].1;
        if (a[1] > p[1]) != (b[1] > p[1]) && (twist(a, *b, p) > 0.0) == (b[1] > a[1]) {
            hit = !hit;
        }
    }
    hit
}

/// Flächen laufen gegen den Uhrzeigersinn, Löcher andersherum.
pub fn patch(rings: Vec<Vec<Corner>>) -> Vec<[usize; 3]> {
    let (outer, holes): (Vec<_>, Vec<_>) = rings
        .into_iter()
        .filter(|r| r.len() > 2)
        .partition(|r| area(r) > 0.0);
    let mut areas: Vec<(Vec<Corner>, Vec<Vec<Corner>>)> =
        outer.into_iter().map(|r| (r, Vec::new())).collect();
    let mut out = Vec::new();
    for h in holes {
        let around = |r: &[Corner]| h.iter().filter(|c| inside(r, c.1)).count() * 2 > h.len();
        let own = areas
            .iter_mut()
            .filter(|a| around(&a.0))
            .min_by(|a, b| area(&a.0).total_cmp(&area(&b.0)));
        match own {
            Some(a) => a.1.push(h),
            // Ohne Fläche darum ist es nur ein zusammengefallener Rand
            None => clip(h, &mut out),
        }
    }
    for (ring, holes) in areas {
        clip(bridge(ring, holes), &mut out);
    }
    out
}

/// Bindet jedes Loch mit einem Strich hin und zurück an den Rand.
fn bridge(mut ring: Vec<Corner>, mut holes: Vec<Vec<Corner>>) -> Vec<Corner> {
    let right = |h: &[Corner]| h.iter().map(|c| c.1[0]).fold(f64::MIN, f64::max);
    holes.sort_by(|a, b| right(b).total_cmp(&right(a)));
    while !holes.is_empty() {
        let hole = holes.remove(0);
        let at = (0..hole.len())
            .max_by(|a, b| hole[*a].1[0].total_cmp(&hole[*b].1[0]))
            .unwrap_or(0);
        let m = hole[at].1;
        let far = |i: &usize| (ring[*i].1[0] - m[0]).hypot(ring[*i].1[1] - m[1]);
        let mut near: Vec<usize> = (0..ring.len()).collect();
        near.sort_by(|a, b| far(a).total_cmp(&far(b)));
        let free = |v: Spot| {
            [&ring, &hole]
                .into_iter()
                .chain(&holes)
                .all(|r| (0..r.len()).all(|i| !blocks(m, v, r[i].1, r[(i + 1) % r.len()].1)))
        };
        let good = |i: &usize| {
            let v = ring[*i].1;
            v == m || (opens(&ring, *i, m) && opens(&hole, at, v) && free(v))
        };
        let to = near.iter().copied().find(good).unwrap_or(near[0]);
        let mut way = ring[..=to].to_vec();
        way.extend_from_slice(&hole[at..]);
        way.extend_from_slice(&hole[..=at]);
        way.extend_from_slice(&ring[to..]);
        ring = way;
    }
    ring
}

/// Ob es von Ecke `i` aus in Richtung `to` durch die Fläche geht.
fn opens(r: &[Corner], i: usize, to: Spot) -> bool {
    let n = r.len();
    let (a, b, c) = (r[(i + n - 1) % n].1, r[i].1, r[(i + 1) % n].1);
    let (x, y) = (twist(a, b, to) > 0.0, twist(b, c, to) > 0.0);
    if twist(a, b, c) > 0.0 { x && y } else { x || y }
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

/// Schneidet nacheinander Ecken ab. Findet sich keine freie, die am wenigsten störende.
fn clip(mut left: Vec<Corner>, out: &mut Vec<[usize; 3]>) {
    let mut i = 0;
    while left.len() > 3 {
        let n = left.len();
        let ear = |i: usize| [left[(i + n - 1) % n], left[i % n], left[(i + 1) % n]];
        let turn = |i: usize| ear(i).map(|c| c.1);
        let good = |i: &usize| {
            let t = turn(*i);
            twist(t[0], t[1], t[2]) > 0.0 && free(&t, &left)
        };
        let flat = |i: &usize| {
            let t = turn(*i);
            twist(t[0], t[1], t[2]).abs()
        };
        let next = (i..i + n)
            .find(good)
            .or_else(|| (i..i + n).min_by(|a, b| flat(a).total_cmp(&flat(b))))
            .unwrap_or(i);
        out.push(ear(next).map(|c| c.0));
        left.remove(next % n);
        // Eine Ecke weiter, sonst entsteht ein Fächer aus lauter Splittern
        i = next % n + 1;
    }
    if let [a, b, c] = left[..] {
        out.push([a.0, b.0, c.0]);
    }
}

fn free(t: &[Spot; 3], points: &[Corner]) -> bool {
    let low = [0, 1].map(|k| t[0][k].min(t[1][k]).min(t[2][k]));
    let high = [0, 1].map(|k| t[0][k].max(t[1][k]).max(t[2][k]));
    points.iter().all(|(_, p)| {
        p[0] < low[0]
            || p[0] > high[0]
            || p[1] < low[1]
            || p[1] > high[1]
            || t.contains(p)
            || (0..3).any(|k| twist(t[k], t[(k + 1) % 3], *p) < 0.0)
    })
}
