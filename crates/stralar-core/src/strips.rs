//! Schmale volle Flächen. Quer gefüllt gäben sie lauter kurze Striche, bei denen die
//! Düse nur anfährt und bremst. Längs gefüllt sind es wenige lange.

use crate::adaptive::adaptive;
use crate::region::Region;
use crate::walls::{Shell, Wall};

/// Trennt Stücke ab, die nirgends breiter als `narrow` sind, und füllt sie längs mit
/// Bahnen der ungefähren Breite `width`. Der Rest bleibt für das normale Muster.
pub fn strips(region: &Region, narrow: f64, width: f64) -> (Region, Vec<Wall>) {
    if narrow <= 0.0 || region.is_empty() {
        return (region.clone(), Vec::new());
    }
    let islands = region.islands().into_iter();
    let (thin, wide): (Vec<_>, Vec<_>) = islands.partition(|r| r.grown(-narrow / 2.0).is_empty());
    let shell = Shell {
        // Mehr Ringe, als hineinpassen: Es bleibt nichts übrig
        count: (narrow / width).ceil() as usize,
        outer: width,
        inner: width,
        overlap: 0.0,
    };
    let walls = thin.iter().flat_map(|r| adaptive(r, &shell).walls);
    (Region::all(&wide), walls.collect())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::region::square;

    #[test]
    fn a_thin_ring_is_followed_and_a_wide_one_is_not() {
        let ring = |by: f64| square(0.0, 0.0, 40.0).minus(&square(by, by, 40.0 - 2.0 * by));
        let (rest, walls) = strips(&ring(1.7), 2.4, 0.4);
        assert!(rest.is_empty() && walls.len() < 8);
        let filled: f64 = walls
            .iter()
            .map(|w| w.length() * w.widths.iter().sum::<f64>() / w.widths.len() as f64)
            .sum();
        assert!((filled / ring(1.7).area() - 1.0).abs() < 0.05, "{filled}");
        let (rest, walls) = strips(&ring(4.0), 2.4, 0.4);
        assert!(walls.is_empty() && (rest.area() - ring(4.0).area()).abs() < 1e-6);
    }
}
