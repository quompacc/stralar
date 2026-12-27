//! Prüft die Lage der Naht an einfachen Formen.

use super::*;
use crate::region::square;
use crate::share::Share;

fn layers(shape: impl Fn(usize) -> Region) -> Vec<LayerPlan> {
    (0..30)
        .map(|i| {
            let outline = shape(i);
            let ring = outline.grown(-0.2);
            LayerPlan {
                shares: vec![Share {
                    walls: ring.loops().map(|l| Wall::ring(l, 0, 0.4)).collect(),
                    ..Share::default()
                }],
                outline,
                ..LayerPlan::default()
            }
        })
        .collect()
}

fn found(l: &[LayerPlan], at: SeamAt) -> Vec<Spot> {
    let s = Seam {
        at,
        ..Seam::default()
    };
    let all = seams(l, &s, Watch::idle()).unwrap();
    all.iter().map(|l| l[0].unwrap()).collect()
}

fn longest_jump(s: &[Spot]) -> f64 {
    s.windows(2).map(|w| far(w[0], w[1])).fold(0.0, f64::max)
}

fn circle(at: Spot, r: f64, turned: f64) -> Region {
    Region::new([(0..90)
        .map(|i| (f64::from(i) * 4.0 + turned).to_radians())
        .map(|a| [at[0] + r * a.cos(), at[1] + r * a.sin()])
        .collect()])
}

#[test]
fn the_line_stays_straight_on_a_leaning_cone() {
    // Die Ecken der Kreise liegen in jeder Schicht anders
    let l = layers(|i| circle([i as f64 * 0.1, 0.0], 20.0 - i as f64 * 0.1, i as f64 * 1.7));
    let s = found(&l, SeamAt::Aligned);
    assert!(longest_jump(&s) < 0.25, "{}", longest_jump(&s));
    assert!(longest_jump(&found(&l, SeamAt::Random)) > 10.0);
}

#[test]
fn it_hides_in_the_inner_corner() {
    // Ein Winkel, dessen einspringende Ecke bei 10, 10 liegt
    let l = layers(|_| square(0.0, 0.0, 20.0).minus(&square(10.0, 10.0, 20.0)));
    for at in [SeamAt::Aligned, SeamAt::Sharpest] {
        for s in found(&l, at) {
            assert!(far(s, [9.8, 9.8]) < 0.01, "{at:?} {s:?}");
        }
    }
    assert!(far(found(&l, SeamAt::Back)[3], [0.2, 19.8]) < 0.01);
}

#[test]
fn it_keeps_off_the_overhang() {
    // Ab Schicht 15 ragt der hintere Teil frei heraus
    let l = layers(|i| {
        let foot = square(0.0, 0.0, 20.0);
        if i < 15 {
            foot
        } else {
            foot.plus(&square(0.0, 5.0, 20.0))
        }
    });
    let mut s = Seam {
        at: SeamAt::Back,
        ..Seam::default()
    };
    let y = |s: &Seam| seams(&l, s, Watch::idle()).unwrap()[15][0].unwrap()[1];
    assert!(y(&s) > 24.0);
    s.off_overhangs = true;
    assert!(y(&s) < 20.0);
}

/// Ein Zylinder, vorne bei x = 20 bemalt.
#[test]
fn it_goes_where_it_was_painted() {
    let mut l = layers(|i| circle([0.0, 0.0], 20.0, i as f64 * 1.7));
    for p in &mut l[5..25] {
        p.seam.here = vec![[[20.0, -2.0], [20.0, 2.0]]];
    }
    for at in [
        SeamAt::Aligned,
        SeamAt::Nearest,
        SeamAt::Back,
        SeamAt::Random,
    ] {
        let s = Seam {
            at,
            ..Seam::default()
        };
        let all = seams(&l, &s, Watch::idle()).unwrap();
        for a in &all[5..25] {
            assert!(far(a[0].unwrap(), [19.8, 0.0]) < 1.0, "{at:?} {a:?}");
        }
        if at == SeamAt::Aligned {
            // Darüber und darunter läuft die Linie gerade weiter
            assert!(all.iter().all(|a| far(a[0].unwrap(), [19.8, 0.0]) < 1.0));
        }
    }
}

/// Ein Quader, dessen beste Ecke verboten ist, und dann alle Ecken.
#[test]
fn it_keeps_away_from_forbidden_places() {
    let corner = |x: f64, y: f64| [[x - 1.0, y], [x + 1.0, y]];
    let mut l = layers(|_| square(0.0, 0.0, 20.0));
    let free = found(&l, SeamAt::Aligned)[3];
    let (x, y) = (free[0].round(), free[1].round());
    for p in &mut l {
        p.seam.never = vec![corner(x, y)];
    }
    for at in [
        SeamAt::Aligned,
        SeamAt::Back,
        SeamAt::Random,
        SeamAt::Sharpest,
    ] {
        for s in found(&l, at) {
            assert!(far(s, free) > 0.7, "{at:?} {s:?}");
        }
    }
    let s = found(&l, SeamAt::Aligned);
    assert!(longest_jump(&s) < 0.01);
    for p in &mut l {
        p.seam.never = [(0.0, 0.0), (20.0, 0.0), (0.0, 20.0), (20.0, 20.0)]
            .map(|(x, y)| corner(x, y))
            .to_vec();
    }
    let s = found(&l, SeamAt::Aligned);
    assert!(longest_jump(&s) < 0.01 && far(s[0], [0.2, 0.2]) > 0.7);
}
