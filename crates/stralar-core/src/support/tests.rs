use super::*;
use crate::adaptive::trace;
use crate::cut::cut;
use crate::cut::tests::cuboid;
use crate::heights;
use crate::region::{Spot, square};

/// Tisch mit einem Bein: Platte 40 × 40 ab 20 mm Höhe.
fn table() -> Vec<Cut> {
    let mut t = cuboid([0.0, 0.0, 0.0], [6.0, 40.0, 20.0]);
    t.extend(cuboid([0.0, 0.0, 20.0], [40.0, 40.0, 23.0]));
    slices(&t, 23.0)
}

fn slices(t: &[stralar_mesh::Triangle], top: f64) -> Vec<Cut> {
    cut(t, &heights(top, 0.2, 0.2), Watch::idle()).unwrap()
}

fn run(cuts: &[Cut], s: &Support) -> Vec<SupportLayer> {
    run_painted(cuts, s, &[])
}

fn run_painted(cuts: &[Cut], s: &Support, marks: &[Marks]) -> Vec<SupportLayer> {
    let outlines: Vec<Region> = cuts.iter().map(|c| c.region.clone()).collect();
    support(&outlines, cuts, s, marks, [0.4, 0.4], Watch::idle()).unwrap()
}

fn volume(layers: &[SupportLayer]) -> f64 {
    let walls = layers
        .iter()
        .flat_map(|l| l.walls.iter().chain(&l.dense_walls));
    let lines = layers
        .iter()
        .flat_map(|l| l.lines.iter().chain(&l.dense_lines));
    let far = |l: &Line| {
        l.windows(2)
            .map(|w| crate::thin::far(w[0], w[1]))
            .sum::<f64>()
    };
    0.2 * (walls.map(Wall::area).sum::<f64>() + 0.4 * lines.map(far).sum::<f64>())
}

/// Nichts berührt das Teil, nichts hängt frei, und alle Bahnen liegen in der Fläche.
fn sound(cuts: &[Cut], layers: &[SupportLayer], s: &Support) {
    for (i, l) in layers.iter().enumerate() {
        let near = cuts[i].region.grown(s.side_gap - 0.05);
        assert!(l.area.within(&near).area() < 0.01, "touches in layer {i}");
        for k in [i.wrapping_sub(1), i + 1] {
            if let Some(c) = cuts.get(k) {
                assert!(
                    l.area.within(&c.region).area() < 0.01,
                    "no air at layer {i}"
                );
            }
        }
        if i > 1 {
            let ground = [&layers[i - 1].area, &cuts[i - 2].region];
            let held = l.area.touching(&ground, 0.0).area();
            assert!((held - l.area.area()).abs() < 0.01, "floats in layer {i}");
        }
        let room = l.area.grown(0.05);
        for w in l.walls.iter().chain(&l.dense_walls) {
            assert!(
                w.points.iter().all(|p| room.contains(*p)),
                "wall in layer {i}"
            );
        }
    }
}

#[test]
fn both_kinds_hold_the_whole_table() {
    let cuts = table();
    for kind in [Kind::Tree, Kind::Column] {
        let s = Support {
            kind,
            ..Support::default()
        };
        let l = run(&cuts, &s);
        sound(&cuts, &l, &s);
        // Schicht 100 ist die erste der Platte, 99 bleibt Luft
        assert!(l[99].area.is_empty());
        assert_eq!(l[98].level, Some(0));
        assert_eq!(l[96].level, Some(2));
        assert_eq!(l[95].level, None);
        let held = l[98].dense.area();
        assert!((held - 33.5 * 40.0).abs() < 10.0, "{kind:?} holds {held}");
        assert!(l[100..].iter().all(|l| l.area.is_empty()));
        println!("{kind:?}: {:.0} mm³", volume(&l));
    }
}

#[test]
fn a_tree_is_thick_below_and_fine_above() {
    let l = run(&table(), &Support::default());
    let count = |i: usize| l[i].area.islands().len();
    println!("{:?}", (0..98).step_by(8).map(count).collect::<Vec<_>>());
    assert!(count(90) > 40);
    assert!(count(1) * 2 < count(90));
    let mean = |i: usize| l[i].area.area() / count(i) as f64;
    assert!(mean(1) > 2.5 * mean(90), "{} {}", mean(1), mean(90));
}

