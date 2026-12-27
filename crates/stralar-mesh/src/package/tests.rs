use super::zip::crc;
use super::*;

/// Packt Texte in ein Archiv. `deflate` nimmt die einfachste gepackte Form.
fn pack(files: &[(&str, &str)], deflate: bool) -> Vec<u8> {
    let (mut out, mut list) = (Vec::new(), Vec::new());
    for (name, text) in files {
        let data = if deflate {
            miniz_oxide::deflate::compress_to_vec(text.as_bytes(), 6)
        } else {
            text.as_bytes().to_vec()
        };
        let mut head = Vec::new();
        head.extend([20, 0, 0, 0]);
        head.extend(if deflate { [8, 0] } else { [0, 0] });
        head.extend([0; 4]);
        head.extend(crc(text.as_bytes()).to_le_bytes());
        head.extend((data.len() as u32).to_le_bytes());
        head.extend((text.len() as u32).to_le_bytes());
        head.extend((name.len() as u16).to_le_bytes());
        head.extend([0, 0]);
        let at = out.len() as u32;
        out.extend(b"PK\x03\x04");
        out.extend(&head);
        out.extend(name.as_bytes());
        out.extend(data);
        list.extend(b"PK\x01\x02\x14\x00");
        list.extend(&head);
        list.extend([0; 10]);
        list.extend(at.to_le_bytes());
        list.extend(name.as_bytes());
    }
    let (at, count) = (out.len() as u32, files.len() as u16);
    out.extend(&list);
    out.extend(b"PK\x05\x06\0\0\0\0");
    out.extend([count.to_le_bytes(), count.to_le_bytes()].concat());
    out.extend((list.len() as u32).to_le_bytes());
    out.extend(at.to_le_bytes());
    out.extend([0, 0]);
    out
}

/// Ein Würfel mit dieser Kante, eine Ecke im Ursprung.
fn cube(edge: f32) -> String {
    let mut s = String::from("<mesh><vertices>");
    for i in 0..8 {
        let p = [0, 1, 2].map(|k| if i >> k & 1 == 1 { edge } else { 0.0 });
        s += &format!("<vertex x=\"{}\" y=\"{}\" z=\"{}\"/>", p[0], p[1], p[2]);
    }
    s += "</vertices><triangles>";
    for q in [
        [0, 2, 3, 1],
        [4, 5, 7, 6],
        [0, 1, 5, 4],
        [2, 6, 7, 3],
        [0, 4, 6, 2],
        [1, 3, 7, 5],
    ] {
        for [a, b, c] in [[q[0], q[1], q[2]], [q[0], q[2], q[3]]] {
            s += &format!("<triangle v1=\"{a}\" v2=\"{b}\" v3=\"{c}\"/>");
        }
    }
    s + "</triangles></mesh>"
}

fn model(inner: &str, items: &str) -> String {
    format!(
        "<model unit=\"millimeter\"><resources>{inner}</resources><build>{items}</build></model>"
    )
}

fn volume(p: &Part) -> f32 {
    p.placed()
        .map(|[a, b, c]| crate::part::dot(a, crate::part::cross3(b, c)) / 6.0)
        .sum()
}

const MAIN: &str = "3D/3dmodel.model";

#[test]
fn a_plain_file_keeps_names_units_and_turns() {
    let text = model(
        &format!("<object id=\"3\" name=\"Kl&#246;tzchen\">{}</object>", cube(1.0)),
        // Einmal gedreht, einmal gespiegelt und verschoben
        "<item objectid=\"3\" transform=\"0 0 2 0 1 0 -1 0 0 5 5 5\"/><item objectid=\"3\" transform=\"-1 0 0 0 1 0 0 0 3 0 0 0\"/>",
    )
    .replace("millimeter", "inch");
    for packed in [false, true] {
        let l = load_3mf(&pack(&[(MAIN, &text)], packed)).unwrap();
        assert_eq!(l.parts.len(), 2);
        assert_eq!(l.parts[0].name, "Klötzchen");
        for (p, want) in l.parts.iter().zip([[25.4, 25.4, 50.8], [25.4, 25.4, 76.2]]) {
            let size = p.size();
            assert!((0..3).all(|k| (size[k] - want[k]).abs() < 1e-3), "{size:?}");
            // Nach außen gerichtet, auch gespiegelt
            assert!((volume(p) / want.iter().product::<f32>() - 1.0).abs() < 1e-3);
        }
        assert!(!l.paint_lost && !l.helpers_lost);
    }
}

