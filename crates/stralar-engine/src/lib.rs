#![forbid(unsafe_code)]
//! Rechnet aus Teilen und Einstellungen fertigen G-Code.
//!
//! Bis der eigene Kern in Rust steht, rechnet hier der Kern des alten
//! Stralar Studio. Er läuft als eigenes Programm.

mod job;
mod run;

pub use job::{Job, Slot, tool_order};
pub use run::{Cancel, Error, Sliced, Usage, find_engine, slice};
