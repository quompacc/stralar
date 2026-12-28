//! Malen mit Farben und mehrere Materialien, bedient über die Oberfläche.

use super::tests::{Bench, table};
use crate::state::{Page, Way};
use crate::theme::{DARK, LIGHT};
use stralar_data::Place;
use stralar_mesh::{Coat, Join};

#[test]
fn colours_are_painted_kept_and_printed() {
    for (theme, look) in [(DARK, "dunkel"), (LIGHT, "hell")] {
        let Some(mut b) = Bench::new(theme) else {
            return;
        };
        b.app.state.add(table());
        b.app.state.look_at_parts();
        b.frame();
        let at = b.app.state.parts[0].at;
        let on = |b: &Bench, p: [f32; 3]| {
            let p = [at[0] + p[0], at[1] + p[1], p[2]];
            crate::mouse::on_screen(&b.app.state, b.app.area, p).unwrap()
        };
        b.tool("Farbe malen");
        // Vierter Platz, vordere Kante der Tischplatte als ganze Fläche
        b.click(515.0, 105.0);
        assert_eq!(b.app.state.ink, Some(3));
        b.click(296.0, 149.0);
        assert_eq!(b.app.state.brush_way, Way::Face);
        let [x, y] = on(&b, [0.0, -20.0, 27.0]);
        b.click(x, y);
        // Ein Fleck oben mit dem Pinsel, das Bein kommt vom Teil
        b.app.state.brush_way = Way::Brush;
        b.app.state.brush_size = 16.0;
        b.app.state.ink = Some(1);
        let [x, y] = on(&b, [-20.0, 0.0, 30.0]);
        b.click(x, y);
        assert_eq!(b.app.state.job().colors(), [0, 1, 3]);
        let told = b.app.state.message.take();
        assert_eq!(told.as_deref(), Some("PETG hält nicht auf PLA"));
        b.picture(&format!("{look}-farbe"));
        // Beschriftet und ausgeschnitten bleibt alles, wie es war
        b.app.state.lettering.words = "Größe 8".into();
        b.app.state.lettering.ink = Some(2);
        b.tool("Text");
        let [x, y] = on(&b, [8.0, 0.0, 30.0]);
        b.click(x, y);
        b.picture(&format!("{look}-farbe-text"));
        b.click(480.0, 241.0);
        assert_eq!(b.app.state.job().colors(), [0, 1, 2, 3]);
        b.app.state.start(|| ());
        b.wait();
        let s = b.app.state.sliced.clone().expect("sliced");
        assert!(s.problems.is_empty(), "{:?}", s.problems);
        assert_eq!(s.usage.len(), 4);
        b.picture(&format!("{look}-farbe-vorschau"));
        b.app.state.page = Page::Prepare;
        // Ein ganzes Teil in einer Farbe, als Einziges ohne Wechsel
        b.tool("Farbe malen");
        b.app.state.wipe(Coat::Color);
        b.app.state.brush_way = Way::Part;
        let [x, y] = on(&b, [-20.0, 0.0, 30.0]);
        b.click(x, y);
        assert_eq!(b.app.state.job().tool_order(), [1]);
        b.picture(&format!("{look}-farbe-teil"));
        b.app.state.undo();
        b.app.state.undo();
        assert_eq!(b.app.state.job().colors(), [0, 1, 2, 3]);
    }
}

#[test]
fn a_joined_part_keeps_both_materials() {
    let Some(mut b) = Bench::new(DARK) else {
        return;
    };
    let s = &mut b.app.state;
    s.add(table());
    s.add(table());
    let at = s.parts[0].at;
    s.parts[1].at = [at[0] + 10.0, at[1] + 5.0];
    s.parts[1].color = Some(2);
    (s.selected, s.join_how) = (Some(0), Join::Both);
    s.join();
    assert_eq!(s.parts.len(), 1);
    assert_eq!(s.job().colors(), [0, 2]);
}

/// Bei „Art“ ist nur orange, was wirklich trennt, nicht die dichten Lagen darunter.
#[test]
fn only_the_separating_layers_count_as_interface() {
    for (theme, look) in [(DARK, "dunkel"), (LIGHT, "hell")] {
        let Some(mut b) = Bench::new(theme) else {
            return;
        };
        let orange = crate::view_preview::kind_color(stralar_gcode::Kind::Interface);
        let orange = orange.map(|v| (v * 255.0) as u8);
        let mut layers = |slot: u8| {
            let s = &mut b.app.state;
            s.parts.clear();
            s.add(table());
            s.set(Place::Support, "enabled", serde_json::json!(true));
            s.set(
                Place::Process,
                "supportInterfaceFilament",
                serde_json::json!(slot),
            );
            s.look_at_parts();
            s.page = Page::Prepare;
            b.frame();
            b.click(1150.0, 818.0);
            b.wait();
            b.frame();
            let s = &mut b.app.state;
            s.page = Page::Preview;
            s.by_material = false;
            s.camera.pitch = 0.1;
            b.picture(&format!("{look}-trennschicht-{slot}"));
            let sliced = b.app.state.sliced.clone().unwrap();
            let p = crate::view_preview::paths(&sliced, &[], None);
            let has = |w: &[u32]| {
                let beads = &p.beads[w[0] as usize..w[1] as usize];
                beads.iter().any(|b| b.color == orange)
            };
            p.starts.windows(2).filter(|w| has(w)).count()
        };
        assert_eq!(layers(0), 3);
        assert_eq!(layers(2), 2);
    }
}
