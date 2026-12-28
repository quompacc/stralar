//! Macht aus den Flächen der Stützen Bahnen.

use super::{Kind, Shape, Support, SupportLayer};
use crate::adaptive::adaptive;
use crate::infill::{Fill, fill};
use crate::params::Pattern;
use crate::region::Region;
use crate::walls::{Shell, Wall};

/// Ab diesem Radius bekommt ein Stamm bei „nach Dicke“ eine zweite Wand.
const STRONG: f64 = 2.5;
/// Nachbarlinien werden verbunden, wenn der Weg höchstens so viele Abstände lang ist.
const LINK: f64 = 2.5;

fn rings(region: &Region, count: usize, width: f64) -> (Vec<Wall>, Region) {
    let mut made = adaptive(
        region,
        &Shell {
            count,
            outer: width,
            inner: width,
            overlap: 0.0,
        },
    );
    let inside = std::mem::take(&mut made.inside);
    (made.plugged(width, |_| false), inside)
}

pub fn layer(shape: &Shape, s: &Support, width: f64) -> SupportLayer {
    let mut out = SupportLayer {
        area: shape.base.plus(&shape.dense),
        dense: shape.dense.clone(),
        level: shape.level.filter(|_| !shape.dense.is_empty()),
        ..SupportLayer::default()
    };
    let lines = |r: &Region, density: f64, angle: f64| {
        let f = Fill::full(Pattern::Lines, width, angle);
        fill(
            r,
            &Fill {
                density,
                link: LINK,
                ..f
            },
        )
    };
    match s.kind {
        Kind::Column => {
            // Ein Ring hält die einzelnen Linien zusammen
            let (walls, inside) = rings(&shape.base, 1, width);
            out.walls = walls;
            let density = s.density.clamp(0.05, 1.0);
            out.lines = lines(&inside, density, 0.0);
        }
        Kind::Tree if !shape.foot.is_empty() => {
            let (walls, inside) = rings(&shape.base, 2, width);
            out.walls = walls;
            out.lines = lines(&inside, 1.0, 45.0);
        }
        Kind::Tree if s.walls > 0 => out.walls = rings(&shape.base, s.walls, width).0,
        Kind::Tree => {
            let thick = shape.base.without_narrow(2.0 * STRONG);
            out.walls = rings(&shape.base, 1, width).0;
            // In Ecken blieben sonst einzelne Knubbel, die im hohlen Stamm hingen
            let second = thick.grown(-width).without_narrow(STRONG);
            out.walls.extend(rings(&second, 1, width).0);
        }
    }
    // Jede Schicht quer zur vorigen
    let across = |level: usize| if level.is_multiple_of(2) { 90.0 } else { 0.0 };
    if let Some(level) = out.level {
        let mut inside = shape.dense.clone();
        if level > 0 {
            // Der Ring gibt den Linien Halt. Direkt unter dem Teil fehlt er, dann löst
            // sich die Schicht leichter
            let (walls, rest) = rings(&inside, 1, width);
            (out.dense_walls, inside) = (walls, rest);
        }
        let density = width / s.roof_spacing.max(width);
        out.dense_lines = lines(&inside, density, across(level));
    }
    out
}
