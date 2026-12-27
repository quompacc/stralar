use super::*;
use crate::cut::tests::cuboid;
use crate::seam::{Seam, SeamAt};
use crate::{Adhesion, Support, Tools, Tower, plan};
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

/// Wie [`everything`], mit Trennschicht aus Material 1 und Turm.
fn two_materials() -> Params {
    Params {
        tools: Tools {
            interface: 1,
            ..Tools::default()
        },
        tower: Some(Tower {
            width: 35.0,
            brim: 3.0,
            line: 0.5,
            prime: vec![30.0, 45.0],
            ribs: false,
            iron: false,
            bed: [200.0, 200.0],
            excluded: vec![[0.0, 0.0], [18.0, 0.0], [18.0, 28.0], [0.0, 28.0]],
        }),
        ..everything()
    }
}

/// Klötze wie in [`run`], aber mitten auf dem Bett.
fn on_bed(p: &Params) -> Result<Vec<Vec<Step>>, Halt> {
    let mut t = cuboid([80.0, 80.0, 0.0], [88.0, 100.0, 5.0]);
    t.extend(cuboid([112.0, 80.0, 0.0], [120.0, 100.0, 5.0]));
    t.extend(cuboid([74.0, 80.0, 5.0], [120.0, 100.0, 8.0]));
    let cuts = cut(&t, &heights(8.0, 0.2, 0.2), Sample::Middle, &|| false).unwrap();
    order(&plan(&cuts, p, &|| false).unwrap(), p, &|| false)
}

#[test]
fn only_the_interface_uses_the_other_material_and_primes_first() {
    let steps = on_bed(&two_materials()).unwrap();
    let mut now = 0;
    let mut changes = 0;
    for s in steps.iter().flatten() {
        match s.path.kind {
            Kind::Interface | Kind::Tower => {}
            _ => assert_eq!(s.tool, 0),
        }
        if s.tool != now {
            changes += 1;
            now = s.tool;
            assert_eq!(s.path.kind, Kind::Tower);
            let volume = length(&s.path) * 0.5 * 0.2;
            assert!(volume >= if now == 1 { 45.0 } else { 30.0 }, "{volume}");
        }
    }
    // Die zwei Schichten direkt unter der Platte: hin und zurück
    assert_eq!(changes, 2);
    let other = |l: &Vec<Step>| {
        l.iter()
            .any(|s| s.tool == 1 && s.path.kind == Kind::Interface)
    };
    assert_eq!(steps.iter().filter(|l| other(l)).count(), 2);
}

#[test]
fn the_tower_stands_free_and_grows_without_gaps() {
    let steps = on_bed(&two_materials()).unwrap();
    let last = steps
        .iter()
        .rposition(|l| l.iter().any(|s| s.path.kind == Kind::Tower))
        .unwrap();
    let mut spots = Vec::new();
    for (i, l) in steps.iter().enumerate() {
        let tower: Vec<_> = l.iter().filter(|s| s.path.kind == Kind::Tower).collect();
        assert_eq!(!tower.is_empty(), i <= last, "{i}");
        // Die Wand kommt immer vom Material des Teils
        assert!(i > last || tower.iter().any(|s| s.tool == 0), "{i}");
        spots.extend(tower.iter().flat_map(|s| s.path.beads.iter().map(|b| b.at)));
    }
    assert!(last > 20 && last < 26, "{last}");
    for [x, y] in spots {
        assert!((0.0..=200.0).contains(&x) && (0.0..=200.0).contains(&y));
        let part = (66.0..=128.0).contains(&x) && (72.0..=108.0).contains(&y);
        assert!(!part && !(x < 18.0 && y < 28.0), "{x} {y}");
    }
}

#[test]
fn a_full_bed_has_no_room_for_a_tower() {
    let mut p = two_materials();
    if let Some(t) = &mut p.tower {
        t.bed = [44.0, 200.0];
        t.width = 195.0;
    }
    assert!(matches!(on_bed(&p), Err(Halt::NoRoom)));
    // Ohne Wechsel braucht es keinen
    p.tools.interface = 0;
    assert!(on_bed(&p).is_ok());
}

#[test]
fn a_tight_interface_carries_like_a_bed() {
    // Die Platte beginnt in Schicht 25
    let run_with = |gap: f64| {
        run(&Params {
            support: Some(Support {
                gap,
                ..Support::default()
            }),
            ..everything()
        })
    };
    let line = |l: &[Line]| -> f64 {
        l.iter()
            .flat_map(|l| l.windows(2))
            .map(|w| far(w[0], w[1]))
            .sum()
    };
    let (loose, _) = run_with(0.2);
    assert!(loose[24].support.dense.is_empty() && line(&loose[25].bridge) > 100.0);
    let (tight, steps) = run_with(0.0);
    assert!(tight[24].support.dense.area() > 100.0);
    assert!(line(&tight[25].bridge) < 0.2 * line(&loose[25].bridge));
    let air = |s: &Step| s.path.beads.iter().filter(|b| b.over == 5).count();
    assert!(steps[25].iter().map(air).sum::<usize>() < 4);
}
