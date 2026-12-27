#![forbid(unsafe_code)]
//! Der eigene Rechenkern: aus Dreiecken werden Schichten, aus Schichten Bahnen.
//!
//! Er kennt weder Drucker noch Oberfläche, nur Maße in Millimetern. Gleiche
//! Eingabe gibt immer das gleiche Ergebnis, egal wie viele Prozessorkerne rechnen.

mod adaptive;
mod adhesion;
mod bead;
mod cut;
mod fuzzy;
mod heights;
mod infill;
mod iron;
mod marks;
mod order;
mod overhang;
mod params;
mod plan;
mod region;
mod round;
mod rows;
mod seam;
mod share;
mod sparse;
mod strips;
mod support;
mod surfaces;
mod thin;
mod tint;
mod tools;
mod tower;
mod travel;
mod vase;
mod walls;
mod watch;
mod waves;

pub use adaptive::adaptive;
pub use adhesion::{Adhesion, Brim};
pub use bead::Bead;
pub use cut::{Cut, cut};
pub use fuzzy::Fuzzy;
pub use heights::{fine_heights, heights};
pub use infill::{Fill, Line, fill};
pub use iron::{Iron, IronAt};
pub use marks::{Marks, Painted, SeamMarks, marks};
pub use order::{Halt, Kind, Path, Step, order};
pub use params::{Params, Pattern};
pub use plan::{LayerPlan, plan};
pub use region::{Region, Spot};
pub use seam::{Scarf, Seam, SeamAt};
pub use share::Share;
pub use sparse::{Filling, Zone, Zones};
pub use support::{Kind as SupportKind, Support, SupportLayer, support};
pub use surfaces::{Surfaces, surfaces};
pub use tint::{Faces, Tint, tints};
pub use tools::Tools;
pub use tower::Tower;
pub use vase::vase_fits;
pub use walls::{Shell, Wall, Walls, fixed, thin_gaps};
pub use watch::Watch;

/// Rechnet `f` für alle Zahlen unter `n` auf allen Prozessorkernen. Die
/// Reihenfolge der Ergebnisse bleibt. `None`, wenn `watch` abbricht.
pub(crate) fn parallel<T: Send>(
    n: usize,
    watch: Watch,
    f: impl Fn(usize) -> T + Sync,
) -> Option<Vec<T>> {
    use std::sync::atomic::{AtomicUsize, Ordering};
    let next = AtomicUsize::new(0);
    let done = AtomicUsize::new(0);
    let hands = std::thread::available_parallelism()
        .map_or(4, usize::from)
        .min(n.max(1));
    let mut found: Vec<(usize, T)> = std::thread::scope(|scope| {
        let work = || {
            let mut mine = Vec::new();
            loop {
                let i = next.fetch_add(1, Ordering::Relaxed);
                if i >= n || watch.stopped() {
                    return mine;
                }
                mine.push((i, f(i)));
                let count = done.fetch_add(1, Ordering::Relaxed) + 1;
                watch.done(count as f64 / n as f64);
            }
        };
        let hands: Vec<_> = (0..hands).map(|_| scope.spawn(work)).collect();
        hands
            .into_iter()
            .flat_map(|h| match h.join() {
                Ok(v) => v,
                Err(e) => std::panic::resume_unwind(e),
            })
            .collect()
    });
    if found.len() != n {
        return None;
    }
    found.sort_unstable_by_key(|(i, _)| *i);
    Some(found.into_iter().map(|(_, t)| t).collect())
}
