//! Schmale volle Flächen. Quer gefüllt gäben sie lauter kurze Striche, bei denen die
//! Düse nur anfährt und bremst. Längs gefüllt sind es wenige lange.

use crate::adaptive::adaptive;
use crate::region::Region;
use crate::thin::far;
use crate::walls::{Shell, Wall};

/// Trennt Stücke ab, die nirgends breiter als `narrow` sind, und füllt sie längs mit
/// Bahnen der ungefähren Breite `width`. Der Rest bleibt für das normale Muster. `seen` sagt,
/// ob man eine Raupe später sieht.
pub fn strips(
    region: &Region,
    narrow: f64,
    width: f64,
    seen: impl Fn(&Wall) -> bool,
) -> (Region, Vec<Wall>) {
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
    let walls = thin
        .iter()
        .flat_map(|r| chained(adaptive(r, &shell).plugged(width, &seen), width));
    (Region::all(&wide), walls.collect())
}

/// Hängt offene Raupen aneinander, deren Enden höchstens `reach` auseinanderliegen. Sonst setzte
/// die Düse dort ab und gleich daneben wieder an.
fn chained(walls: Vec<Wall>, reach: f64) -> Vec<Wall> {
    let (mut out, mut open): (Vec<_>, Vec<_>) = walls.into_iter().partition(|w| w.closed);
    while let Some(mut now) = open.pop() {
        // Erst am Ende weiter, dann umgedreht am Anfang
        for _ in 0..2 {
            while let Some(end) = now.points.last().copied() {
                let ends = |w: &Wall| [w.points[0], w.points[w.points.len() - 1]];
                let away = |w: &Wall| ends(w).map(|p| far(p, end));
                let near = |w: &Wall| away(w)[0].min(away(w)[1]);
                let best =
                    (0..open.len()).min_by(|a, b| near(&open[*a]).total_cmp(&near(&open[*b])));
                let Some(i) = best.filter(|i| near(&open[*i]) <= reach) else {
                    break;
                };
                let mut next = open.swap_remove(i);
                if away(&next)[1] < away(&next)[0] {
                    turn(&mut next);
                }
                now.points.append(&mut next.points);
                now.widths.append(&mut next.widths);
            }
            turn(&mut now);
        }
        out.push(now);
    }
    out
}

fn turn(w: &mut Wall) {
    w.points.reverse();
    w.widths.reverse();
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::region::square;

    #[test]
    fn beads_that_meet_become_one() {
        let bead = |x: f64, y: f64| Wall {
            points: vec![[x, 0.0], [y, 0.0]],
            widths: vec![0.4; 2],
            index: 0,
            closed: false,
        };
        // Eine liegt andersherum, eine ist zu weit weg
        let list = vec![
            bead(0.0, 1.0),
            bead(2.0, 1.2),
            bead(2.3, 3.0),
            bead(4.0, 5.0),
        ];
        let mut out = chained(list, 0.4);
        out.sort_by_key(|w| w.points.len());
        assert_eq!(out.len(), 2);
        assert_eq!(out[0].points.len(), 2);
        assert!((out[1].length() - 3.0).abs() < 1e-9);
    }

    #[test]
    fn a_thin_ring_is_followed_and_a_wide_one_is_not() {
        let ring = |by: f64| square(0.0, 0.0, 40.0).minus(&square(by, by, 40.0 - 2.0 * by));
        let (rest, walls) = strips(&ring(1.7), 2.4, 0.4, |_| true);
        assert!(rest.is_empty() && walls.len() < 8);
        let filled: f64 = walls
            .iter()
            .map(|w| w.length() * w.widths.iter().sum::<f64>() / w.widths.len() as f64)
            .sum();
        assert!((filled / ring(1.7).area() - 1.0).abs() < 0.05, "{filled}");
        let (rest, walls) = strips(&ring(4.0), 2.4, 0.4, |_| true);
        assert!(walls.is_empty() && (rest.area() - ring(4.0).area()).abs() < 1e-6);
    }
}
