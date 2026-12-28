//! Prüft Schnitte an Körpern mit Löchern, Stufen und Fehlern.

use super::*;
use std::collections::HashMap;

/// Ein stehendes Prisma: gleiche Umrisse unten und oben, Löcher im Uhrzeigersinn.
pub(crate) fn prism(rings: &[Vec<[f32; 2]>], from: f32, to: f32) -> Vec<Triangle> {
    let mut out = Vec::new();
    for t in fill(rings.to_vec()).unwrap() {
        let at = |z: f32| t.map(|p| [p[0], p[1], z]);
        let low = at(from);
        out.extend([at(to), [low[0], low[2], low[1]]]);
    }
    for r in rings {
        for (i, a) in r.iter().enumerate() {
            let b = r[(i + 1) % r.len()];
            let p = |s: [f32; 2], z: f32| [s[0], s[1], z];
            out.push([p(*a, from), p(b, from), p(b, to)]);
            out.push([p(*a, from), p(b, to), p(*a, to)]);
        }
    }
    out
}

pub(crate) fn square(a: f32, b: f32) -> Vec<[f32; 2]> {
    vec![[a, a], [b, a], [b, b], [a, b]]
}

fn circle(r: f32, n: i32) -> Vec<[f32; 2]> {
    let at = |i: i32| i as f32 / n as f32 * std::f32::consts::TAU;
    (0..n.abs())
        .map(|i| [20.0 + r * at(i).cos(), 20.0 + r * at(i).sin()])
        .collect()
}

pub(crate) fn volume(p: &Part) -> f64 {
    let one = |[a, b, c]: Triangle| {
        let [a, b, c] = [a, b, c].map(|p| p.map(f64::from));
        a[0] * (b[1] * c[2] - b[2] * c[1])
            + a[1] * (b[2] * c[0] - b[0] * c[2])
            + a[2] * (b[0] * c[1] - b[1] * c[0])
    };
    p.placed().map(one).sum::<f64>() / 6.0
}

/// Jede Kante hat genau einen Nachbarn in Gegenrichtung.
pub(crate) fn is_tight(p: &Part) -> bool {
    let bits = |p: Point| p.map(|v| (v + 0.0).to_bits());
    let mut open: HashMap<_, i32> = HashMap::new();
    for t in p.placed() {
        for k in 0..3 {
            let (a, b) = (bits(t[k]), bits(t[(k + 1) % 3]));
            *open.entry((a, b)).or_default() += 1;
            *open.entry((b, a)).or_default() -= 1;
        }
    }
    open.values().all(|n| *n == 0)
}

#[test]
fn both_halves_are_closed_and_lose_nothing() {
    let tube = prism(&[square(0.0, 40.0), circle(12.0, -48)], 0.0, 30.0);
    let mut p = Part::new("Rohr".into(), tube);
    p.at = [100.0, 90.0];
    p.turn(0, 20.0);
    p.turn(2, 35.0);
    let all = volume(&p);
    for axis in 0..3 {
        let b = p.bounds();
        for k in [0.13, 0.5, 0.8] {
            let at = b.min[axis] + (b.max[axis] - b.min[axis]) * k;
            let [low, high] = p.split(axis, at, &[]).unwrap();
            assert!(is_tight(&low) && is_tight(&high), "{axis} {k}");
            assert!((volume(&low) + volume(&high) - all).abs() < all * 1e-4);
            assert!((low.size()[axis] + high.size()[axis] - p.size()[axis]).abs() < 0.01);
            assert!(low.bounds().min[2].abs() < 1e-3 && high.bounds().min[2].abs() < 1e-3);
            if axis < 2 {
                assert!(
                    (low.bounds().max[axis] - at).abs() < 0.01,
                    "it stays where it was"
                );
            }
        }
    }
}

