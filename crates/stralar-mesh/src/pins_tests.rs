//! Prüft Lage, Löcher und Passung der Stifte.

use super::*;
use crate::split::tests::{is_tight, prism, square, volume};

fn block(rings: &[Vec<Spot>], high: f32) -> Part {
    let mut p = Part::new("Klotz".into(), prism(rings, 0.0, high));
    p.at = [100.0, 100.0];
    p
}

#[test]
fn both_halves_get_the_same_holes_and_stay_closed() {
    for axis in 0..3 {
        let p = block(&[square(0.0, 40.0)], 40.0);
        let at = p.bounds().min[axis] + 20.0;
        let pins = p.pins(axis, at);
        assert_eq!(pins.len(), 2, "axis {axis}: {pins:?}");
        let whole = p.split(axis, at, &[]).unwrap();
        let halves = p.split(axis, at, &pins).unwrap();
        for (a, b) in whole.iter().zip(&halves) {
            assert!(is_tight(b));
            // Zylinder, Kegel und Weitung, das Vieleck ist etwas kleiner als der Kreis
            let hole = |p: &Pin| {
                let r = f64::from(p.size / 2.0 + PLAY);
                let m = f64::from(MOUTH);
                let wide = m * m * (r + m / 3.0);
                std::f64::consts::PI * (r * r * (f64::from(p.deep) + r / 3.0) + wide)
            };
            let gone = volume(a) - volume(b);
            let want: f64 = pins.iter().map(hole).sum();
            assert!((gone / want - 1.0).abs() < 0.01, "{gone} {want}");
            assert_eq!(a.size(), b.size(), "nothing breaks through");
        }
    }
}

#[test]
fn a_hole_never_comes_out_at_the_side() {
    // Ein Rohr mit eckiger, 8 mm breiter Wand
    let inner: Vec<Spot> = square(8.0, 52.0).into_iter().rev().collect();
    let p = block(&[square(0.0, 60.0), inner], 40.0);
    let pins = p.pins(2, 20.0);
    assert!(pins.len() >= 2);
    for pin in pins {
        let [x, y] = pin.at.map(|v| (v - 70.0).min(130.0 - v));
        let need = pin.size / 2.0 + PLAY + WALL - 0.01;
        let inside = (8.0 - x).max(0.0).hypot((8.0 - y).max(0.0));
        let inside = if x.max(y) > 8.0 {
            8.0 - x.min(y)
        } else {
            inside
        };
        assert!(x.min(y) >= need && inside >= need, "{pin:?}");
    }
    // Kurz unter der Oberseite ist kein Loch tief genug
    assert!(p.pins(2, 38.0).is_empty());
}

#[test]
fn every_face_of_the_cut_is_held() {
    let legs = [square(0.0, 15.0), {
        square(0.0, 15.0)
            .iter()
            .map(|p| [p[0] + 50.0, p[1]])
            .collect()
    }];
    let p = block(&legs, 40.0);
    let pins = p.pins(2, 20.0);
    let left = pins.iter().filter(|p| p.at[0] < 100.0).count();
    assert!(left > 0 && left < pins.len(), "{pins:?}");
    // Ein dünnes Blech hat keinen Platz
    assert!(block(&[square(0.0, 3.0)], 40.0).pins(2, 20.0).is_empty());
}

#[test]
fn pins_fit_their_holes_and_lie_flat() {
    let p = block(&[square(0.0, 40.0)], 40.0);
    let pins = p.pins(2, 20.0);
    let made = pins_part("Stifte".into(), &pins);
    assert!(is_tight(&made) && volume(&made) > 0.0);
    let (size, pin) = (made.size(), pins[0]);
    assert!((size[0] - 2.0 * (pin.deep - SHORT)).abs() < 1e-3);
    assert!((size[2] - pin.size * (1.0 + FLAT) / 2.0).abs() < 0.05);
    // Eine ebene Fläche liegt auf
    let flat = made.placed().filter(|t| t.iter().all(|p| p[2] < 1e-3));
    assert!(flat.count() >= 2 * pins.len());
}

#[test]
fn a_cavity_below_the_cut_is_left_alone() {
    // Unter der Mitte des Schnitts liegt nach 4 mm eine Kammer
    let whole = block(&[square(0.0, 40.0)], 40.0);
    let mut room = block(&[square(0.0, 24.0)], 10.0);
    room.lift = 6.0;
    let p = whole.join(&room, crate::Join::Less, 0).unwrap();
    let pins = p.pins(2, 20.0);
    assert!(!pins.is_empty());
    for pin in pins {
        let out = pin.at.map(|v| (v - 100.0).abs() - 12.0);
        assert!(out[0].max(out[1]) >= pin.size / 2.0 + PLAY, "{pin:?}");
    }
}