/// Was die Schicht `l` trägt, wenn jede um `step` überstehen darf. Ein schmaler Spalt zwischen
/// zwei Zweigen wird überspannt, er hat auf beiden Seiten Halt.
fn held(l: &SupportLayer, step: f64) -> Region {
    l.area.without_slits(1.0).grown(step)
}

#[test]
fn every_disk_stands_on_the_one_below() {
    let l = run(&table(), &Support::default());
    for i in 1..95 {
        let free = l[i].area.minus(&held(&l[i - 1], 0.3)).without_narrow(0.05);
        let wide = free.bounds();
        assert!(free.area() < 0.05, "layer {i}: {} {wide:?}", free.area());
    }
}

#[test]
fn it_stands_on_the_part_only_if_allowed() {
    // Ein Dach über einer Bodenplatte, die überall übersteht
    let mut t = cuboid([-15.0, -15.0, 0.0], [55.0, 55.0, 2.0]);
    t.extend(cuboid([0.0, 0.0, 2.0], [6.0, 40.0, 12.0]));
    t.extend(cuboid([0.0, 0.0, 12.0], [25.0, 40.0, 14.0]));
    let cuts = slices(&t, 14.0);
    for kind in [Kind::Tree, Kind::Column] {
        let mut s = Support {
            kind,
            ..Support::default()
        };
        let l = run(&cuts, &s);
        sound(&cuts, &l, &s);
        assert!(l[10].area.is_empty(), "one layer of air on the part");
        assert_eq!(l[11].level, Some(0), "{kind:?}");
        assert!(!l[30].area.is_empty());
        s.plate_only = true;
        assert!(run(&cuts, &s).iter().all(|l| l.area.is_empty()), "{kind:?}");
    }
}

#[test]
fn a_hole_in_the_part_lets_only_its_own_column_through() {
    let mut t = cuboid([-15.0, -15.0, 0.0], [8.0, 55.0, 2.0]);
    t.extend(cuboid([14.0, -15.0, 0.0], [55.0, 55.0, 2.0]));
    t.extend(cuboid([0.0, 0.0, 2.0], [6.0, 40.0, 12.0]));
    t.extend(cuboid([0.0, 0.0, 12.0], [25.0, 40.0, 14.0]));
    let s = Support {
        kind: Kind::Column,
        plate_only: true,
        ..Support::default()
    };
    let l = run(&slices(&t, 14.0), &s);
    // Der Spalt ist 6 mm breit, zu beiden Seiten bleibt Abstand
    let (a, b) = l[30].area.bounds().unwrap();
    assert!(b[0] - a[0] < 6.5, "{a:?} {b:?}");
}

#[test]
fn slopes_count_from_the_angle_on() {
    let cone = |angle: f64, layers: usize| {
        let layer = |i: usize| {
            let half = 5.0 + i as f64 * 0.2 * angle.to_radians().tan();
            Cut {
                z: (i + 1) as f64 * 0.2,
                height: 0.2,
                region: square(-half, -half, 2.0 * half),
            }
        };
        (0..layers).map(layer).collect::<Vec<_>>()
    };
    for kind in [Kind::Tree, Kind::Column] {
        let s = Support {
            kind,
            ..Support::default()
        };
        assert!(run(&cone(48.0, 60), &s).iter().all(|l| l.area.is_empty()));
        for (angle, layers) in [(55.0, 50), (65.0, 40), (80.0, 20)] {
            let cuts = cone(angle, layers);
            let start = std::time::Instant::now();
            let l = run(&cuts, &s);
            println!("{kind:?} {angle}: {:?} {:.0}", start.elapsed(), volume(&l));
            sound(&cuts, &l, &s);
            let dense = l.iter().filter(|l| !l.dense.is_empty()).count();
            assert!(dense + 6 > layers, "{kind:?} {angle}: {dense} of {layers}");
        }
    }
}

#[test]
fn bridges_and_small_steps_can_stay_free() {
    let mut t = cuboid([0.0, 0.0, 0.0], [5.0, 20.0, 10.0]);
    t.extend(cuboid([20.0, 0.0, 0.0], [25.0, 20.0, 10.0]));
    t.extend(cuboid([0.0, 0.0, 10.0], [25.0, 20.0, 12.0]));
    let cuts = slices(&t, 12.0);
    let mut s = Support::default();
    let any = |s: &Support| run(&cuts, s).iter().any(|l| !l.area.is_empty());
    assert!(any(&s));
    s.skip_bridges = true;
    assert!(!any(&s));
    s.longest_bridge = 10.0;
    assert!(any(&s), "too long to bridge");
    let mut step = cuboid([0.0, 0.0, 0.0], [20.0, 20.0, 10.0]);
    step.extend(cuboid([-0.4, -0.4, 10.0], [20.4, 20.4, 12.0]));
    assert!(
        run(&slices(&step, 12.0), &Support::default())
            .iter()
            .all(|l| l.area.is_empty())
    );
}

