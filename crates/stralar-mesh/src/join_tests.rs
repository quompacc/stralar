use super::*;
use crate::Point;

fn block(from: Point, to: Point) -> Vec<Triangle> {
    let p = |i: usize| -> Point {
        std::array::from_fn(|k| if i >> k & 1 == 0 { from[k] } else { to[k] })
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

fn ball(at: Point, r: f32, n: usize) -> Vec<Triangle> {
    let p = |i: usize, k: usize| -> Point {
        let (a, b) = (
            (i % (2 * n)) as f32 / n as f32 * std::f32::consts::PI,
            k as f32 / n as f32 * std::f32::consts::PI,
        );
        let s = if k == 0 || k == n { 0.0 } else { b.sin() };
        [
            at[0] + r * s * a.cos(),
            at[1] + r * s * a.sin(),
            at[2] - r * b.cos(),
        ]
    };
    let quads = (0..2 * n).flat_map(|i| (0..n).map(move |k| (i, k)));
    quads
        .flat_map(|(i, k)| {
            let q = [p(i, k), p(i + 1, k), p(i + 1, k + 1), p(i, k + 1)];
            [[q[0], q[1], q[2]], [q[0], q[2], q[3]]]
        })
        .filter(|t| t[0] != t[1] && t[1] != t[2] && t[2] != t[0])
        .collect()
}

fn volume(mesh: &[Triangle]) -> f64 {
    let v = |t: &Triangle| {
        let [a, b, c] = t.map(|p| p.map(f64::from));
        dot(a, crate::solid::cross(b, c)) / 6.0
    };
    mesh.iter().map(v).sum()
}

/// Rechnet zusammen und prüft, dass das Ergebnis dicht ist. Gibt sein Volumen zurück.
fn joined(a: &[Triangle], b: &[Triangle], how: Join) -> f64 {
    let solid = |m: &[Triangle]| Solid::new(m.iter().copied()).expect("closed");
    let mesh = join(&solid(a), &solid(b), how);
    if !mesh.is_empty() {
        assert_eq!(solid(&mesh).faces.len(), mesh.len(), "{how:?} stays closed");
    }
    volume(&mesh)
}

fn near(a: f64, b: f64) {
    assert!((a - b).abs() < 1e-3 * b.abs().max(1.0), "{a} statt {b}");
}

#[test]
fn blocks_are_joined_cut_and_shared() {
    let a = block([0.0; 3], [10.0; 3]);
    // Schräg darüber, genau daneben, bündig darin, durchgehend und derselbe noch einmal
    for (from, to, shared) in [
        ([5.0, 6.0, 7.0], [15.0, 16.0, 17.0], 60.0),
        ([10.0, 0.0, 0.0], [20.0, 10.0, 10.0], 0.0),
        ([2.0, 2.0, 5.0], [8.0, 8.0, 10.0], 180.0),
        ([2.0, 2.0, 0.0], [8.0, 8.0, 10.0], 360.0),
        ([2.0, 2.0, 10.0], [8.0, 8.0, 14.0], 0.0),
        ([0.0; 3], [10.0; 3], 1000.0),
        ([3.0; 3], [6.0; 3], 27.0),
        ([30.0; 3], [36.0; 3], 0.0),
    ] {
        let b = block(from, to);
        let own = volume(&b);
        near(joined(&a, &b, Join::Shared), shared);
        near(joined(&a, &b, Join::Less), 1000.0 - shared);
        near(joined(&a, &b, Join::Both), 1000.0 + own - shared);
    }
}

#[test]
fn touching_blocks_become_one_body() {
    let solid = |m: Vec<Triangle>| Solid::new(m).unwrap();
    let a = solid(block([0.0; 3], [10.0; 3]));
    let b = solid(block([10.0, 2.0, 2.0], [20.0, 8.0, 8.0]));
    let mesh = join(&a, &b, Join::Both);
    // Nichts bleibt zwischen ihnen stehen
    let wall = mesh.iter().filter(|t| {
        t.iter()
            .all(|p| p[0] == 10.0 && p[1] >= 2.0 && p[1] <= 8.0 && p[2] >= 2.0 && p[2] <= 8.0)
    });
    assert_eq!(wall.count(), 0);
}

#[test]
fn round_bodies_keep_their_volume() {
    let a = ball([0.0; 3], 10.0, 24);
    for at in [
        [6.0, 1.0, 2.0],
        [0.0, 0.0, 7.0],
        [0.1, 0.0, 0.0],
        [20.0, 0.0, 0.0],
    ] {
        let b = ball(at, 8.0, 17);
        let shared = joined(&a, &b, Join::Shared);
        let (va, vb) = (volume(&a), volume(&b));
        near(joined(&a, &b, Join::Less), va - shared);
        near(joined(&b, &a, Join::Less), vb - shared);
        near(joined(&a, &b, Join::Both), va + vb - shared);
    }
}

#[test]
fn many_steps_in_a_row_stay_closed() {
    let mut mesh = block([0.0; 3], [60.0, 40.0, 8.0]);
    let mut want = volume(&mesh);
    for i in 0..12 {
        let (x, y) = (6.0 + (i % 4) as f32 * 15.0, 7.0 + (i / 4) as f32 * 12.0);
        // Abwechselnd eine Mulde und ein Knopf
        let b = ball([x, y, 8.0], 5.0, 9);
        let how = if i % 2 == 0 { Join::Less } else { Join::Both };
        let solid = |m: &[Triangle]| Solid::new(m.iter().copied()).expect("closed");
        mesh = join(&solid(&mesh), &solid(&b), how);
        let half = volume(&b) / 2.0;
        want += if how == Join::Less { -half } else { half };
        near(volume(&mesh), want);
    }
}

#[test]
fn parts_are_joined_where_they_stand() {
    let mut a = Part::new("Platte".into(), block([0.0; 3], [40.0, 40.0, 10.0]));
    let mut b = Part::new("Stift".into(), block([0.0; 3], [6.0, 6.0, 30.0]));
    (a.at, b.at) = ([100.0, 100.0], [110.0, 90.0]);
    let c = a.join(&b, Join::Both, 0).unwrap();
    assert_eq!(c.size(), [40.0, 40.0, 30.0]);
    assert_eq!((c.at, c.lift, &*c.name), ([100.0, 100.0], 0.0, "Platte"));
    // Über dem Teil: Es bleibt ein Loch bis auf 4 mm
    b.lift = 4.0;
    let d = a.join(&b, Join::Less, 0).unwrap();
    let mesh: Vec<Triangle> = d.placed().collect();
    near(volume(&mesh), 16000.0 - 36.0 * 6.0);
    assert_eq!(b.join(&a, Join::Less, 0).unwrap().lift, 10.0);
    assert_eq!(a.join(&a, Join::Less, 0).unwrap_err(), JoinError::Empty);
    let open = Part::new("Blatt".into(), block([0.0; 3], [5.0; 3])[..9].to_vec());
    assert_eq!(
        a.join(&open, Join::Both, 0).unwrap_err(),
        JoinError::Open("Blatt".into())
    );
}
