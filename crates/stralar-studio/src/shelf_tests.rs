//! Eigene Filamente und Druckprofile, mit der Maus angelegt und benutzt.

use super::tests::{Bench, table};
use crate::shelf::Pick;
use crate::state::Page;
use crate::theme::{DARK, LIGHT};
use crate::ui::Key;
use stralar_data::Place;

#[test]
fn own_filaments_and_profiles_work_from_the_window() {
    for (theme, look) in [(DARK, "dunkel"), (LIGHT, "hell")] {
        let Some(mut b) = Bench::new(theme) else {
            return;
        };
        b.app.state.add(table());
        b.app.state.look_at_parts();
        b.app.state.expert = true;
        b.app.state.set(Place::Process, "wallCount", 5.into());
        b.frame();
        b.picture(&format!("{look}-profil-offen"));
        // „Sichern“ neben der Auswahl, dann gleich tippen
        b.click(1290.0, 310.0);
        assert!(b.app.state.shelf.naming.is_some());
        b.write("Halter");
        b.picture(&format!("{look}-profil-name"));
        b.app.ui.input.keys.push(Key::Enter);
        b.frame();
        assert_eq!(b.app.state.shelf.profiles[0].name, "Halter");
        assert_eq!(
            (b.app.state.own_profile(), b.app.state.changes()),
            (Some(0), 0)
        );
        b.picture(&format!("{look}-profil"));
        b.app.state.expert = false;
        b.picture(&format!("{look}-profil-einfach"));

        b.app.state.page = Page::Filament(0);
        b.app.state.candidate = Some(b.app.state.pick_of(0));
        b.picture(&format!("{look}-filament-vorlage"));
        b.click(1150.0, 176.0 + 10.0 * 38.0);
        assert_eq!(b.app.state.candidate, Some(Pick::Own(0)));
        // Die erste Zeile ist die Düse
        b.click(1290.0, 64.0 + 82.0 + 19.0);
        b.write("213");
        b.picture(&format!("{look}-filament-eigen"));
        let own = b.app.state.shelf.filaments[0].filament().clone();
        assert_eq!(
            own.for_printer("bbl-x1-carbon-0.4")
                .unwrap()
                .nozzle_temperature,
            213.0
        );
        b.click(1150.0, 800.0);
        assert_eq!(b.app.state.page, Page::Prepare);
        assert_eq!(b.app.state.pick_of(0), Pick::Own(0));
        b.picture(&format!("{look}-filament-eingelegt"));
    }
}