#[test]
fn the_same_part_gives_the_same_tree() {
    let s = Support::default();
    assert_eq!(run(&table(), &s), run(&table(), &s));
}

/// Aufgemalt: nur dort stützen, und frei lassen, was frei bleiben soll.
#[test]
fn paint_decides_where_supports_go() {
    let cuts = table();
    let under = |r: Region| {
        let mut m = vec![Marks::default(); cuts.len()];
        m[100].held = r;
        m
    };
    for kind in [Kind::Tree, Kind::Column] {
        let auto = Support {
            kind,
            ..Support::default()
        };
        let manual = Support {
            everywhere: false,
            ..auto.clone()
        };
        assert!(run(&cuts, &manual).iter().all(|l| l.area.is_empty()));
        let spot = square(25.0, 10.0, 10.0);
        let only = run_painted(&cuts, &manual, &under(spot.clone()));
        sound(&cuts, &only, &manual);
        assert!((only[98].area.area() - 100.0).abs() < 8.0, "{kind:?}");
        // Dieselbe Stelle freigelassen: alles andere bleibt gestützt
        let mut m = vec![Marks::default(); cuts.len()];
        m[100].bare = spot.clone();
        let rest = run_painted(&cuts, &auto, &m);
        sound(&cuts, &rest, &auto);
        assert!(
            rest[98].dense.within(&spot.grown(-1.0)).area() < 0.5,
            "{kind:?}"
        );
        let all = run(&cuts, &auto)[98].dense.area();
        assert!((all - rest[98].dense.area() - 100.0).abs() < 12.0);
    }
}

/// Ein Dach über einer Bodenplatte, beide enden an derselben Kante: Dort endeten Stämme mit der
/// Hälfte ihres Fußes in der Luft.
#[test]
fn nothing_sticks_out_over_the_edge_it_stands_on() {
    let block = |low: Spot, high: Spot| {
        Region::new([vec![low, [high[0], low[1]], high, [low[0], high[1]]]])
    };
    let wall = block([0.0, 0.0], [36.0, 4.0]);
    let foot = block([0.0, 0.0], [36.0, 18.0]);
    let cuts: Vec<Cut> = (0..90)
        .map(|i| Cut {
            z: 0.2 * f64::from(i) + 0.1,
            height: 0.2,
            region: match i {
                0..15 | 75.. => foot.clone(),
                _ => wall.clone(),
            },
        })
        .collect();
    for gap in [0.0, 0.2] {
        let s = Support {
            gap,
            ..Support::default()
        };
        let layers = run(&cuts, &s);
        let first = if gap > 0.0 { 16 } else { 15 };
        let step = 0.2 * s.branch_angle.to_radians().tan() + 0.1;
        assert!(!layers[40].area.is_empty(), "nothing to check");
        // Der Spalt zwischen Teil und Nachbarstamm wird überspannt, er hat auf beiden Seiten Halt
        let below = layers[first - 1].area.plus(&foot).without_slits(1.1);
        let out = layers[first].area.minus(&below.grown(step));
        assert!(
            out.area() < 0.05,
            "gap {gap}: {} mm² of the feet hang in the air, {:?}",
            out.area(),
            out.bounds()
        );
        for i in first + 1..75 - s.roof - 1 {
            let out = layers[i].area.minus(&held(&layers[i - 1], step));
            let out = out.without_narrow(0.05).area();
            assert!(out < 0.05, "gap {gap}, layer {i}: {out} mm² too far out");
        }
        let roof = foot.minus(&wall.grown(1.0));
        let top = &layers[if gap > 0.0 { 73 } else { 74 }].area;
        assert!(roof.minus(top).area() < 1.0, "the roof is not held");
    }
}

