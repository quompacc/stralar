use clipper2_rust::{
    ClipType, ClipperD, EndType, FillRule, JoinType, PathsD, PointD, area, area_paths,
    difference_d, inflate_paths_d, intersect_d, simplify_paths, union_subjects_d,
};

pub type Spot = [f64; 2];

/// Nachkommastellen beim Rechnen mit Flächen: ein Zehntausendstel Millimeter.
const DIGITS: i32 = 4;
/// So weit darf eine Ecke beim Vereinfachen wandern.
const DETAIL: f64 = 0.005;

/// Eine Fläche, auch mit Löchern und aus mehreren Stücken. Außenränder laufen
/// gegen den Uhrzeigersinn, Löcher mit ihm.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Region(PathsD);

impl Region {
    /// Aus Rändern, deren Richtung stimmt. Überlappende Körper verschmelzen.
    pub fn new(loops: impl IntoIterator<Item = Vec<Spot>>) -> Self {
        let loops: PathsD = loops
            .into_iter()
            .filter(|l| l.len() >= 3)
            .map(|l| l.into_iter().map(|[x, y]| PointD { x, y }).collect())
            .collect();
        Self(loops).merged()
    }

    fn merged(self) -> Self {
        if self.0.is_empty() {
            return self;
        }
        Self(union_subjects_d(&self.0, FillRule::NonZero, DIGITS))
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    pub fn area(&self) -> f64 {
        area_paths(&self.0)
    }

    pub fn loops(&self) -> impl Iterator<Item = Vec<Spot>> + '_ {
        self.0
            .iter()
            .map(|p| p.iter().map(|p| [p.x, p.y]).collect())
    }

    pub fn bounds(&self) -> Option<(Spot, Spot)> {
        bounds(self.0.iter().flatten())
    }

    pub fn plus(&self, other: &Region) -> Region {
        if self.is_empty() {
            return other.clone();
        }
        if other.is_empty() {
            return self.clone();
        }
        Self(self.0.iter().chain(&other.0).cloned().collect()).merged()
    }

