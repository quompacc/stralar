use super::*;
use crate::region::square;

const SHELL: Shell = Shell {
    count: 2,
    outer: 0.42,
    inner: 0.45,
    overlap: 0.0,
};

/// Anteile der Fläche, die leer bleiben und die doppelt gedruckt würden.
fn cover(region: &Region, w: &Walls) -> (f64, f64) {
    const GRID: f64 = 0.04;
    let (min, max) = region.bounds().unwrap();
    let (mut all, mut none, mut double) = (0.0, 0.0, 0.0);
    let count = |a: f64, b: f64| ((b - a) / GRID).ceil() as usize;
    for i in 0..count(min[0], max[0]) {
        for k in 0..count(min[1], max[1]) {
            let p = [
                min[0] + (i as f64 + 0.37) * GRID,
                min[1] + (k as f64 + 0.41) * GRID,
            ];
            if !region.contains(p) {
                continue;
            }
            all += 1.0;
            let beads = w
                .walls
                .iter()
                .filter(|w| {
                    w.pieces()
                        .any(|([a, b], [v, u])| off(p, a, b) < (v + u) / 4.0)
                })
                .count()
                + usize::from(w.inside.contains(p));
            none += f64::from(u8::from(beads == 0));
            double += f64::from(u8::from(beads > 1));
        }
    }
    (none / all, double / all)
}

fn bar(length: f64, height: f64) -> Region {
    Region::new([vec![
        [0.0, 0.0],
        [length, 0.0],
        [length, height],
        [0.0, height],
    ]])
}

fn circle(r: f64) -> Region {
    Region::new([(0..120)
        .map(|i| (f64::from(i) * 3.0).to_radians())
        .map(|a| [r * a.cos(), r * a.sin()])
        .collect()])
}

#[test]
fn a_wide_part_gets_the_same_walls_as_before() {
    let r = square(0.0, 0.0, 10.0).minus(&square(4.0, 4.0, 2.0));
    let (a, b) = (adaptive(&r, &SHELL), crate::walls::fixed(&r, &SHELL));
    assert_eq!(a.walls.len(), b.walls.len());
    for (a, b) in a.walls.iter().zip(&b.walls) {
        assert!((a.length() - b.length()).abs() < 1e-3);
    }
    assert!((a.inside.area() - b.inside.area()).abs() < 1e-3);
}

#[test]
fn every_thickness_is_filled_once() {
    let mut bad = Vec::new();
    for t in 2..=60 {
        let t = f64::from(t) * 0.05;
        let r = bar(15.0, t);
        let w = adaptive(&r, &SHELL);
        let (none, double) = cover(&r, &w);
        let flow = (w.walls.iter().map(Wall::area).sum::<f64>() + w.inside.area()) / r.area();
        println!("{t:.2} mm: leer {none:.3} doppelt {double:.3} Menge {flow:.3}");
        let narrow = w.walls.iter().flat_map(|w| &w.widths).any(|w| *w < 0.2);
        // Unter 0,2 mm wird die Raupe breiter als die Rippe
        if narrow || (t >= 0.2 && (none > 0.03 || double > 0.06 || (flow - 1.0).abs() > 0.06)) {
            bad.push(t);
        }
    }
    assert!(bad.is_empty(), "{bad:?}");
}

#[test]
fn mixed_shapes_are_filled_once() {
    let wedge = Region::new([vec![[0.0, 0.0], [30.0, 0.0], [30.0, 4.0]]]);
    let rib = square(0.0, 0.0, 10.0).plus(&Region::new([vec![
        [10.0, 4.0],
        [25.0, 4.0],
        [25.0, 4.7],
        [10.0, 4.7],
    ]]));
    let cross = bar(20.0, 0.8).plus(&Region::new([vec![
        [9.0, -8.0],
        [9.9, -8.0],
        [9.9, 9.0],
        [9.0, 9.0],
    ]]));
    let moon = circle(8.0).minus(&Region::new(
        circle(7.0)
            .loops()
            .map(|l| l.into_iter().map(|p| [p[0] + 0.8, p[1]]).collect()),
    ));
    let mut bad = Vec::new();
    for (name, r) in [
        ("Keil", wedge),
        ("Rippe", rib),
        ("Kreuz", cross),
        ("Rohr 0,6", circle(6.0).minus(&circle(5.4))),
        ("Rohr 1,0", circle(6.0).minus(&circle(5.0))),
        ("Rohr 2,0", circle(6.0).minus(&circle(4.0))),
        ("Mond", moon),
    ] {
        let w = adaptive(&r, &SHELL);
        let (none, double) = cover(&r, &w);
        println!(
            "{name}: leer {none:.3} doppelt {double:.3} Raupen {}",
            w.walls.len()
        );
        if none > 0.04 || double > 0.08 {
            bad.push(name);
        }
    }
    assert!(bad.is_empty(), "{bad:?}");
}

#[test]
fn beads_stay_inside_the_part() {
    let r = circle(6.0).minus(&circle(5.4)).plus(&bar(12.0, 0.7));
    for w in adaptive(&r, &SHELL).walls {
        let room = r.grown(0.03);
        for ([a, b], [v, _]) in w.pieces() {
            for p in [a, b] {
                assert!(room.contains(p), "{p:?} width {v}");
            }
        }
    }
}

/// Ein Stamm mit Bogen, wie beim „r“: An der Abzweigung liegt dem Rand nichts gegenüber.
#[test]
fn a_branching_letter_has_no_holes() {
    let ring = circle(3.0).minus(&circle(1.6));
    let quarter = Region::new([vec![[-4.0, 0.0], [2.2, 0.0], [2.2, 4.0], [-4.0, 4.0]]]);
    let arc = Region::new(
        ring.within(&quarter)
            .loops()
            .map(|l| l.iter().map(|p| [p[0] + 3.4, p[1] + 3.0]).collect()),
    );
    let mut bad = Vec::new();
    for stem in [0.7, 0.9, 1.1, 1.3, 1.5, 1.7, 1.9, 2.1] {
        let r = Region::new([vec![[0.0, 0.0], [stem, 0.0], [stem, 6.5], [0.0, 6.5]]]).plus(&arc);
        let made = adaptive(&r, &SHELL);
        let inside = made.inside.clone();
        let walls = made.plugged(SHELL.inner, |_| true);
        let covered: Vec<Region> = walls
            .iter()
            .flat_map(Wall::pieces)
            .map(|([a, b], [v, u])| trace(a, b, v / 2.0, u / 2.0))
            .collect();
        let left = r.minus(&Region::all(&covered)).minus(&inside);
        let hole = left.without_narrow(0.2);
        let flow = (walls.iter().map(Wall::area).sum::<f64>() + inside.area()) / r.area();
        println!(
            "Stamm {stem}: Loch {:.3} mm² Menge {flow:.3}, {:?}",
            hole.area(),
            hole.bounds()
        );
        if hole.area() > 0.01 || (flow - 1.0).abs() > 0.06 {
            bad.push(stem);
        }
    }
    assert!(bad.is_empty(), "{bad:?}");
}

#[test]
fn small_gaps_are_plugged_only_where_they_show() {
    let plug = |length: f64| Wall {
        points: vec![[0.0, 0.0], [length, 0.0]],
        widths: vec![0.2; 2],
        index: 0,
        closed: false,
    };
    let made = Walls {
        plugs: vec![plug(0.5), plug(3.0)],
        ..Walls::default()
    };
    assert_eq!(made.clone().plugged(0.4, |_| true).len(), 2);
    let hidden = made.plugged(0.4, |_| false);
    assert!(hidden.len() == 1 && hidden[0].length() > 2.0);
}
