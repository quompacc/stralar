use super::*;
use crate::cut::tests::cuboid;
use crate::seam::{Scarf, Seam, SeamAt};
use crate::{Adhesion, Iron, IronAt, Pattern, Support, Tools, Tower, Zone, Zones, plan};
use crate::{cut, heights};

fn run(p: &Params) -> (Vec<LayerPlan>, Vec<Vec<Step>>) {
    // Zwei Klötze, darüber eine Platte mit Überstand
    let mut t = cuboid([0.0, 0.0, 0.0], [8.0, 20.0, 5.0]);
    t.extend(cuboid([32.0, 0.0, 0.0], [40.0, 20.0, 5.0]));
    t.extend(cuboid([-6.0, 0.0, 5.0], [40.0, 20.0, 8.0]));
    let cuts = cut(&t, &heights(8.0, 0.2, 0.2), Watch::idle()).unwrap();
    let plans = plan(&cuts, p, Watch::idle()).unwrap();
    let steps = order(&plans, p, Watch::idle()).unwrap();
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
            let (s, o) = (&l.support, &l.shares[0]);
            let lines = [&o.gaps, &o.bridge, &o.inner, &s.lines, &s.dense_lines];
            let lines = lines.into_iter().chain(
                o.sparse
                    .iter()
                    .map(|f| &f.lines)
                    .chain(o.solid.iter().chain(&o.top)),
            );
            let rings = [
                &o.walls,
                &o.strips,
                &o.top_strips,
                &l.skirt,
                &l.brim,
                &s.walls,
                &s.dense_walls,
            ];
            let rings: Vec<&Wall> = rings.into_iter().flatten().collect();
            let want = lines.flatten().map(line).sum::<f64>()
                + rings.iter().map(|w| w.length()).sum::<f64>();
            // Ohne das Stück, das Ringe von Stützen über ihren Anfang fahren
            let once = |p: &Path| {
                let ways = p.beads.windows(2).filter(|w| w[1].flow != LAP_FLOW);
                ways.map(|w| far(w[0].at, w[1].at)).sum::<f64>()
            };
            let have: f64 = steps.iter().map(|s| once(&s.path)).sum();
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
        let outer = plans[i].walls().filter(|w| w.index == 0);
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
            interface: Some(1),
            ..Tools::default()
        },
        tower: Some(Tower {
            width: 35.0,
            brim: 3.0,
            line: 0.5,
            prime: vec![30.0, 45.0],
            ribs: false,
            iron: false,
            family: vec![0, 1],
            bed: [200.0, 200.0],
            excluded: vec![[0.0, 0.0], [18.0, 0.0], [18.0, 28.0], [0.0, 28.0]],
            at: None,
        }),
        ..everything()
    }
}

/// Klötze wie in [`run`], aber mitten auf dem Bett.
fn on_bed(p: &Params) -> Result<Vec<Vec<Step>>, Halt> {
    let mut t = cuboid([80.0, 80.0, 0.0], [88.0, 100.0, 5.0]);
    t.extend(cuboid([112.0, 80.0, 0.0], [120.0, 100.0, 5.0]));
    t.extend(cuboid([74.0, 80.0, 5.0], [120.0, 100.0, 8.0]));
    let cuts = cut(&t, &heights(8.0, 0.2, 0.2), Watch::idle()).unwrap();
    order(&plan(&cuts, p, Watch::idle()).unwrap(), p, Watch::idle())
}

