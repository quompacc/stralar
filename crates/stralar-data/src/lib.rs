#![forbid(unsafe_code)]
//! Drucker, Druckprofile, Filamente und die Einstellungen der Profi-Ansicht.
//!
//! Alle Daten liegen in `data/` und entstehen durch `tools/uebernehmen.py`.

mod filament;
mod idle;
mod own;
mod printer;
mod settings;

pub use filament::{Filament, FilamentLibrary, Plate, Variant};
pub use own::{KNOBS, Knob, Own};
pub use printer::{Exchange, Printer, Process, printers, processes};
pub use settings::{Field, Group, Kind, Place, Settings, Tab, tabs};
