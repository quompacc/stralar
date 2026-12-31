use super::*;

fn named(name: &str) -> Option<Theme> {
    from_settings(&format!("[general]\ntheme = \"{name}\"\n"))
}

fn contrast(a: Color, b: Color) -> f32 {
    let light = |c: Color| {
        let l = |v: f32| match v {
            _ if v <= 0.04045 => v / 12.92,
            _ => ((v + 0.055) / 1.055).powf(2.4),
        };
        0.2126 * l(c[0]) + 0.7152 * l(c[1]) + 0.0722 * l(c[2]) + 0.05
    };
    light(a).max(light(b)) / light(a).min(light(b))
}

#[test]
fn the_settings_choose_the_look() {
    assert_eq!((named("dark"), named("light")), (Some(DARK), Some(LIGHT)));
    assert_eq!(named("tokyo-dark").unwrap().accent, rgb(0xb593ef));
    assert_eq!((named("tokyo"), named("neon-dark")), (None, None));
    // Auch der Mauszeiger hat ein `theme`
    let text = "[general]\nlayout = \"compact\"\ntheme = \"dusk-light\"\n\n[cursor]\ntheme = \"X\"";
    assert_eq!(from_settings(text), named("dusk-light"));
    let text = "[general]\nhigh_contrast = true\ntheme = \"forest-dark\"";
    assert_eq!(from_settings(text), Some(strong(true)));
    assert_eq!(from_settings("[general]\n"), Some(DARK));
}

#[test]
fn every_look_is_readable() {
    let sides = WORLDS.map(|w| [("dark", w.0), ("light", w.0)]);
    let names = sides
        .as_flattened()
        .iter()
        .map(|(side, world)| match *world {
            "" => (*side).to_owned(),
            world => format!("{world}-{side}"),
        });
    for name in names {
        let t = named(&name).unwrap();
        for ground in [t.surface, t.raised, t.control, t.selected, t.control_hover] {
            assert!(contrast(t.text, ground) > 7.0, "{name}");
            assert!(contrast(t.dim, ground) > 4.5, "{name}");
        }
        assert!(contrast(t.on_accent, t.accent) > 4.5, "{name}");
        for sign in [t.error, t.warning, t.success] {
            assert!(contrast(sign, t.raised) > 4.5, "{name}");
        }
    }
}
