//! Die Seite „Drucker“ mit Meldungen, wie ein echter sie schickt.

use super::tests::Bench;
use crate::state::Page;
use crate::theme::{DARK, LIGHT};
use crate::view_side::with_nozzle;
use std::sync::Arc;
use stralar_data::Place;
use stralar_printer::{Activity, Identity, Phase, Picture, Pin, Sight, Status, Tray, View};

fn tray(place: &str, name: Option<&str>, material: &str, color: Option<[u8; 3]>) -> Tray {
    Tray {
        number: 0,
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
            notice: None,
            locked: false,
            card: Some(true),
            light: Some(true),
        }),
        answer: None,
    }
}

#[test]
fn the_printer_page_shows_and_compares() {
    for (theme, look) in [(DARK, "dunkel"), (LIGHT, "hell")] {
        let Some(mut b) = Bench::new(theme) else {
            return;
        };
        b.click(790.0, 26.0);
        assert_eq!(b.app.state.page, Page::Device);
        b.picture(&format!("{look}-drucker-leer"));
        b.app.state.device.address = "192.168.178.40".into();
        b.app.state.device.code = "12345678".into();
        b.app.state.device.view = view("X1 Carbon", 0.4);
        b.picture(&format!("{look}-drucker"));
        b.click(1200.0, 118.0);
        b.picture(&format!("{look}-drucker-liste"));
        b.click(300.0, 768.0);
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
        b.click(1150.0, 420.0);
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
    b.click(1150.0, 324.0);
    b.write("10.0.0.7");
    b.click(1150.0, 402.0);
    b.write("abc");
    b.write("d");
    let d = &b.app.state.device;
    assert_eq!((d.address.as_str(), d.code.as_str()), ("10.0.0.7", "abcd"));
    // Noch einmal hinein und eins löschen: Der alte Code ist ganz ausgewählt
    b.click(300.0, 488.0);
    b.click(1150.0, 402.0);
    b.write("neu");
    assert_eq!(b.app.state.device.code, "neu");
}

/// Fertig gerechnet, passend verbunden und bereit.
fn ready(theme: crate::theme::Theme) -> Option<Bench> {
    let mut b = Bench::new(theme)?;
    let mut idle = view("X1 Carbon", 0.4);
    let status = idle.status.as_mut().unwrap();
    status.activity = Activity::Finished;
    for (n, t) in status.trays.iter_mut().enumerate() {
        t.number = n as u16;
    }
    b.app.state.device.view = idle;
    b.app.state.add(super::tests::table());
    b.frame();
    b.app.state.start(|| ());
    b.wait();
    b.app.state.page = Page::Device;
    Some(b)
}

const PRINT: [f32; 2] = [1150.0, 818.0];

#[test]
fn printing_needs_everything_in_place() {
    for (theme, look) in [(DARK, "dunkel"), (LIGHT, "hell")] {
        let Some(mut b) = ready(theme) else { return };
        b.picture(&format!("{look}-senden"));
        assert_eq!(b.app.state.hurdles(), [""; 0]);
        // Ohne die Bestätigung, dass die Platte leer ist, geschieht nichts
        b.click(PRINT[0], PRINT[1]);
        assert!(!b.app.state.device.out.is_busy() && b.app.state.device.out.stage.is_none());
        let place = |s: &mut crate::state::State| s.device.view.status.as_mut().unwrap().clone();
        let good = place(&mut b.app.state);
        for (change, want) in [
            (
                &(|p: &mut Status| p.locked = true) as &dyn Fn(&mut Status),
                "Entwicklermodus",
            ),
            (&|p| p.card = Some(false), "Speicherkarte"),
            (&|p| p.activity = Activity::Printing, "beschäftigt"),
            (&|p| p.trays[0].empty = true, "Platz A1 ist leer"),
            (
                &|p| p.trays[0].material = "PETG".into(),
                "Platz A1: PETG statt PLA",
            ),
            (
                &|p| drop(p.trays.remove(0)),
                "Platz A1 gibt es am Drucker nicht",
            ),
        ] {
            let mut bad = good.clone();
            change(&mut bad);
            // Ohne neu zu zeichnen: Ein anderes Filament im Fach verwirft sonst schon den Druck
            b.app.state.device.view.status = Some(bad);
            let all = b.app.state.hurdles();
            assert!(all.len() == 1 && all[0].contains(want), "{all:?}");
            assert!(!b.app.state.may_print());
        }
        b.app.state.device.view.status = Some(Status {
            locked: true,
            ..good
        });
        b.picture(&format!("{look}-senden-gesperrt"));
        b.app.state.device.out.stage = Some(stralar_printer::Stage::Uploading(41));
        b.picture(&format!("{look}-senden-laeuft"));
        let why = "Die Verbindung ist abgerissen, es wurde nichts gestartet";
        b.app.state.device.out.stage = Some(stralar_printer::Stage::Failed(why.into()));
        b.picture(&format!("{look}-senden-fehler"));
    }
}

#[test]
fn one_by_one_warns_before_the_start() {
    for (theme, look) in [(DARK, "dunkel"), (LIGHT, "hell")] {
        let Some(mut b) = ready(theme) else { return };
        let by_object = "by object".into();
        let s = &mut b.app.state;
        s.set(Place::Process, "printSequence", by_object);
        s.add(super::tests::table());
        s.arrange();
        s.start(|| ());
        b.wait();
        let sliced = b.app.state.sliced.clone().unwrap();
        assert_eq!((sliced.turns, sliced.problems.len()), (2, 0));
        b.app.state.page = Page::Preview;
        b.picture(&format!("{look}-vorschau-nacheinander"));
        b.app.state.page = Page::Device;
        b.picture(&format!("{look}-senden-nacheinander"));
    }
}

#[test]
fn the_order_says_what_the_printer_needs() {
    let Some(mut b) = ready(DARK) else { return };
    let picture = b.app.portrait(&mut b.gfx).unwrap();
    if let Some(folder) = std::env::var_os("STRALAR_BILDER") {
        let mut out =
            b"P7\nWIDTH 512\nHEIGHT 512\nDEPTH 4\nMAXVAL 255\nTUPLTYPE RGB_ALPHA\nENDHDR\n"
                .to_vec();
        out.extend(&picture.pixels);
        std::fs::write(std::path::Path::new(&folder).join("vorschaubild.pam"), out).unwrap();
    }
    // Ecke durchsichtig, Mitte in der Farbe des Teils
    assert_eq!(picture.pixels[3], 0);
    let [r, _, b_, a] = picture.pixels[(256 * 512 + 256) * 4..][..4] else {
        panic!()
    };
    assert!(a == 255 && r > b_, "orange: {r} {b_}");
    let order = b.app.state.order(picture).unwrap();
    assert_eq!(order.trays, [Some(0), None, None]);
    let p = &order.parcel;
    assert_eq!(
        (p.name.as_str(), p.model.as_str(), p.nozzle),
        ("Tisch", "X1 Carbon", 0.4)
    );
    assert!(p.gcode.contains("M620 S0A") && p.spools[0].grams > 1.0 && !p.supports);
    assert!(p.area[2] - p.area[0] > 59.0 && p.first_layer > 0.1);
    b.app.state.device.view.status.as_mut().unwrap().activity = Activity::Paused;
    let again = b.app.portrait(&mut b.gfx).unwrap();
    assert!(b.app.state.order(again).is_none());
}

#[test]
fn stopping_asks_first() {
    for (theme, look) in [(DARK, "dunkel"), (LIGHT, "hell")] {
        let Some(mut b) = Bench::new(theme) else {
            return;
        };
        b.app.state.page = Page::Device;
        b.app.state.device.view = view("X1 Carbon", 0.4);
        let set = |b: &mut Bench, a| b.app.state.device.view.status.as_mut().unwrap().activity = a;
        set(&mut b, Activity::Printing);
        b.picture(&format!("{look}-druckt"));
        // Der Knopf ganz rechts in der Karte des Drucks
        b.click(860.0, 233.0);
        assert!(b.app.state.device.sure);
        b.picture(&format!("{look}-abbrechen"));
        // Derselbe Platz heißt jetzt „Nein“: Ein Doppelklick bricht nichts ab
        b.click(860.0, 233.0);
        assert!(!b.app.state.device.sure && !b.app.state.device.is_asked());
        b.app.state.device.pretend_stop();
        set(&mut b, Activity::Preparing);
        b.picture(&format!("{look}-bricht-ab"));
        // Bis der Drucker reagiert, geht kein zweiter Befehl hinaus
        b.click(860.0, 233.0);
        assert!(!b.app.state.device.sure);
        set(&mut b, Activity::Paused);
        b.picture(&format!("{look}-angehalten"));
    }
}

#[test]
fn each_printer_keeps_its_own_connection() {
    for (theme, look) in [(DARK, "dunkel"), (LIGHT, "hell")] {
        let Some(mut b) = ready(theme) else { return };
        b.app.state.device.address = "10.0.0.7".into();
        b.frame();
        // Mit dem Voron ist vom Drucker von Bambu Lab nichts mehr zu sehen
        let voron = with_nozzle("Voron 350", 0.4).unwrap();
        b.app.state.set_printer(voron);
        b.picture(&format!("{look}-voron-verbinden"));
        assert_eq!(b.app.state.device.view.phase, Phase::Offline);
        assert_eq!(b.app.state.device.address, "");
        b.click(1150.0, 324.0);
        b.write("10.0.0.9");
        assert!(b.app.state.device.is_ready(), "no code needed");
        assert!(b.app.state.place_text(0).ends_with('1'));
        let mut v = view("X1 Carbon", 0.4);
        v.identity = Some(Identity::named(Some("Voron 350")));
        let status = v.status.as_mut().unwrap();
        status.trays.clear();
        status.chamber = None;
        b.app.state.device.view = v.clone();
        b.picture(&format!("{look}-voron-druckt"));
        v.status.as_mut().unwrap().activity = Activity::Idle;
        b.app.state.device.view = v;
        b.app.state.start(|| ());
        b.wait();
        b.app.state.page = Page::Device;
        b.picture(&format!("{look}-voron-senden"));
        assert_eq!(b.app.state.hurdles(), [""; 0]);
        assert!(b.app.state.may_print());
        let picture = b.app.portrait(&mut b.gfx).unwrap();
        let order = b.app.state.order(picture).unwrap();
        assert_eq!(order.parcel.model, "Voron 350");
        assert!(order.parcel.gcode.contains("PRINT_START"));
        // Beide Adressen bleiben, auch über einen Neustart
        let saved = b.app.state.export_devices();
        assert_eq!(saved["adresse"], "10.0.0.7");
        assert_eq!(saved["klipper"]["adresse"], "10.0.0.9");
        let mut new = crate::state::State::new();
        new.import_devices(&saved);
        assert_eq!(new.export_devices(), saved);
        let x1 = with_nozzle("X1 Carbon", 0.4).unwrap();
        b.app.state.set_printer(x1);
        b.frame();
        assert_eq!(b.app.state.device.address, "10.0.0.7");
        assert!(b.app.state.may_print() || b.app.state.sliced.is_none());
    }
}