#[test]
fn only_the_interface_uses_the_other_material_and_primes_first() {
    let steps = on_bed(&two_materials()).unwrap();
    let mut now = 0;
    let mut changes = 0;
    for s in steps.iter().flatten() {
        match s.path.kind {
            Kind::Interface | Kind::Tower | Kind::LooseTower => {}
            _ => assert_eq!(s.tool, 0),
        }
        if s.tool != now {
            changes += 1;
            now = s.tool;
            assert!(s.path.kind.is_tower());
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
        .rposition(|l| l.iter().any(|s| s.path.kind.is_tower()))
        .unwrap();
    let mut spots = Vec::new();
    for (i, l) in steps.iter().enumerate() {
        let tower: Vec<_> = l.iter().filter(|s| s.path.kind.is_tower()).collect();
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

/// Was eine Schicht des Turms auf ein Raster von 0,25 mm legt: je Punkt das Material.
fn laid(steps: &[Step]) -> std::collections::HashMap<[i32; 2], usize> {
    let mut out = std::collections::HashMap::new();
    for s in steps.iter().filter(|s| s.path.kind.is_tower()) {
        for c in on_the_way(&s.path) {
            for (dx, dy) in [(0, 0), (1, 0), (0, 1), (-1, 0), (0, -1)] {
                out.insert([c[0] + dx, c[1] + dy], s.tool);
            }
        }
    }
    out
}

/// Rasterpunkte unter allen Bahnen mit vollem Fluss.
fn on_the_way(p: &Path) -> Vec<[i32; 2]> {
    let full = p
        .beads
        .windows(2)
        .filter(|w| w[0].flow.min(w[1].flow) > 0.5);
    let points = |w: &[Bead]| {
        let (a, b) = (w[0].at, w[1].at);
        let count = (far(a, b) / 0.25).ceil() as usize;
        let at = move |n: usize| {
            let share = n as f64 / count.max(1) as f64;
            [0, 1].map(|k| ((a[k] + (b[k] - a[k]) * share) * 4.0).round() as i32)
        };
        (0..=count).map(at).collect::<Vec<_>>()
    };
    full.flat_map(points).collect()
}

#[test]
fn what_does_not_stick_rests_slowly_on_a_full_floor() {
    let steps = on_bed(&two_materials()).unwrap();
    let mut loose = [0; 2];
    for i in 1..steps.len() {
        let below = laid(&steps[i - 1]);
        for s in steps[i].iter().filter(|s| s.path.kind.is_tower()) {
            let way = on_the_way(&s.path);
            let on = |tool: usize| way.iter().filter(|c| below.get(*c) == Some(&tool)).count();
            let (own, other) = (on(s.tool), on(1 - s.tool));
            if s.path.kind == Kind::LooseTower {
                loose[s.tool] += 1;
                assert!(own + other > way.len() * 95 / 100, "layer {i} over a gap");
            } else {
                assert!(
                    other < way.len() / 20,
                    "layer {i}: {other} of {}",
                    way.len()
                );
            }
        }
    }
    assert!(loose[0] > 0 && loose[1] > 0, "{loose:?}");
    // Ein Material, das haftet, braucht keinen eigenen Streifen
    let mut p = two_materials();
    p.tower.as_mut().unwrap().family = vec![0, 0];
    let all = on_bed(&p).unwrap();
    let is_loose = |s: &Step| s.path.kind == Kind::LooseTower;
    assert!(!all.iter().flatten().any(is_loose));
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
    p.tools.interface = None;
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
    assert!(loose[24].support.dense.is_empty() && line(&loose[25].shares[0].bridge) > 100.0);
    let (tight, steps) = run_with(0.0);
    assert!(tight[24].support.dense.area() > 100.0);
    assert!(line(&tight[25].shares[0].bridge) < 0.2 * line(&loose[25].shares[0].bridge));
    let air = |s: &Step| s.path.beads.iter().filter(|b| b.over == 5).count();
    assert!(steps[25].iter().map(air).sum::<usize>() < 4);
}

/// Bedeckte Fläche mal Fluss, je Art.
fn made(steps: &[Step], kind: Kind) -> f64 {
    let paths = steps.iter().map(|s| &s.path).filter(|p| p.kind == kind);
    paths
        .flat_map(|p| p.beads.windows(2))
        .map(|w| far(w[0].at, w[1].at) * w[0].width * w[0].flow)
        .sum()
}

#[test]
fn a_free_top_gets_one_wall_and_stays_full() {
    // Oben auf der großen Platte ein kleiner Klotz
    let mut t = cuboid([0.0, 0.0, 0.0], [40.0, 20.0, 2.0]);
    t.extend(cuboid([10.0, 5.0, 2.0], [20.0, 15.0, 4.0]));
    let cuts = cut(&t, &heights(4.0, 0.2, 0.2), Watch::idle()).unwrap();
    let count = |one: bool| {
        let p = Params {
            walls: 3,
            one_wall_on_top: one,
            overlap: 0.0,
            ..Params::default()
        };
        let plans = plan(&cuts, &p, Watch::idle()).unwrap();
        let steps = order(&plans, &p, Watch::idle()).unwrap();
        // In der obersten Schicht der Platte und eine darunter
        [9, 8].map(|i| {
            let s = &steps[i];
            let full: f64 = [
                Kind::OuterWall,
                Kind::InnerWall,
                Kind::Solid,
                Kind::Top,
                Kind::InnerBridge,
            ]
            .iter()
            .map(|k| made(s, *k))
            .sum();
            (made(s, Kind::InnerWall), full)
        })
    };
    let (many, one) = (count(false), count(true));
    // Unter dem Klotz stehen die Wände weiter, am Rand der Platte nicht
    assert!(
        one[0].0 > 10.0 && one[0].0 < 0.45 * many[0].0,
        "{one:?} {many:?}"
    );
    assert_eq!(one[1].0, many[1].0);
    assert!(
        (one[0].1 / many[0].1 - 1.0).abs() < 0.02,
        "{one:?} {many:?}"
    );
}

#[test]
fn ironing_comes_last_and_only_where_asked() {
    let p = |at| Params {
        iron: Some(Iron {
            at,
            flow: 0.1,
            inset: 0.2,
            spacing: 0.15,
        }),
        ..Params::default()
    };
    let layers = |at| -> Vec<usize> {
        let (_, steps) = run(&p(at));
        let has = |l: &Vec<Step>| l.iter().any(|s| s.path.kind == Kind::Ironing);
        let last = steps[39].last().unwrap();
        assert_eq!(last.path.kind, Kind::Ironing);
        assert!((made(&steps[39], Kind::Ironing) / made(&steps[39], Kind::Top) - 0.1).abs() < 0.02);
        (0..steps.len()).filter(|i| has(&steps[*i])).collect()
    };
    assert_eq!(layers(IronAt::Top), [39]);
    assert_eq!(layers(IronAt::Highest), [39]);
    let solid = layers(IronAt::Solid);
    assert!(solid.contains(&0) && !solid.contains(&10) && solid.contains(&36));
}

#[test]
fn combined_infill_uses_the_same_material_in_half_the_passes() {
    let sum = |combine: f64| {
        let (_, steps) = run(&Params {
            combine,
            ..Params::default()
        });
        let part = |i: &usize| made(&steps[*i], Kind::Sparse);
        let all: f64 = (5..23).map(|i| part(&i)).sum();
        (all, (5..23).filter(|i| part(i) > 1.0).count())
    };
    let (each, both) = (sum(0.0), sum(0.4));
    assert!((both.0 / each.0 - 1.0).abs() < 0.03, "{each:?} {both:?}");
    assert_eq!((each.1, both.1), (18, 9));
}

#[test]
fn zones_put_the_dense_pattern_outside() {
    let zone = |density| Zone {
        pattern: Pattern::Lines,
        density,
        width: 0.4,
    };
    let (_, steps) = run(&Params {
        zones: Some(Zones {
            depth: 1.5,
            lock: 0.5,
            skin: zone(0.5),
            core: zone(0.1),
        }),
        link: 0.0,
        ..Params::default()
    });
    // Mitten in einem Klotz: 6,7 × 18,7 mm Füllung, davon innen 3,7 × 15,7
    let (all, core) = (6.7 * 18.7, 3.7 * 15.7);
    let want = 2.0 * (0.5 * (all - core) + 0.1 * 4.7 * 16.7);
    let have = made(&steps[12], Kind::Sparse);
    assert!((have / want - 1.0).abs() < 0.12, "{have} {want}");
}

#[test]
fn thin_layers_keep_supports_apart_and_covers_thick() {
    let mut t = cuboid([0.0, 0.0, 0.0], [8.0, 20.0, 5.0]);
    t.extend(cuboid([0.0, 0.0, 5.0], [30.0, 20.0, 8.0]));
    let mut layers = vec![(0.2, 0.2)];
    while layers.last().unwrap().0 < 7.99 {
        let z: f64 = layers.last().unwrap().0;
        let h = if (3.0..7.9).contains(&z) { 0.1 } else { 0.2 };
        layers.push((((z + h) * 1000.0).round() / 1000.0, h));
    }
    let cuts = cut(&t, &layers, Watch::idle()).unwrap();
    let plans = plan(&cuts, &everything(), Watch::idle()).unwrap();
    let top = plans.iter().rev().find(|l| !l.support.dense.is_empty());
    assert!((top.unwrap().z - 4.8).abs() < 1e-6, "{}", top.unwrap().z);
    // Vier Schichten zu 0,2 mm sind verlangt, also acht dünne
    let full = plans
        .iter()
        .rev()
        .take_while(|l| l.shares[0].sparse.is_empty())
        .count();
    assert!((7..=9).contains(&full), "{full}");
}

/// Im Druck hatten Stämme senkrechte Schlitze, weil jeder Ring an derselben Stelle anfing.
#[test]
fn rings_of_supports_start_elsewhere_in_every_layer_and_overlap() {
    let (_, steps) = run(&everything());
    let rings = |l: usize| {
        let paths = steps[l].iter().map(|s| &s.path);
        let paths = paths.filter(|p| p.kind == Kind::Support && p.beads.last().unwrap().flow < 1.0);
        paths.collect::<Vec<_>>()
    };
    let mut same = 0;
    let mut all = 0;
    for l in 2..18 {
        for ring in rings(l) {
            let start = ring.beads[0].at;
            let lap = ring.beads.iter().filter(|b| b.flow < 1.0);
            let lap: Vec<Spot> = lap.map(|b| b.at).collect();
            assert!(far(lap[0], start) < 1e-6, "ring in layer {l} is open");
            let over: f64 = lap.windows(2).map(|w| far(w[0], w[1])).sum();
            assert!(over > 0.9 * LAP.min(length(ring) / 6.0), "{over}");
            all += 1;
            same += usize::from(rings(l - 1).iter().any(|r| far(r.beads[0].at, start) < 1.0));
        }
    }
    assert!(
        all > 30 && same * 20 < all,
        "{same} of {all} start above another"
    );
}