    /// Mehrere Flächen auf einmal vereinen, schneller als nacheinander.
    pub fn all<'a>(many: impl IntoIterator<Item = &'a Region>) -> Region {
        Self(many.into_iter().flat_map(|r| &r.0).cloned().collect()).merged()
    }

    pub fn minus(&self, other: &Region) -> Region {
        if self.is_empty() || other.is_empty() {
            return self.clone();
        }
        Self(difference_d(&self.0, &other.0, FillRule::NonZero, DIGITS))
    }

    pub fn within(&self, other: &Region) -> Region {
        if self.is_empty() || other.is_empty() {
            return Region::default();
        }
        Self(intersect_d(&self.0, &other.0, FillRule::NonZero, DIGITS))
    }

    /// Rückt den Rand nach außen, bei negativem Wert nach innen.
    pub fn grown(&self, by: f64) -> Region {
        if self.is_empty() || by == 0.0 {
            return self.clone();
        }
        let grown = inflate_paths_d(
            &self.0,
            by,
            JoinType::Miter,
            EndType::Polygon,
            2.0,
            DIGITS,
            0.0,
        );
        Self(grown).simple(DETAIL)
    }

    /// Wie [`Self::grown`], aber mit runden Ecken. Für Bereiche, die Schicht für Schicht
    /// weiterwachsen.
    pub fn rounded(&self, by: f64, detail: f64) -> Region {
        if self.is_empty() || by == 0.0 {
            return self.clone();
        }
        let (join, end) = (JoinType::Round, EndType::Polygon);
        Self(inflate_paths_d(&self.0, by, join, end, 2.0, DIGITS, detail)).simple(detail)
    }

    /// Entfernt alles, was schmaler ist als `width`.
    pub fn without_narrow(&self, width: f64) -> Region {
        self.grown(-width / 2.0).grown(width / 2.0)
    }

    /// Schließt Ritzen, die schmaler sind als `width`.
    pub fn without_slits(&self, width: f64) -> Region {
        self.grown(width / 2.0).grown(-width / 2.0)
    }

    pub fn without_holes(&self) -> Region {
        Self(self.0.iter().filter(|p| area(p) > 0.0).cloned().collect()).merged()
    }

    /// Lässt Ecken weg, die weniger als `detail` ausmachen.
    pub fn simple(&self, detail: f64) -> Region {
        Self(simplify_paths(&self.0, detail, true))
    }

    pub fn contains(&self, [x, y]: Spot) -> bool {
        let p = PointD { x, y };
        self.0.iter().map(|l| winds(l, &p)).sum::<i32>() != 0
    }

    /// Der Punkt der Fläche, der `p` am nächsten liegt.
    pub fn nearest(&self, p: Spot) -> Option<Spot> {
        if self.contains(p) {
            return Some(p);
        }
        let mut best: Option<(f64, Spot)> = None;
        for l in &self.0 {
            for (i, a) in l.iter().enumerate() {
                let b = &l[(i + 1) % l.len()];
                let (dx, dy) = (b.x - a.x, b.y - a.y);
                let along = (p[0] - a.x) * dx + (p[1] - a.y) * dy;
                let share = (along / (dx * dx + dy * dy).max(1e-12)).clamp(0.0, 1.0);
                let q = [a.x + dx * share, a.y + dy * share];
                let far = (p[0] - q[0]).hypot(p[1] - q[1]);
                if best.is_none_or(|(d, _)| far < d) {
                    best = Some((far, q));
                }
            }
        }
        best.map(|(_, q)| q)
    }

    /// Die einzelnen Stücke, jedes mit seinen Löchern.
    pub fn islands(&self) -> Vec<Region> {
        let (outer, holes): (Vec<_>, Vec<_>) = self.0.iter().partition(|p| area(p) > 0.0);
        let boxes: Vec<_> = outer.iter().map(|p| bounds(*p)).collect();
        let mut out: Vec<(f64, Region)> = outer
            .into_iter()
            .map(|p| (area(p), Region(vec![p.clone()])))
            .collect();
        for h in holes {
            // Bei Inseln in Löchern gehört das Loch zum kleinsten Rand, der es umschließt
            let (size, own) = (-area(h), bounds(h));
            let near = |b: &Option<(Spot, Spot)>| {
                b.zip(own)
                    .is_some_and(|(b, h)| (0..2).all(|k| b.0[k] <= h.1[k] && h.0[k] <= b.1[k]))
            };
            let home = out
                .iter_mut()
                .zip(&boxes)
                .filter(|((a, _), b)| *a > size && near(b))
                .map(|(o, _)| o)
                .filter(|(_, r)| h.iter().any(|p| winds(&r.0[0], p) != 0))
                .min_by(|a, b| a.0.total_cmp(&b.0));
            if let Some((_, r)) = home {
                r.0.push(h.clone());
            }
        }
        out.into_iter().map(|(_, r)| r).collect()
    }

    /// Nur die Stücke, die eine der Flächen um mehr als `least` mm² überlappen. Was am
    /// ehesten trifft, gehört nach vorn, das spart Zeit.
    pub fn touching(&self, others: &[&Region], least: f64) -> Region {
        let boxes: Vec<Vec<_>> = others
            .iter()
            .map(|r| r.0.iter().filter_map(|l| Some((bounds(l)?, l))).collect())
            .collect();
        let held = self.islands().into_iter().filter(|r| {
            let Some((min, max)) = r.bounds() else {
                return false;
            };
            boxes.iter().any(|boxes| {
                // Ränder, die ganz woanders liegen, ändern hier nichts
                let near = boxes
                    .iter()
                    .filter(|((a, b), _)| (0..2).all(|k| a[k] <= max[k] && b[k] >= min[k]))
                    .map(|(_, l)| (*l).clone())
                    .collect();
                r.within(&Region(near)).area() > least
            })
        });
        Region(held.flat_map(|r| r.0).collect())
    }

    /// Schneidet offene Linienzüge auf die Fläche zu.
    pub fn clip_lines(&self, lines: &[Vec<Spot>]) -> Vec<Vec<Spot>> {
        if self.is_empty() || lines.is_empty() {
            return Vec::new();
        }
        let open: PathsD = lines
            .iter()
            .map(|l| l.iter().map(|[x, y]| PointD { x: *x, y: *y }).collect())
            .collect();
        let mut c = ClipperD::new(DIGITS);
        c.add_clip(&self.0);
        c.add_open_subject(&open);
        let (mut closed, mut out) = (PathsD::new(), PathsD::new());
        c.execute(
            ClipType::Intersection,
            FillRule::NonZero,
            &mut closed,
            Some(&mut out),
        );
        out.iter()
            .map(|p| p.iter().map(|p| [p.x, p.y]).collect())
            .collect()
    }

    /// Ändert Außenränder und Löcher getrennt, positiv heißt größer.
    pub fn sized(&self, outer: f64, holes: f64) -> Region {
        if outer == 0.0 && holes == 0.0 {
            return self.clone();
        }
        let (o, h): (PathsD, PathsD) = self.0.iter().cloned().partition(|p| area(p) > 0.0);
        let h = h
            .into_iter()
            .map(|p| p.into_iter().rev().collect())
            .collect();
        Region(o).grown(outer).minus(&Region(h).grown(holes))
    }
}