#[test]
fn a_project_with_holes_materials_and_helpers_is_put_together() {
    let part = "<model unit=\"millimeter\"><resources>";
    let bodies = format!(
        "{part}<object id=\"1\">{}</object><object id=\"2\">{}</object><object id=\"4\">{}</object></resources><build/></model>",
        cube(20.0),
        cube(10.0),
        cube(10.0).replacen("v3=", "paint_color=\"8\" v3=", 1),
    );
    let at = |id: u32, x: f32, y: f32, z: f32| {
        format!(
            "<component p:path=\"/3D/Objects/a.model\" objectid=\"{id}\" transform=\"1 0 0 0 1 0 0 0 1 {x} {y} {z}\"/>"
        )
    };
    let all = [
        at(1, 0.0, 0.0, 0.0),
        at(2, 5.0, 5.0, 15.0),
        at(4, 20.0, 0.0, 0.0),
        at(2, 0.0, 0.0, 30.0),
    ]
    .concat();
    let main = model(
        &format!("<object id=\"9\"><components>{all}</components></object>"),
        "<item objectid=\"9\"/>",
    );
    let config = |kind: &str| {
        format!("<config><object id=\"9\"><metadata key=\"name\" value=\"Halter\"/><metadata key=\"extruder\" value=\"1\"/>
        <part id=\"1\" subtype=\"normal_part\"><metadata key=\"name\" value=\"egal\"/></part>
        <part id=\"2\" subtype=\"{kind}\"></part>
        <part id=\"4\" subtype=\"normal_part\"><metadata key=\"extruder\" value=\"3\"/></part></object></config>")
    };
    let load = |kind: &str| {
        let files = [
            (MAIN, main.as_str()),
            ("3D/Objects/a.model", &bodies),
            ("Metadata/model_settings.config", &config(kind)),
        ];
        load_3mf(&pack(&files, true)).unwrap()
    };
    let l = load("negative_part");
    let p = &l.parts[0];
    assert_eq!((l.parts.len(), p.name.as_str()), (1, "Halter"));
    assert_eq!(p.size(), [30.0, 20.0, 20.0]);
    assert!(
        (volume(p) - (8000.0 + 1000.0 - 500.0)).abs() < 1.0,
        "{}",
        volume(p)
    );
    assert_eq!(p.colors(), [Some(0), Some(2)]);
    assert!(l.paint_lost && !l.helpers_lost);
    let l = load("modifier_part");
    assert!(l.helpers_lost && (volume(&l.parts[0]) - 9000.0).abs() < 1.0);
}

#[test]
fn one_mesh_can_hold_several_bodies() {
    // Wie PrusaSlicer: ein Netz, die Aufgaben stehen je Bereich
    let two = cube(10.0).replace("</triangles></mesh>", "");
    let rest = cube(10.0);
    let rest = rest.split("<triangles>").nth(1).unwrap();
    let text = model(
        &format!("<object id=\"1\">{two}{rest}</object>"),
        "<item objectid=\"1\"/>",
    );
    let config = "<config><object id=\"1\"><volume firstid=\"0\" lastid=\"11\"><metadata type=\"volume\" key=\"volume_type\" value=\"ModelPart\"/></volume><volume firstid=\"12\" lastid=\"23\"><metadata type=\"volume\" key=\"volume_type\" value=\"ParameterModifier\"/></volume></object></config>";
    let l = load_3mf(&pack(&[(MAIN, &text), (FILES_PRUSA, config)], false)).unwrap();
    assert!(l.helpers_lost);
    assert_eq!(l.parts[0].triangles(), 12);
}

const FILES_PRUSA: &str = "Metadata/Slic3r_PE_model.config";

#[test]
fn broken_and_hostile_files_are_refused() {
    let fail = |inner: &str, items: &str| {
        load_3mf(&pack(&[(MAIN, &model(inner, items))], true)).unwrap_err()
    };
    assert_eq!(fail("", ""), LoadError::Empty);
    assert_eq!(fail("", "<item objectid=\"1\"/>"), LoadError::Broken);
    // Ein Objekt, das sich selbst enthält, und eines, das sich ins Unendliche vermehrt
    let own = "<object id=\"1\"><components><component objectid=\"1\"/></components></object>";
    assert_eq!(fail(own, "<item objectid=\"1\"/>"), LoadError::Broken);
    let many: String = (1..12)
        .map(|i| {
            format!(
                "<object id=\"{i}\"><components>{}</components></object>",
                format!("<component objectid=\"{}\"/>", i + 1).repeat(10)
            )
        })
        .collect();
    let many = many + "<object id=\"12\"/>";
    assert_eq!(fail(&many, "<item objectid=\"1\"/>"), LoadError::Broken);
    let bad = format!(
        "<object id=\"1\">{}</object>",
        cube(1.0).replace("v1=\"0\"", "v1=\"99\"")
    );
    assert_eq!(fail(&bad, "<item objectid=\"1\"/>"), LoadError::Broken);
    let print = pack(
        &[(MAIN, &model("", "")), ("Metadata/plate_1.gcode", "G1")],
        false,
    );
    assert_eq!(load_3mf(&print).unwrap_err(), LoadError::OnlyPrint);
    // An jeder Stelle abgeschnitten oder verändert: ein Fehler, nie ein Absturz
    let good = pack(
        &[(
            MAIN,
            &model(
                &format!("<object id=\"1\">{}</object>", cube(1.0)),
                "<item objectid=\"1\"/>",
            ),
        )],
        true,
    );
    assert!(load_3mf(&good).is_ok());
    for i in 0..good.len() {
        // Die letzten zwei Byte sind nur die Länge eines Kommentars
        assert!(i + 2 >= good.len() || load_3mf(&good[..i]).is_err());
        for v in [0, 0xff, good[i] ^ 1] {
            let mut b = good.clone();
            b[i] = v;
            let _ = load_3mf(&b);
        }
    }
}
