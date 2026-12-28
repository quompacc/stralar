//! Verteilt Teile auf der Druckplatte.

/// Üblicher Abstand zwischen Teilen und der zum Rand der Platte, in mm.
pub const GAP: f32 = 5.0;
const RIM: f32 = 2.0;

/// Rechteck auf der Platte: links, vorne, rechts, hinten.
pub type Area = [f32; 4];

pub fn overlap(a: &Area, b: &Area, gap: f32) -> bool {
    a[0] < b[2] + gap && b[0] < a[2] + gap && a[1] < b[3] + gap && b[1] < a[3] + gap
}

/// Gibt jedem Teil einer Größe seine Mitte, im Abstand `gap`, dicht beieinander und um die Mitte der
/// Platte. `None` bekommt, was nicht mehr darauf passt.
pub fn arrange(
    sizes: &[[f32; 2]],
    bed: [f32; 2],
    blocked: &[Area],
    gap: f32,
) -> Vec<Option<[f32; 2]>> {
    let mut centred = pack(sizes, bed, &[], gap);
    let edge = |i: usize, most: bool| {
        let all = centred.iter().flatten().map(|a| a[i]);
        all.fold(
            if most { f32::MIN } else { f32::MAX },
            if most { f32::max } else { f32::min },
        )
    };
    let by = [0, 1].map(|i| (bed[i] - edge(i, false) - edge(i + 2, true)) / 2.0);
    for a in centred.iter_mut().flatten() {
        *a = [a[0] + by[0], a[1] + by[1], a[2] + by[0], a[3] + by[1]];
    }
    let meets = |a: &Area| blocked.iter().any(|b| overlap(a, b, 0.0));
    let best = if centred.iter().flatten().any(meets) {
        pack(sizes, bed, blocked, gap)
    } else {
        centred
    };
    best.into_iter()
        .map(|a| a.map(|a| [(a[0] + a[2]) / 2.0, (a[1] + a[3]) / 2.0]))
        .collect()
}

/// Legt die großen Teile zuerst, jedes dorthin, wo der belegte Platz am kleinsten bleibt.
fn pack(sizes: &[[f32; 2]], bed: [f32; 2], blocked: &[Area], gap: f32) -> Vec<Option<Area>> {
    let mut order: Vec<usize> = (0..sizes.len()).collect();
    order.sort_by(|a, b| {
        let big = |i: usize| sizes[i][0] * sizes[i][1];
        big(*b).total_cmp(&big(*a))
    });
    let mut out: Vec<Option<Area>> = vec![None; sizes.len()];
    // Neben jedem gelegten Teil und am Rand kann das nächste beginnen
    let mut starts = [0, 1].map(|i| {
        let mut s = vec![RIM];
        s.extend(blocked.iter().map(|b| b[i + 2] + RIM));
        s
    });
    let mut used = [0.0f32; 2];
    for i in order {
        let size = sizes[i];
        let mut best: Option<(Area, [f32; 2])> = None;
        for x in &starts[0] {
            for y in &starts[1] {
                let a = [*x, *y, x + size[0], y + size[1]];
                if a[2] > bed[0] - RIM || a[3] > bed[1] - RIM {
                    continue;
                }
                let (w, h) = (used[0].max(a[2]) / bed[0], used[1].max(a[3]) / bed[1]);
                let cost = [w.max(h), x + y];
                if best.is_none_or(|b| cost < b.1)
                    && !out.iter().flatten().any(|o| overlap(&a, o, gap - 0.01))
                    && !blocked.iter().any(|b| overlap(&a, b, 0.0))
                {
                    best = Some((a, cost));
                }
            }
        }
        if let Some((a, _)) = best {
            for k in 0..2 {
                used[k] = used[k].max(a[k + 2]);
                let next = a[k + 2] + gap;
                if !starts[k].contains(&next) {
                    starts[k].push(next);
                }
            }
            out[i] = Some(a);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    const BED: [f32; 2] = [256.0, 256.0];
    const CORNER: Area = [0.0, 0.0, 18.0, 28.0];

    fn areas(sizes: &[[f32; 2]], blocked: &[Area]) -> Vec<Area> {
        let at = arrange(sizes, BED, blocked, GAP);
        let list = at.iter().zip(sizes).filter_map(|(c, s)| {
            let (c, h) = ((*c)?, [s[0] / 2.0, s[1] / 2.0]);
            Some([c[0] - h[0], c[1] - h[1], c[0] + h[0], c[1] + h[1]])
        });
        let list: Vec<Area> = list.collect();
        for (i, a) in list.iter().enumerate() {
            assert!(
                a[0] > 0.0 && a[1] > 0.0 && a[2] < 256.0 && a[3] < 256.0,
                "{a:?}"
            );
            assert!(!list[..i].iter().any(|b| overlap(a, b, GAP - 0.1)));
            assert!(!blocked.iter().any(|b| overlap(a, b, 0.0)));
        }
        list
    }

    #[test]
    fn parts_use_the_plate_and_keep_apart() {
        assert_eq!(areas(&[[80.0, 80.0]; 9], &[]).len(), 9);
        assert_eq!(
            areas(&[[80.0, 80.0]; 10], &[]).len(),
            9,
            "the tenth has no room"
        );
        assert_eq!(areas(&[[120.0, 120.0]; 4], &[]).len(), 4);
        let mixed: Vec<_> = (0..30)
            .map(|i| [12.0 + i as f32, 50.0 - i as f32])
            .collect();
        assert_eq!(areas(&mixed, &[CORNER]).len(), 30);
        assert_eq!(
            areas(&[[230.0, 230.0]], &[CORNER]).len(),
            1,
            "it moves aside"
        );
    }

    #[test]
    fn a_single_part_lies_in_the_middle() {
        assert_eq!(
            arrange(&[[30.0, 50.0]], BED, &[CORNER], GAP),
            [Some([128.0; 2])]
        );
    }
}