/// Genau auf einer Stufe: Sockel und Zapfen gehen sauber auseinander.
#[test]
fn a_cut_exactly_on_a_step_separates_cleanly() {
    let mut mesh = prism(&[square(0.0, 40.0)], 0.0, 5.0);
    // Die Oberseite des Sockels bekommt statt des Deckels einen Ring um den Zapfen
    mesh.retain(|t| !t.iter().all(|p| p[2] == 5.0));
    let ring = [square(0.0, 40.0), circle(10.0, -32)];
    let up = |z: f32| move |t: [[f32; 2]; 3]| t.map(|p| [p[0], p[1], z]);
    mesh.extend(fill(ring.to_vec()).unwrap().into_iter().map(up(5.0)));
    let mut post = prism(&[circle(10.0, 32)], 5.0, 20.0);
    post.retain(|t| !t.iter().all(|p| p[2] == 5.0));
    // Beide Kreise haben dieselben Ecken
    let ends: Vec<_> = circle(10.0, 32);
    for p in post.iter_mut().chain(&mut mesh).flatten() {
        if let Some(e) = ends
            .iter()
            .find(|e| (e[0] - p[0]).hypot(e[1] - p[1]) < 0.01)
        {
            (p[0], p[1]) = (e[0], e[1]);
        }
    }
    mesh.extend(post);
    let p = Part::new("Zapfen".into(), mesh);
    assert!(is_tight(&p));
    let [low, high] = p.split(2, 5.0, &[]).unwrap();
    assert!(is_tight(&low) && is_tight(&high));
    assert!(
        (high.size()[0] - 20.0).abs() < 0.01,
        "no sheet is left hanging"
    );
    assert!((low.size()[2] - 5.0).abs() < 0.01);
}

#[test]
fn a_cut_beside_the_part_or_through_a_gap_is_refused() {
    let mut mesh = prism(&[square(0.0, 40.0)], 0.0, 30.0);
    let p = Part::new("Klotz".into(), mesh.clone());
    for at in [-3.0, 0.0, 30.0, 44.0] {
        assert_eq!(p.split(2, at, &[]).unwrap_err(), SplitError::Beside, "{at}");
    }
    mesh.pop();
    let p = Part::new("Offen".into(), mesh);
    assert_eq!(p.split(2, 15.0, &[]).unwrap_err(), SplitError::Broken);
}

/// Manche Zeichenprogramme lassen Flächen im Inneren zurück. Sie dürfen nichts abtrennen.
#[test]
fn a_loose_sheet_inside_does_not_stop_the_cut() {
    let solid = prism(&[square(0.0, 40.0)], 0.0, 30.0);
    let whole = Part::new("Klotz".into(), solid.clone());
    let a = [[0.0, 0.0, 0.0], [40.0, 40.0, 0.0], [40.0, 40.0, 30.0]];
    let b = [[0.0, 0.0, 0.0], [40.0, 40.0, 30.0], [0.0, 0.0, 30.0]];
    // Einmal von Wand zu Wand, einmal endet sie mitten im Teil
    let ways = [(false, 40.0), (true, 40.0), (false, 25.0), (true, 25.0)];
    for ((flip, far), repaired) in ways.into_iter().flat_map(|w| [(w, false), (w, true)]) {
        let [a, b] = [a, b].map(|t| t.map(|p| p.map(|v| if v == 40.0 { far } else { v })));
        let mut mesh = solid.clone();
        let sheet = [a, b].map(|t| if flip { [t[0], t[2], t[1]] } else { t });
        mesh.extend(sheet);
        if repaired {
            crate::mend(&mut mesh);
        }
        let [low, _] = Part::new("Klotz".into(), mesh).split(2, 12.0, &[]).unwrap();
        let [want, _] = whole.split(2, 12.0, &[]).unwrap();
        let lid = |p: &Part| -> f32 {
            let top = p
                .placed()
                .filter(|t| t.iter().all(|p| (p[2] - 12.0).abs() < 1e-3));
            top.map(|[a, b, c]| (b[0] - a[0]) * (c[1] - a[1]) - (b[1] - a[1]) * (c[0] - a[0]))
                .sum()
        };
        assert!((lid(&low) - lid(&want)).abs() < 0.1);
    }
}
