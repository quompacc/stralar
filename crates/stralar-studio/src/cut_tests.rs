//! Schneiden mit Schwalbenschwanz, mit der Maus.

use super::tests::Bench;
use crate::cutting::Hold;
use crate::parts::tests::block;
use crate::theme::{DARK, LIGHT};

#[test]
fn a_dovetail_is_shown_and_cut() {
    for (theme, look) in [(DARK, "dunkel"), (LIGHT, "hell")] {
        let Some(mut b) = Bench::new(theme) else {
            return;
        };
        b.app.state.add(block([50.0, 40.0, 40.0]));
        b.app.state.look_at_parts();
        b.frame();
        b.tool("Schneiden");
        b.click(470.0, 194.0);
        assert_eq!(b.app.state.bond.hold, Hold::Tail);
        b.picture(&format!("{look}-schwalbe"));
        b.click(490.0, 150.0);
        assert_eq!(b.app.state.parts.len(), 2);
        b.picture(&format!("{look}-schwalbe-geschnitten"));
    }
}
