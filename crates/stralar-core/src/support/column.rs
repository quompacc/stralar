//! Säulen: Der Überhang wird gerade nach unten verlängert.

use super::room::Room;
use super::{Shape, Support};
use crate::region::Region;

/// Schmalere Ritzen zwischen Säulen werden geschlossen, in Bahnbreiten.
const SLIT: f64 = 3.0;

pub fn shapes(
    contacts: &[Region],
    room: &Room,
    s: &Support,
    width: f64,
    stop: &(dyn Fn() -> bool + Sync),
) -> Option<Vec<Shape>> {
    let n = contacts.len();
    let mut areas = vec![Region::default(); n];
    let mut column = Region::default();
    for i in (0..n).rev() {
        if stop() {
            return None;
        }
        // Was unterwegs auf das Teil trifft, endet dort
        if !contacts[i].is_empty() {
            // Unter Schrägen kommen lauter Streifen dazu, zusammen eine Säule
            column = column.plus(&contacts[i]).without_slits(SLIT * width);
        }
        column = column.minus(&room.closed[i]);
        areas[i] = column.without_narrow(width);
    }
    crate::parallel(n, stop, |i| {
        let mut out = Shape::default();
        for (k, contact) in contacts[i..].iter().take(s.roof).enumerate() {
            let part = contact.within(&areas[i]);
            if !part.is_empty() {
                out.add_dense(&part, k);
            }
        }
        // Boden auf dem Teil: was hier noch da ist und weiter unten nicht mehr
        for k in 1..=s.floor.min(i) {
            let part = areas[i].minus(&areas[i - k]).without_narrow(width);
            if !part.is_empty() {
                out.add_dense(&part, k - 1);
                break;
            }
        }
        out.base = areas[i].minus(&out.dense).without_narrow(width / 2.0);
        if i == 0 {
            // Etwas breiter steht sie fester
            out.base = out.base.grown(width).minus(&room.closed[0]);
        }
        out
    })
}
