#![forbid(unsafe_code)]
//! Rechnet aus Teilen und Einstellungen fertigen G-Code.
//!
//! Bis der eigene Kern in Rust steht, rechnet hier der Kern des alten
//! Stralar Studio. Er läuft als eigenes Programm.

mod change;
#[cfg(test)]
mod compare;
mod cool;
mod head;
mod job;
mod own;
mod pace;
mod params;
mod run;
mod values;

pub use job::{Job, Slot, tool_order};
pub use own::slice_own;
pub use run::{Cancel, Error, Sliced, Usage, find_engine, slice};
