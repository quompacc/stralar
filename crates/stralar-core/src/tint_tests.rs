use super::*;
use crate::cut::tests::cuboid;
use crate::{Kind, LayerPlan, Params, Share, cut, heights, order, plan};

const SIZE: [f32; 3] = [30.0, 20.0, 8.0];

/// Ein Klotz, dessen Dreiecke `pick` nach Nummer der Fläche verteilt: unten, oben, vorne,
/// hinten, links, rechts.
fn block(size: [f32; 3], pick: impl Fn(usize) -> usize) -> (Vec<LayerPlan>, Params) {
    let t = cuboid([0.0; 3], size);
    let mut faces: Faces = Vec::new();
    for (i, t) in t.iter().enumerate() {
        let tool = pick(i / 2);
        match faces.iter_mut().find(|f| f.0 == tool) {
            Some(f) => f.1.push(*t),
            None => faces.push((tool, vec![*t])),
        }
    }
    let layers = heights(f64::from(size[2]), 0.2, 0.2);
    let p = Params {
        tints: tints(&faces, &layers, Watch::idle()).unwrap(),
        inner_bridge: 0.45,
        narrow: 3.0,
        ..Params::default()
    };
    let cuts = cut(&t, &layers, Watch::idle()).unwrap();
    (plan(&cuts, &p, Watch::idle()).unwrap(), p)
}

fn share(l: &LayerPlan, tool: usize) -> Option<&Share> {
    l.shares.iter().find(|s| s.tool == tool)
}

fn outer(s: &Share) -> f64 {
    let walls = s.walls.iter().filter(|w| w.index == 0);
    walls.map(Wall::length).sum()
}

fn lines(s: &Share) -> f64 {
    let sparse = s.sparse.iter().flat_map(|f| &f.lines);
    let full = s.solid.iter().chain(&s.top).flatten();
    let all = sparse.chain(full).chain(&s.inner).chain(&s.bridge);
    all.flat_map(|l| l.windows(2))
        .map(|w| (w[0][0] - w[1][0]).hypot(w[0][1] - w[1][1]))
        .sum()
}

#[test]
fn a_painted_side_colours_only_its_walls() {
    let (plans, p) = block(SIZE, |f| usize::from(f == 2));
    let (plain, _) = block(SIZE, |_| 0);
    for (i, (l, q)) in plans.iter().zip(&plain).enumerate() {
        let (own, other) = (share(l, 0).unwrap(), share(l, 1));
        if i + 1 == plans.len() {
            assert!(
                other.is_none_or(|s| outer(s) == 0.0),
                "the top is not painted"
            );
            continue;
        }
        let other = other.unwrap();
        // Genau bis in die Ecken
        assert!((outer(other) - 29.6).abs() < 0.2, "{i}: {}", outer(other));
        assert!(
            other
                .walls
                .iter()
                .all(|w| !w.closed && w.points[0][1] < 3.0)
        );
        assert_eq!(lines(other), 0.0, "{i}");
        // Beim Teilen geht nichts verloren
        let all = |l: &LayerPlan| l.walls().map(Wall::area).sum::<f64>();
        assert!((all(l) - all(q)).abs() < 1e-6, "{i}");
        assert!((lines(own) - lines(&q.shares[0])).abs() < 1e-6);
    }
    // Je Schicht nur ein Wechsel
    let steps = order(&plans, &p, Watch::idle()).unwrap();
    let tools: Vec<usize> = steps.iter().flatten().map(|s| s.tool).collect();
    let changes = tools.windows(2).filter(|w| w[0] != w[1]).count();
    assert!((38..=40).contains(&changes), "{changes}");
    let kinds = steps.iter().flatten().filter(|s| s.tool == 1);
    assert!(
        kinds
            .map(|s| s.path.kind)
            .all(|k| matches!(k, Kind::OuterWall | Kind::InnerWall))
    );
}

#[test]
fn a_painted_top_is_deep_enough_and_needs_few_changes() {
    let (plans, p) = block(SIZE, |f| usize::from(f == 1));
    for (i, l) in plans.iter().enumerate() {
        let other = share(l, 1);
        assert_eq!(other.is_some(), i >= 35, "{i}");
        if let Some(s) = other {
            // Nur ganz oben auch die Außenwand
            assert_eq!(outer(s) > 90.0, i == 39, "{i}");
            assert!(lines(s) > 1000.0 || i < 36, "{i}");
        }
    }
    let steps = order(&plans, &p, Watch::idle()).unwrap();
    let tools: Vec<usize> = steps.iter().flatten().map(|s| s.tool).collect();
    assert!(tools.windows(2).filter(|w| w[0] != w[1]).count() <= 5);
}

#[test]
fn a_part_painted_all_over_is_one_material_through_and_through() {
    // Das andere ist nur die Unterseite
    let (plans, _) = block(SIZE, |f| usize::from(f != 0));
    for (i, l) in plans.iter().enumerate() {
        assert_eq!(share(l, 0).is_some(), i < 5, "{i}");
        assert!(outer(share(l, 1).unwrap()) > 90.0);
    }
}

#[test]
fn both_sides_of_a_thin_wall_keep_their_material() {
    for thick in [0.5, 0.9, 1.3] {
        let (plans, _) = block([40.0, thick, 4.0], |f| usize::from(f == 2));
        let l = &plans[8];
        // Zu dünn für zwei Bahnen gewinnt eine Seite, sonst teilen sie sich
        let long = |t| share(l, t).map_or(0.0, |s| s.walls.iter().map(Wall::length).sum::<f64>());
        assert!(long(1) > 38.0, "{thick}: {}", long(1));
        assert!(thick < 0.8 || long(0) > 38.0, "{thick}: {}", long(0));
        let count = l.walls().count();
        assert!(count < 10, "{thick}: {count} pieces");
    }
}

#[test]
fn a_wall_is_cut_where_the_material_changes() {
    let ring = vec![[0.0, 0.0], [10.0, 0.0], [10.0, 10.0], [0.0, 10.0]];
    let w = Wall::ring(ring, 0, 0.4);
    // Ein kurzes Stück zählt nicht, ein langes auch über den Anfang der Wand hinweg
    let left = |p: Spot| usize::from(p[0] < 4.0) + 2 * usize::from((p[0] - 7.0).abs() < 0.2);
    let found = runs(&w, left);
    assert!(found.iter().all(|r| r.0 < 2), "{found:?}");
    let faces = [
        (
            0,
            vec![
                [[4.0, 0.0], [10.0, 0.0]],
                [[10.0, 0.0], [10.0, 10.0]],
                [[10.0, 10.0], [4.0, 10.0]],
            ],
        ),
        (
            1,
            vec![
                [[4.0, 10.0], [0.0, 10.0]],
                [[0.0, 10.0], [0.0, 0.0]],
                [[0.0, 0.0], [4.0, 0.0]],
            ],
        ),
    ];
    let tint = Tint {
        rim: Rim::new(faces.iter().map(|f| (f.0, &f.1[..]))),
        ..Tint::default()
    };
    for shift in [0.0, 0.4, -0.4] {
        let all = tint.divide(&w, shift);
        assert_eq!(all.len(), 2);
        let long: f64 = all.iter().map(|w| w.1.length()).sum();
        assert!((long - 40.0).abs() < 1e-9);
        for (tool, w) in &all {
            let want = if *tool == 0 { 22.0 } else { 18.0 };
            assert!((w.length() - want).abs() < 0.1, "{}", w.length());
        }
    }
}
