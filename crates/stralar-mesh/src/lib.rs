#![forbid(unsafe_code)]
//! Körper aus Dreiecken: laden, stellen, sichern.

mod part;
mod stl;

pub use part::{Bounds, Part};
pub use stl::{LoadError, load_stl, write_stl};

pub type Point = [f32; 3];
pub type Triangle = [Point; 3];
