#![forbid(unsafe_code)]
//! Körper aus Dreiecken: laden, stellen, zerteilen.

mod fill;
mod lay;
mod paint;
mod part;
mod split;
mod stl;

pub use paint::{Brush, Coat, Mark};
pub use part::{Bounds, Hit, Part};
pub use split::SplitError;
pub use stl::{LoadError, load_stl};

pub type Point = [f32; 3];
pub type Triangle = [Point; 3];