/// Die dichte Schicht hat überall nah Halt, statt zwischen den Ästen durchzuhängen. Bei 2,2 mm
/// hing sie im Druck sichtbar durch.
#[test]
fn the_branches_hold_the_ceiling_everywhere() {
    let cuts = table();
    let s = Support::default();
    let layers = run(&cuts, &s);
    let first = layers.iter().position(|l| !l.dense.is_empty()).unwrap();
    let below = &layers[first - 1];
    let walls = below.walls.iter().flat_map(Wall::pieces);
    let walls = walls.map(|([a, b], [v, w])| trace(a, b, v / 2.0, w / 2.0));
    let lines = below.lines.iter().flat_map(|l| l.windows(2));
    let lines = lines.map(|w| trace(w[0], w[1], 0.2, 0.2));
    let laid: Vec<Region> = walls.chain(lines).collect();
    let free = layers[first].dense.minus(&Region::all(&laid).grown(1.0));
    let share = free.area() / layers[first].dense.area();
    assert!(
        share < 0.03,
        "{share:.3} hangs more than 1 mm from its hold"
    );
}

/// Sockel `base` × `base` × 6 mm mit Mast in der Mitte und einem Arm ab `z`.
fn mast(base: f64, z: f64) -> Vec<Cut> {
    let (b, z) = (base as f32, z as f32);
    let m = b / 2.0;
    let mut t = cuboid([0.0, 0.0, 0.0], [b, b, 6.0]);
    t.extend(cuboid([m - 2.0, m - 2.0, 6.0], [m + 2.0, m + 2.0, z]));
    t.extend(cuboid([m - 2.0, m - 2.0, z], [m + 12.0, m + 2.0, z + 2.0]));
    slices(&t, f64::from(z) + 2.0)
}

/// Schicht, die knapp über `z` liegt.
fn at(cuts: &[Cut], z: f64) -> usize {
    cuts.iter().position(|c| c.z > z).unwrap()
}

#[test]
fn trunks_pass_the_part_on_their_way_to_the_plate() {
    // Vom Arm bis neben den Sockel sind es 8 mm zur Seite bei 34 mm Höhe
    let (cuts, s) = (mast(40.0, 40.0), Support::default());
    let layers = run(&cuts, &s);
    sound(&cuts, &layers, &s);
    let over = |z: f64| layers[at(&cuts, z)].area.within(&square(0.0, 0.0, 40.0));
    assert!(!layers[0].area.is_empty());
    assert!(over(6.5).is_empty(), "{:?}", over(6.5).bounds());
}

#[test]
fn a_trunk_on_a_slope_keeps_its_whole_foot() {
    // Unter dem Arm fällt der Sockel nach rechts ab, und zum Druckbett ist es zu weit
    let mut t = cuboid([0.0, 0.0, 0.0], [120.0, 120.0, 2.0]);
    for k in 0..40 {
        let (k, z) = (k as f32, 2.0 + 0.2 * k as f32);
        t.extend(cuboid([0.0, 0.0, z], [82.0 - 0.6 * k, 120.0, z + 0.2]));
    }
    t.extend(cuboid([50.0, 58.0, 10.0], [54.0, 62.0, 30.0]));
    t.extend(cuboid([50.0, 58.0, 30.0], [72.0, 62.0, 32.0]));
    let (cuts, s) = (slices(&t, 32.0), Support::default());
    let layers = run(&cuts, &s);
    sound(&cuts, &layers, &s);
    let stands: f64 = (2..at(&cuts, 11.0))
        .map(|i| {
            let new = layers[i].area.minus(&layers[i - 1].area);
            new.within(&cuts[i - 2].region).area()
        })
        .sum();
    let above = layers[at(&cuts, 12.0)].area.area();
    assert!(stands > 0.9 * above, "{stands} of {above}");
}

#[test]
fn a_tooth_next_to_a_wall_is_held() {
    // Es fängt in der Luft an, die Wand daneben trägt es noch nicht
    let mut t = cuboid([0.0, 0.0, 0.0], [5.0, 10.0, 16.0]);
    t.extend(cuboid([5.8, 4.0, 10.0], [6.1, 4.6, 16.0]));
    t.extend(cuboid([0.0, 0.0, 16.0], [6.1, 10.0, 18.0]));
    let cuts = slices(&t, 18.0);
    let layers = run(&cuts, &Support::default());
    let below = &layers[at(&cuts, 10.1) - 2].area;
    assert!(below.contains([5.95, 4.3]), "{:?}", below.bounds());
}
