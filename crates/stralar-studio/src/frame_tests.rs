//! Der Rahmen: Was ein Druck an welcher Stelle auslöst.

use super::*;
use crate::theme::DARK;

fn press(frame: &mut Frame, x: f32, y: f32) -> Option<Wish> {
    let mut ui = Ui::new(DARK);
    ui.input.mouse = [x, y];
    ui.input.pressed = true;
    ui.begin();
    frame.edges(&mut ui);
    frame.bar(&mut ui);
    ui.end();
    let at_once = frame.wish.take();
    ui.input.released = true;
    ui.begin();
    frame.bar(&mut ui);
    at_once.or(frame.wish.take())
}

fn own() -> Frame {
    Frame {
        own: true,
        ..Frame::new()
    }
}

#[test]
fn the_buttons_lie_where_other_windows_have_them() {
    let mut f = own();
    let close = 1360.0 - 12.0 - 16.0;
    assert_eq!(press(&mut f, close, 26.0), Some(Wish::Close));
    assert_eq!(press(&mut f, close - 32.0, 26.0), Some(Wish::Fill));
    assert_eq!(press(&mut f, close - 64.0, 26.0), Some(Wish::Minimize));
    // Wo der Desktop nicht ablegen kann, fehlt der Knopf und die anderen bleiben am Platz
    f.minimizes = false;
    assert_eq!(press(&mut f, close, 26.0), Some(Wish::Close));
    assert_eq!(press(&mut f, close - 64.0, 26.0), Some(Wish::Move));
}

#[test]
fn a_button_left_before_the_release_does_nothing() {
    let (mut f, mut ui) = (own(), Ui::new(DARK));
    ui.input.mouse = [1332.0, 26.0];
    ui.input.pressed = true;
    ui.begin();
    f.bar(&mut ui);
    assert_eq!(f.wish, None, "it waits for the release");
    ui.end();
    ui.input.mouse = [1332.0, 200.0];
    ui.input.released = true;
    ui.begin();
    f.bar(&mut ui);
    assert_eq!(f.wish, None);
}

#[test]
fn the_bar_moves_and_two_presses_fill() {
    let mut f = own();
    assert_eq!(press(&mut f, 400.0, 26.0), Some(Wish::Move));
    assert_eq!(press(&mut f, 400.0, 26.0), Some(Wish::Fill));
    assert_eq!(press(&mut f, 400.0, 26.0), Some(Wish::Move));
    assert_eq!(press(&mut f, 400.0, 200.0), None);
}

#[test]
fn edges_pull_unless_the_window_is_filled() {
    let mut f = own();
    assert_eq!(press(&mut f, 1.0, 400.0), Some(Wish::Pull([-1, 0])));
    assert_eq!(press(&mut f, 1359.0, 859.0), Some(Wish::Pull([1, 1])));
    f.filled = true;
    assert_eq!(press(&mut f, 1.0, 400.0), None);
}

#[test]
fn with_the_frame_of_the_system_nothing_is_drawn_twice() {
    let mut f = Frame {
        own: false,
        ..Frame::new()
    };
    assert_eq!(press(&mut f, 1332.0, 26.0), None);
    assert_eq!(press(&mut f, 1.0, 400.0), None);
    assert_eq!(f.start(1360.0), 1348.0);
}
