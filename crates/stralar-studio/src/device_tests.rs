//! Die Seite „Drucker“ mit Meldungen, wie ein echter sie schickt.

use super::tests::Bench;
use crate::state::Page;
use crate::theme::{DARK, LIGHT};
use crate::view_side::with_nozzle;
use std::sync::Arc;
use stralar_printer::{Activity, Identity, Phase, Picture, Pin, Sight, Status, Tray, View};

fn tray(place: &str, name: Option<&str>, material: &str, color: Option<[u8; 3]>) -> Tray {
    Tray {
        place: place.into(),
        empty: material.is_empty(),
        code: String::new(),
        material: material.into(),
        name: name.map(Into::into),
        color,
        left: name.map(|_| 64),
        loaded: place == "A2",
    }
}

fn view(model: &'static str, nozzle: f32) -> View {
    let pin = Pin::from_hex(&"ab".repeat(32)).unwrap();
    View {
        phase: Phase::Online,
        identity: Some(Identity::new("00M00TEST000001", pin, Some(model))),
        status: Some(Status {
            activity: Activity::Printing,
            job: Some("Schraubzwingenhalter".into()),
            percent: Some(41),
            minutes_left: Some(95),
            layer: Some((60, 150)),
            nozzle: Some((219.8, 220.0)),
            bed: Some((55.0, 55.0)),
            chamber: Some(38.0),
            nozzles: vec![nozzle],
            trays: vec![
                tray("A1", Some("PLA Basic"), "PLA", Some([255, 106, 19])),
                tray("A2", Some("PETG HF"), "PETG", Some([20, 20, 22])),
                tray("A3", None, "", None),
            ],
            trouble: false,
        }),
    }
}

#[test]
fn the_printer_page_shows_and_compares() {
    for (theme, look) in [(DARK, "dunkel"), (LIGHT, "hell")] {
        let Some(mut b) = Bench::new(theme) else {
            return;
        };
        b.click(790.0, 32.0);
        assert_eq!(b.app.state.page, Page::Device);
        b.picture(&format!("{look}-drucker-leer"));
        b.app.state.device.address = "192.168.178.40".into();
        b.app.state.device.code = "12345678".into();
        b.app.state.device.view = view("X1 Carbon", 0.4);
        b.picture(&format!("{look}-drucker"));
        b.click(1200.0, 130.0);
        b.picture(&format!("{look}-drucker-liste"));
        b.click(300.0, 780.0);
        let mut idle = view("X1 Carbon", 0.4);
        let status = idle.status.as_mut().unwrap();
        status.activity = Activity::Finished;
        b.app.state.device.view = idle;
        b.picture(&format!("{look}-drucker-fertig"));
        b.app.state.device.sight = Some(Sight::Starting);
        b.picture(&format!("{look}-kamera-wartet"));
        let shade = |i: u32| [(i % 176 + 40) as u8, (i / 176 * 2) as u8, 90, 255];
        b.app.state.device.picture = Some(Arc::new(Picture {
            width: 176,
            height: 108,
            pixels: (0..176 * 108).flat_map(shade).collect(),
        }));
        b.app.state.device.sight = Some(Sight::Live);
        b.picture(&format!("{look}-kamera"));
        b.app.state.device.sight = None;
        b.app.state.device.view = view("A1 mini", 0.6);
        b.picture(&format!("{look}-drucker-falsch"));
        assert_eq!(b.app.state.printer.model, "X1 Carbon");
        b.click(1150.0, 520.0);
        let want = with_nozzle("A1 mini", 0.6).unwrap();
        assert_eq!(b.app.state.printer.id, want.id);
    }
}

#[test]
fn address_and_code_can_be_typed() {
    let Some(mut b) = Bench::new(DARK) else {
        return;
    };
    b.app.state.page = Page::Device;
    b.frame();
    b.click(1150.0, 272.0);
    b.write("10.0.0.7");
    b.click(1150.0, 350.0);
    b.write("abc");
    b.write("d");
    let d = &b.app.state.device;
    assert_eq!((d.address.as_str(), d.code.as_str()), ("10.0.0.7", "abcd"));
    // Noch einmal hinein und eins löschen: Der alte Code ist ganz ausgewählt
    b.click(300.0, 500.0);
    b.click(1150.0, 350.0);
    b.write("neu");
    assert_eq!(b.app.state.device.code, "neu");
}
