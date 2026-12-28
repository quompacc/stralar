//! Der Reinigungsturm und die Materialwechsel, mit der Maus.

use super::tests::{Bench, table};
use crate::mouse::on_screen;
use crate::state::Page;
use crate::theme::{DARK, LIGHT};
use stralar_data::Place;
use stralar_engine::Purpose;

#[test]
fn the_tower_can_be_dragged_and_let_go() {
    for (theme, look) in [(DARK, "dunkel"), (LIGHT, "hell")] {
        let Some(mut b) = Bench::new(theme) else {
            return;
        };
        b.app.state.add(table());
        let s = &mut b.app.state;
        s.set(Place::Support, "enabled", true.into());
        s.set(Place::Process, "supportInterfaceFilament", 2.into());
        s.set(Place::Process, "enablePrimeTower", true.into());
        b.frame();
        assert!(b.app.state.tower.shown.is_none(), "not known yet");
        b.app.state.start(|| ());
        b.wait();
        let sliced = b.app.state.sliced.clone().expect("sliced");
        assert_eq!(sliced.purposes.len(), Purpose::ALL.len());
        b.picture(&format!("{look}-gewichte"));
        b.app.state.page = Page::Prepare;
        b.app.state.look(crate::camera::Side::Free);
        b.picture(&format!("{look}-turm"));
        let [low, high] = b.app.state.tower.shown.expect("the tower is there");
        let top = [(low[0] + high[0]) / 2.0, (low[1] + high[1]) / 2.0, high[2]];
        let to = [60.0, 200.0, high[2]];
        let [from, to] =
            [top, to].map(|p| on_screen(&b.app.state, b.app.area, p).expect("in view"));
        b.app.ui.input.mouse = from;
        (b.app.ui.input.pressed, b.app.ui.input.down) = (true, true);
        b.frame();
        b.app.ui.input.pressed = false;
        b.app.ui.input.mouse = to;
        b.frame();
        (b.app.ui.input.released, b.app.ui.input.down) = (true, false);
        b.frame();
        let at = b.app.state.tower.at.expect("moved by hand");
        assert!(
            (at[0] - 60.0).abs() < 1.0 && (at[1] - 200.0).abs() < 1.0,
            "{at:?}"
        );
        assert!(b.app.state.sliced.is_none());
        b.picture(&format!("{look}-turm-verschoben"));
        b.app.state.start(|| ());
        b.wait();
        let [low, high] = b.app.state.sliced.clone().unwrap().tower.unwrap();
        assert!(((low[0] + high[0]) / 2.0 - at[0]).abs() < 0.6);
        assert!(b.app.state.message.is_none());
        // Auf dem Teil geht es nicht: Er weicht aus und sagt es
        b.app.state.tower.at = Some(b.app.state.parts[0].at);
        b.app.state.start(|| ());
        b.wait();
        assert!(
            b.app
                .state
                .message
                .as_ref()
                .unwrap()
                .contains("ausgewichen")
        );
        b.app.state.page = Page::Prepare;
        b.app.state.undo();
        b.app.state.free_tower();
        assert!(b.app.state.tower.at.is_none());
    }
}

/// Nur was etwas bewirkt, steht im Reiter. Die Suche findet auch das Übrige.
#[test]
fn the_expert_view_is_short_until_something_is_on() {
    let Some(mut b) = Bench::new(DARK) else {
        return;
    };
    b.app.state.add(table());
    b.app.state.expert = true;
    b.app.state.tab = 3;
    b.app.state.set(Place::Support, "expansion", 1.5.into());
    b.picture("dunkel-profi-kurz");
    b.app.state.search = "ast".into();
    b.picture("dunkel-profi-suche");
}

/// Viele Wechsel fallen auf, bevor jemand druckt.
#[test]
fn many_changes_are_said() {
    let Some(mut b) = Bench::new(DARK) else {
        return;
    };
    let mut post = crate::parts::tests::block([12.0, 12.0, 8.0]);
    post.color = Some(2);
    b.app
        .state
        .add(crate::parts::tests::block([12.0, 12.0, 8.0]));
    b.app.state.add(post);
    b.app.state.start(|| ());
    b.wait();
    let s = b.app.state.sliced.clone().expect("sliced");
    assert!(s.swaps.count > 20 && crate::view_result::costly(&s));
    b.picture("dunkel-wechsel");
}