/// Ein Kreis als Vieleck. Immer mit denselben Ecken, damit gestapelte Kreise glatt werden.
pub(crate) fn disk(at: Spot, radius: f64) -> Region {
    const CORNERS: u32 = 32;
    Region(vec![
        (0..CORNERS)
            .map(|i| f64::from(i) / f64::from(CORNERS) * std::f64::consts::TAU)
            .map(|a| PointD {
                x: at[0] + radius * a.cos(),
                y: at[1] + radius * a.sin(),
            })
            .collect(),
    ])
}

fn bounds<'a>(points: impl IntoIterator<Item = &'a PointD>) -> Option<(Spot, Spot)> {
    let mut points = points.into_iter();
    let first = points.next()?;
    let (mut min, mut max) = ([first.x, first.y], [first.x, first.y]);
    for p in points {
        min = [min[0].min(p.x), min[1].min(p.y)];
        max = [max[0].max(p.x), max[1].max(p.y)];
    }
    Some((min, max))
}

fn winds(path: &[PointD], p: &PointD) -> i32 {
    let mut n = 0;
    for (i, a) in path.iter().enumerate() {
        let b = &path[(i + 1) % path.len()];
        let side = (b.x - a.x) * (p.y - a.y) - (p.x - a.x) * (b.y - a.y);
        if a.y <= p.y && b.y > p.y && side > 0.0 {
            n += 1;
        } else if a.y > p.y && b.y <= p.y && side < 0.0 {
            n -= 1;
        }
    }
    n
}

#[cfg(test)]
pub(crate) fn square(x: f64, y: f64, size: f64) -> Region {
    Region::new([vec![
        [x, y],
        [x + size, y],
        [x + size, y + size],
        [x, y + size],
    ]])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn areas_add_up() {
        let ring = square(0.0, 0.0, 20.0).minus(&square(5.0, 5.0, 10.0));
        assert!((ring.area() - 300.0).abs() < 1e-6);
        assert!((ring.grown(1.0).area() - (22.0 * 22.0 - 8.0 * 8.0)).abs() < 1e-3);
        assert!((ring.sized(0.0, 1.0).area() - (400.0 - 144.0)).abs() < 1e-3);
        assert!((ring.sized(-0.5, 0.0).area() - (361.0 - 100.0)).abs() < 1e-3);
        assert!(ring.without_narrow(5.1).is_empty());
        assert!(!ring.without_narrow(4.9).is_empty());
    }

    #[test]
    fn islands_keep_their_holes() {
        let r = square(0.0, 0.0, 20.0)
            .minus(&square(4.0, 4.0, 12.0))
            .plus(&square(7.0, 7.0, 6.0).minus(&square(9.0, 9.0, 2.0)));
        let mut areas: Vec<f64> = r.islands().iter().map(|r| r.area().round()).collect();
        areas.sort_by(f64::total_cmp);
        assert_eq!(areas, [32.0, 256.0]);
    }

    #[test]
    fn lines_end_at_the_edge() {
        let r = square(0.0, 0.0, 10.0);
        let l = r.clip_lines(&[vec![[-5.0, 5.0], [15.0, 5.0]]]);
        assert_eq!(l.len(), 1);
        assert!((l[0][0][0] - l[0][1][0]).abs() - 10.0 < 1e-6);
    }
}
