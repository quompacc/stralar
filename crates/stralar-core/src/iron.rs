//! Glätten: Die heiße Düse fährt noch einmal eng über fertige Flächen.

use crate::infill::{Fill, Line, fill};
use crate::params::Pattern;
use crate::region::Region;
use crate::surfaces::Surfaces;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum IronAt {
    /// Alles, was oben sichtbar bleibt.
    Top,
    /// Nur, wo das Teil zu Ende ist.
    Highest,
    /// Jede volle Schicht.
    Solid,
}

/// Längen in Millimetern.
#[derive(Debug, Clone, PartialEq)]
pub struct Iron {
    pub at: IronAt,
    /// Material im Verhältnis zu einer normalen Bahn.
    pub flow: f64,
    /// Abstand zum Rand der Fläche.
    pub inset: f64,
    pub spacing: f64,
}

/// Schmaleres lohnt nicht, in Millimetern.
const LEAST: f64 = 1.0;

/// Die Wege in einer Schicht, je Fläche eine Liste. `angle` ist die Richtung der Linien
/// darunter, `above` der Umriss der nächsten Schicht.
pub fn iron(
    s: &Surfaces,
    outline: &Region,
    above: Option<&Region>,
    i: &Iron,
    angle: f64,
) -> Vec<Vec<Line>> {
    let area = match i.at {
        IronAt::Top => s.top.clone(),
        IronAt::Solid => Region::all([&s.top, &s.bottom, &s.solid]),
        IronAt::Highest => {
            let ends: Vec<Region> = outline
                .islands()
                .into_iter()
                .filter(|r| above.is_none_or(|a| r.within(a).is_empty()))
                .collect();
            s.top.within(&Region::all(&ends))
        }
    };
    let area = area.grown(-i.inset).without_narrow(LEAST);
    // Quer über die Rillen, so füllen sie sich
    let f = Fill {
        link: 2.5,
        ..Fill::full(Pattern::Monotonic, i.spacing.max(0.05), angle + 90.0)
    };
    let lists = area.islands().into_iter().map(|r| fill(&r, &f));
    lists.filter(|l| !l.is_empty()).collect()
}
