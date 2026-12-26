#![forbid(unsafe_code)]
//! Liest fertigen G-Code zurück: für die Vorschau, für die Prüfung vor dem
//! Druck und für eine Fortschrittsanzeige nach Zeit.

mod check;
mod progress;
mod read;

pub use check::{Limits, Problem, check};
pub use progress::rewrite_progress;
pub use read::{Kind, Layer, Move, Program, read};
