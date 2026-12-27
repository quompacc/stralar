//! Macht aus den Umrissen einer Schrift saubere Flächen.

use stralar_core::Region;

/// So genau bleiben die Rundungen, in mm.
const DETAIL: f64 = 0.01;

/// Geschlossene Ränder, in mm.
pub type Rings = Vec<Vec<[f64; 2]>>;

/// Buchstaben bestehen oft aus Strichen, die sich überlappen. Hier werden sie eins:
/// Außenränder laufen danach gegen den Uhrzeigersinn, Löcher mit ihm.
pub fn letters(outlines: Rings) -> Rings {
    Region::new(outlines).simple(DETAIL).loops().collect()
}
