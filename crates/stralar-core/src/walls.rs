use crate::region::{Region, Spot};
use crate::thin::far;

/// Eine Wandbahn, Mitte der Raupe.
#[derive(Debug, Clone, PartialEq)]
pub struct Wall {
    pub points: Vec<Spot>,
    /// Breite an jedem Punkt.
    pub widths: Vec<f64>,
    /// 0 liegt außen.
    pub index: usize,
    pub closed: bool,
}

impl Wall {
    pub(crate) fn ring(points: Vec<Spot>, index: usize, width: f64) -> Self {
        Self {
            widths: vec![width; points.len()],
            points,
            index,
            closed: true,
        }
    }

    /// Die geraden Stücke, je mit Breite am Anfang und am Ende.
    pub fn pieces(&self) -> impl Iterator<Item = ([Spot; 2], [f64; 2])> + '_ {
        let n = self.points.len();
        (0..if self.closed { n } else { n.max(1) - 1 }).map(move |i| {
            let k = (i + 1) % n;
            (
                [self.points[i], self.points[k]],
                [self.widths[i], self.widths[k]],
            )
        })
    }

    pub fn length(&self) -> f64 {
        self.pieces().map(|([a, b], _)| far(a, b)).sum()
    }

    /// Bedeckte Fläche.
    pub fn area(&self) -> f64 {
        self.pieces()
            .map(|([a, b], [v, w])| far(a, b) * (v + w) / 2.0)
            .sum()
    }
}

/// Die Wände einer Schicht und was sie innen frei lassen.
#[derive(Debug, Clone, Default)]
pub struct Walls {
    pub walls: Vec<Wall>,
    /// Kurze Raupen in den Ritzen dazwischen. Siehe [`Walls::plugged`].
    pub plugs: Vec<Wall>,
    /// Bereich für die Füllung. Er reicht ein Stück in die innerste Wand.
    pub inside: Region,
}

/// Größere Ritzen werden immer gestopft, in Quadraten der Bahnbreite.
const WORTH: f64 = 1.5;

impl Walls {
    /// Die Wände mit den Stopfen, die sich lohnen: wo man sie sieht, sonst nur große. An einer
    /// Figur wären es Tausende, und zu jedem führe die Düse eigens hin.
    pub fn plugged(self, width: f64, seen: impl Fn(&Wall) -> bool) -> Vec<Wall> {
        let mut walls = self.walls;
        let worth = |w: &Wall| w.area() > WORTH * width * width || seen(w);
        walls.extend(self.plugs.into_iter().filter(worth));
        walls
    }
}

/// Maße der Wände.
#[derive(Debug, Clone, Copy)]
pub struct Shell {
    pub count: usize,
    pub outer: f64,
    pub inner: f64,
    /// So weit reicht die Füllung in die Wand, in Millimetern.
    pub overlap: f64,
}

impl Shell {
    pub fn width(&self, index: usize) -> f64 {
        if index == 0 { self.outer } else { self.inner }
    }

    pub fn band(&self) -> f64 {
        (0..self.count).map(|i| self.width(i)).sum()
    }
}

/// Ringe um `width` / 2 innerhalb des Randes. Ohne solche, die so schmal sind,
/// dass Hin- und Rückweg übereinanderlägen.
pub(crate) fn rings(region: &Region, inset: f64, index: usize, width: f64) -> Vec<Wall> {
    region
        .grown(-inset)
        .loops()
        .map(|l| Wall::ring(l, index, width))
        .filter(|w| width_inside(w) >= width || is_round(w, width))
        .collect()
}

/// Ob irgendwo im Ring ein Kreis mit `width` Durchmesser Platz hat. Bei runden Stellen ist die
/// mittlere Breite nur halb so groß wie der Durchmesser, sie allein ließe dünne Zapfen weg.
fn is_round(w: &Wall, width: f64) -> bool {
    let mut points = w.points.clone();
    if signed(w) < 0.0 {
        points.reverse();
    }
    !Region::new([points]).grown(-width / 2.0).is_empty()
}

/// Doppelte Fläche im Ring, negativ um ein Loch.
fn signed(w: &Wall) -> f64 {
    let cross = |[a, b]: [Spot; 2]| a[0] * b[1] - b[0] * a[1];
    w.pieces().map(|(ends, _)| cross(ends)).sum()
}

