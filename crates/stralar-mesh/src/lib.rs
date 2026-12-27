#![forbid(unsafe_code)]
//! Körper aus Dreiecken: laden, stellen, zerteilen.

mod fill;
mod join;
mod lay;
mod paint;
mod part;
mod patch;
mod solid;
mod split;
mod stamp;
mod stl;
mod touch;
mod wear;

pub use join::{Join, JoinError};
pub use paint::{Brush, Coat, Mark};
pub use part::{Bounds, Hit, Part};
pub use split::SplitError;
pub use stamp::Spot;
pub use stl::{LoadError, load_stl};

pub type Point = [f32; 3];
pub type Triangle = [Point; 3];
