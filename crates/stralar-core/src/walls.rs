use crate::region::{Region, Spot};

/// Eine geschlossene Wandbahn, Mitte der Raupe.
#[derive(Debug, Clone, PartialEq)]
pub struct Wall {
    pub points: Vec<Spot>,
    /// 0 ist die Außenwand.
    pub index: usize,
    pub width: f64,
}

impl Wall {
    pub fn length(&self) -> f64 {
        around(&self.points).map(|(a, b)| far(a, b)).sum()
    }
}

fn far(a: Spot, b: Spot) -> f64 {
    (a[0] - b[0]).hypot(a[1] - b[1])
}

fn around(p: &[Spot]) -> impl Iterator<Item = (Spot, Spot)> + '_ {
    p.iter()
        .zip(p.iter().cycle().skip(1))
        .map(|(a, b)| (*a, *b))
}

/// Mittlere Breite der Fläche in einem Ring. Ist sie schmaler als die Bahn,
/// lägen Hin- und Rückweg übereinander.
fn width_inside(p: &[Spot]) -> f64 {
    let (mut cross, mut length) = (0.0, 0.0);
    for (a, b) in around(p) {
        cross += a[0] * b[1] - b[0] * a[1];
        length += far(a, b);
    }
    if length > 0.0 {
        cross.abs() / length
    } else {
        0.0
    }
}

/// Wände von außen nach innen.
pub fn walls(region: &Region, count: usize, outer: f64, inner: f64) -> Vec<Wall> {
    let mut out = Vec::new();
    for index in 0..count {
        let (width, inset) = if index == 0 {
            (outer, outer / 2.0)
        } else {
            (inner, outer + inner * (index as f64 - 0.5))
        };
        let line = region.grown(-inset);
        if line.is_empty() {
            break;
        }
        out.extend(
            line.loops()
                .filter(|l| l.len() >= 3 && width_inside(l) >= width)
                .map(|points| Wall {
                    points,
                    index,
                    width,
                }),
        );
    }
    out
}

/// Stellen im Wandband, die keine Wand erreicht.
pub fn thin_gaps(region: &Region, count: usize, width: f64, keep_all: bool) -> Region {
    if region.is_empty() || count == 0 {
        return Region::default();
    }
    let band = region.minus(&region.grown(-(count as f64) * width));
    let strips: Vec<Region> = (0..count)
        .map(|i| {
            let line = region
                .grown(-(i as f64 + 0.5) * width)
                .without_narrow(width);
            line.grown(width / 2.0).minus(&line.grown(-width / 2.0))
        })
        .collect();
    let gaps = band.minus(&Region::all(&strips));
    if keep_all {
        gaps
    } else {
        // Splitter an spitzen Ecken sind keine echten Lücken
        gaps.without_narrow(0.2 * width)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::region::square;

    #[test]
    fn walls_step_inwards() {
        let w = walls(&square(0.0, 0.0, 10.0), 3, 0.4, 0.5);
        assert_eq!(w.iter().map(|w| w.index).collect::<Vec<_>>(), [0, 1, 2]);
        for (w, side) in w.iter().zip([9.6, 8.7, 7.7]) {
            assert!((w.length() - 4.0 * side).abs() < 1e-3, "{}", w.length());
        }
    }

    #[test]
    fn a_narrow_rib_becomes_a_gap_instead_of_a_double_wall() {
        let rib = Region::new([vec![[0.0, 0.0], [20.0, 0.0], [20.0, 0.6], [0.0, 0.6]]]);
        assert!(walls(&rib, 2, 0.4, 0.4).is_empty());
        assert!(thin_gaps(&rib, 2, 0.4, false).area() > 11.0);
        assert!(thin_gaps(&square(0.0, 0.0, 10.0), 2, 0.4, false).is_empty());
    }
}
