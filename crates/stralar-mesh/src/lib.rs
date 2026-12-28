#![forbid(unsafe_code)]
//! Körper aus Dreiecken: laden, stellen, zerteilen.

mod fill;
mod join;
mod lay;
mod mend;
mod package;
mod paint;
mod part;
mod patch;
mod pins;
mod solid;
mod split;
mod stamp;
mod stl;
mod tail;
mod touch;
mod wear;

pub use join::{Join, JoinError};
pub use mend::{Mends, mend};
pub use package::{Loaded, load_3mf};
pub use paint::{Brush, Coat, Mark};
pub use part::{Bounds, Hit, Part};
pub use pins::{Pin, pins_part};
pub use split::SplitError;
pub use stamp::Spot;
pub use stl::{LoadError, load_stl};
pub use tail::Tail;

pub type Point = [f32; 3];
pub type Triangle = [Point; 3];