/// Mittlere Breite der Fläche in einem Ring.
fn width_inside(w: &Wall) -> f64 {
    signed(w).abs() / w.length().max(1e-9)
}

/// Wände mit fester Breite. Schmale Stellen bleiben für [`thin_gaps`] übrig.
pub fn fixed(region: &Region, shell: &Shell) -> Walls {
    let mut walls = Vec::new();
    let mut edge = 0.0;
    for i in 0..shell.count {
        let width = shell.width(i);
        walls.extend(rings(region, edge + width / 2.0, i, width));
        edge += width;
    }
    Walls {
        walls,
        plugs: Vec::new(),
        inside: region.grown(-(edge - shell.overlap).max(0.0)),
    }
}

/// Schmalere freie Stellen behalten alle Wände, in Bahnbreiten.
const OPEN: f64 = 3.0;

/// Wo über `region` nichts mehr kommt, steht nur die Außenwand. Der Rest dahinter gehört
/// der Oberseite. `make` baut Wände, `above` ist die nächste Schicht.
pub fn one_on_top(
    region: &Region,
    above: Option<&Region>,
    shell: &Shell,
    make: impl Fn(&Region, &Shell) -> Walls,
) -> Walls {
    let outer = Shell {
        count: shell.count.min(1),
        overlap: 0.0,
        ..*shell
    };
    let mut out = make(region, &outer);
    let open = match above {
        Some(a) => out.inside.minus(a),
        None => out.inside.clone(),
    };
    let open = open.without_narrow(OPEN * shell.inner).within(&open);
    if shell.count < 2 || open.is_empty() {
        return make(region, shell);
    }
    let rest = Shell {
        count: shell.count - 1,
        outer: shell.inner,
        ..*shell
    };
    let rest = make(&out.inside.minus(&open), &rest);
    let deeper = |w: Wall| Wall {
        index: w.index + 1,
        ..w
    };
    out.walls.extend(rest.walls.into_iter().map(deeper));
    out.plugs.extend(rest.plugs.into_iter().map(deeper));
    // Auch hier reicht die Füllung ein Stück in die Wände
    let open = open.grown(shell.overlap);
    out.inside = rest
        .inside
        .plus(&open.within(&out.inside.grown(shell.overlap)));
    out
}

/// Stellen im Wandband, die keine Wand fester Breite erreicht.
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

    fn shell(count: usize) -> Shell {
        Shell {
            count,
            outer: 0.4,
            inner: 0.5,
            overlap: 0.0,
        }
    }

    #[test]
    fn a_thin_pin_keeps_its_wall() {
        // 0,9 bis 1,6 mm: genau dort blieb die Spitze einer Figur in manchen Schichten leer
        for k in 0..8 {
            let r = 0.45 + 0.05 * f64::from(k);
            let pin = crate::region::disk([3.0, 3.0], r);
            for walls in [
                fixed(&pin, &shell(2)),
                crate::adaptive::adaptive(&pin, &shell(2)),
            ] {
                let covered: f64 = walls.walls.iter().map(Wall::area).sum();
                assert!(covered > 0.5 * pin.area(), "Radius {r}: {covered}");
            }
        }
    }

    #[test]
    fn walls_step_inwards() {
        let w = fixed(&square(0.0, 0.0, 10.0), &shell(3));
        let index: Vec<_> = w.walls.iter().map(|w| w.index).collect();
        assert_eq!(index, [0, 1, 2]);
        for (w, side) in w.walls.iter().zip([9.6, 8.7, 7.7]) {
            assert!((w.length() - 4.0 * side).abs() < 1e-3, "{}", w.length());
        }
        assert!((w.inside.area() - 7.2 * 7.2).abs() < 1e-3);
    }

    #[test]
    fn a_narrow_rib_becomes_a_gap_instead_of_a_double_wall() {
        let rib = Region::new([vec![[0.0, 0.0], [20.0, 0.0], [20.0, 0.6], [0.0, 0.6]]]);
        assert!(fixed(&rib, &shell(2)).walls.is_empty());
        assert!(thin_gaps(&rib, 2, 0.4, false).area() > 11.0);
        assert!(thin_gaps(&square(0.0, 0.0, 10.0), 2, 0.4, false).is_empty());
    }
}
