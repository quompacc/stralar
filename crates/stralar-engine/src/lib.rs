#![forbid(unsafe_code)]
//! Rechnet aus Teilen und Einstellungen fertigen G-Code.
//!
//! Der Kern liefert die Wege, hier kommen Tempo, Filament und die Abläufe des Druckers dazu.

mod change;
mod cool;
mod head;
mod job;
mod letters;
mod own;
mod pace;
mod params;
mod run;
mod share;
mod turns;
mod values;

pub use job::{Job, Slot, paints_support};
pub use letters::{Rings, letters};
pub use own::slice;
pub use params::pattern_lines;
pub use run::{Error, Progress, Sliced, Usage};
pub use share::{Purpose, Swaps};
pub use turns::one_by_one;
pub use values::plate_name;
