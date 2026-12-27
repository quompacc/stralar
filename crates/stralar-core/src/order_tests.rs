use super::*;
use crate::cut::tests::cuboid;
use crate::seam::{Seam, SeamAt};
use crate::{Adhesion, Support, plan};
use crate::{Sample, cut, heights};

fn run(p: &Params) -> (Vec<LayerPlan>, Vec<Vec<Step>>) {
    // Zwei Klötze, darüber eine Platte mit Überstand
    let mut t = cuboid([0.0, 0.0, 0.0], [8.0, 20.0, 5.0]);
    t.extend(cuboid([32.0, 0.0, 0.0], [40.0, 20.0, 5.0]));
    t.extend(cuboid([-6.0, 0.0, 5.0], [40.0, 20.0, 8.0]));
    let cuts = cut(&t, &heights(8.0, 0.2, 0.2), Sample::Middle, &|| false).unwrap();
    let plans = plan(&cuts, p, &|| false).unwrap();
    let steps = order(&plans, p, &|| false).unwrap();
    (plans, steps)
}

fn everything() -> Params {
    Params {
        support: Some(Support::default()),
        adhesion: Adhesion {
            brim_width: 3.0,
            skirt_loops: 1,
            ..Adhesion::default()
        },
        inner_bridge: 0.45,
        narrow: 3.0,
        ..Params::default()
    }
}

fn length(p: &Path) -> f64 {
    p.beads.windows(2).map(|w| far(w[0].at, w[1].at)).sum()
}

#[test]
fn nothing_is_lost_and_everything_connects() {
    for walls in [true, false] {
        let p = Params {
            adaptive_walls: walls,
            ..everything()
        };
        let (plans, steps) = run(&p);
        let mut at = [0.0; 2];
        for (l, steps) in plans.iter().zip(&steps) {
            let line = |l: &Line| l.windows(2).map(|w| far(w[0], w[1])).sum::<f64>();
            let s = &l.support;
            let lines = [
                &l.gaps,
                &l.sparse,
                &l.bridge,
                &l.inner,
                &s.lines,
                &s.dense_lines,
            ];
            let lines = lines.into_iter().chain(l.solid.iter().chain(&l.top));
            let rings = [
                &l.walls,
                &l.strips,
                &l.top_strips,
                &l.skirt,
                &l.brim,
                &s.walls,
                &s.dense_walls,
            ];
            let rings: Vec<&Wall> = rings.into_iter().flatten().collect();
            let want = lines.flatten().map(line).sum::<f64>()
                + rings.iter().map(|w| w.length()).sum::<f64>();
            let have: f64 = steps.iter().map(|s| length(&s.path)).sum();
            // Jede geschlossene Wand endet ein Stück vor der Naht
            let gaps = rings.len() as f64 * SEAM_GAP * 0.8;
            assert!(have <= want + 1e-6 && have >= want - gaps, "{have} {want}");
            for s in steps {
                assert_eq!(*s.way.last().unwrap(), s.path.beads[0].at);
                assert!(s.open || s.way.len() > 1 || far(at, s.way[0]) < 60.0);
                at = s.path.beads.last().unwrap().at;
            }
        }
    }
}

#[test]
fn the_order_within_a_layer_holds() {
    let mut p = everything();
    let rank = |k: Kind| match k {
        Kind::Skirt => 0,
        Kind::Brim => 1,
        Kind::Support | Kind::Interface => 2,
        _ => 3,
    };
    let (_, steps) = run(&p);
    let kinds = |s: &[Step]| s.iter().map(|s| s.path.kind).collect::<Vec<_>>();
    for l in &steps {
        assert!(kinds(l).is_sorted_by_key(|k| rank(*k)), "{:?}", kinds(l));
    }
    let place = |s: &[Step], k: Kind| kinds(s).iter().position(|x| *x == k).unwrap();
    // In der Platte: innen, außen, Füllung, und die Füllung zuerst, wenn verlangt
    let l = &steps[32];
    assert!(place(l, Kind::InnerWall) < place(l, Kind::OuterWall));
    assert!(place(l, Kind::OuterWall) < place(l, Kind::Sparse));
    p.infill_first = true;
    let l = &run(&p).1[32];
    assert!(place(l, Kind::Sparse) < place(l, Kind::InnerWall));
}

#[test]
fn one_block_is_finished_before_the_next() {
    let (_, steps) = run(&Params::default());
    let left = |s: &Step| s.path.beads[0].at[0] < 20.0;
    for l in &steps[..25] {
        let changes = l.windows(2).filter(|w| left(&w[0]) != left(&w[1])).count();
        assert_eq!(changes, 1);
        // Quer durch die Luft geht es nur zwischen den Klötzen und zum ersten hin
        assert!(l.iter().filter(|s| s.open).count() <= 2);
    }
}

#[test]
fn a_sloped_seam_adds_up_to_one_full_wall() {
    let seam = Seam {
        at: SeamAt::Nearest,
        off_overhangs: false,
        scarf: Some(Scarf {
            outer_only: true,
            from: 0.1,
            length: 10.0,
            angle: 80.0,
        }),
    };
    let p = Params {
        seam,
        ..Params::default()
    };
    let (plans, steps) = run(&p);
    let mut sloped = 0;
    for (i, l) in steps.iter().enumerate() {
        let made = |kind: Kind| -> f64 {
            let paths = l.iter().map(|s| &s.path).filter(|p| p.kind == kind);
            paths
                .flat_map(|p| p.beads.windows(2))
                .map(|w| far(w[0].at, w[1].at) * (w[0].flow + w[1].flow) / 2.0)
                .sum()
        };
        let outer = plans[i].walls.iter().filter(|w| w.index == 0);
        let want: f64 = outer.map(|w| w.length()).sum();
        assert!((made(Kind::OuterWall) - want).abs() < 0.15, "layer {i}");
        for s in l {
            let slopes = s.path.beads.iter().any(|b| b.rise < 1.0);
            assert!(!slopes || (i > 0 && s.path.kind == Kind::OuterWall));
            sloped += usize::from(slopes);
        }
    }
    assert!(sloped >= 50, "{sloped}");
}
