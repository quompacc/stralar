//! Schickt Drucke an einen nachgestellten Drucker mit Speicherkarte.

mod fake;

use fake::{CODE, Line, X1C, config, door, papers};
use rustls::HandshakeKind;
use std::collections::HashMap;
use std::io::{Read, Write};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use stralar_printer::*;

/// Was der Drucker erlebt hat und wie er sich verhält.
#[derive(Default)]
struct World {
    card: HashMap<String, Vec<u8>>,
    /// Empfangene Druckaufträge.
    orders: Vec<serde_json::Value>,
    /// Meldet sich mit diesem Zustand, sobald etwas auf der Karte liegt.
    after_upload: Option<&'static str>,
    refuses: bool,
    mute: bool,
    full: bool,
    resumed: bool,
}

type Shared = Arc<Mutex<World>>;

fn report(json: &str) -> Vec<u8> {
    let topic = b"device/x/report";
    let long = 2 + topic.len() + json.len();
    let mut m = vec![0x30, long as u8 | 0x80, (long >> 7) as u8, 0, 15];
    m.extend(topic);
    m.extend(json.as_bytes());
    m
}

const IDLE: &str = r#"{"print":{"gcode_state":"FINISH","nozzle_diameter":"0.4","sdcard":true,"fun":"20011830F9CFF",
 "ams":{"ams_exist_bits":"1","tray_exist_bits":"b","ams":[{"id":"0","tray":[
 {"id":"0","tray_type":"PLA","x":1},{"id":"1","tray_type":"PETG","x":1},{"id":"2"},{"id":"3","tray_type":"PLA","x":1}]}]},
 "vt_tray":{"id":"254","tray_type":"PETG-CF"}}}"#;

/// Zustand melden und Aufträge annehmen.
fn talk(mut s: Line, world: &Shared, first: &str) -> std::io::Result<()> {
    s.sock.set_read_timeout(Some(Duration::from_millis(20)))?;
    let (mut mine, mut piece) = (Vec::new(), [0; 4096]);
    let mut warned = false;
    loop {
        match s.read(&mut piece) {
            Ok(0) => return Ok(()),
            Ok(n) => mine.extend(&piece[..n]),
            Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {}
            Err(e) => return Err(e),
        }
        let text = String::from_utf8_lossy(&mine).into_owned();
        if text.contains("bblp") {
            s.write_all(&[0x20, 2, 0, 0])?;
            mine.clear();
        } else if text.contains("pushall") {
            s.write_all(&report(first))?;
            mine.clear();
        } else if let Some(state) = [
            ("pause", "PAUSE"),
            ("resume", "RUNNING"),
            ("stop", "FAILED"),
        ]
        .iter()
        .find(|c| text.contains(&format!("\"command\":\"{}\"", c.0)))
        .map(|c| c.1)
        {
            let from = text.find("{\"print\"").unwrap();
            let mut answer: serde_json::Value = serde_json::from_str(&text[from..]).unwrap();
            let mut w = world.lock().unwrap();
            w.orders.push(answer["print"].clone());
            answer["print"]["result"] = if w.refuses { "fail" } else { "success" }.into();
            answer["print"]["reason"] = format!("{:120}", "").into();
            s.write_all(&report(&answer.to_string()))?;
            if !w.refuses {
                let news = format!(
                    r#"{{"print":{{"gcode_state":"{state}","pad":"{:200}"}}}}"#,
                    ""
                );
                s.write_all(&report(&news))?;
            }
            mine.clear();
        } else if let Some(from) = text.find("{\"system\"") {
            let mut answer: serde_json::Value = serde_json::from_str(&text[from..]).unwrap();
            let mut w = world.lock().unwrap();
            let order = answer["system"].clone();
            answer["system"]["result"] = if w.refuses { "fail" } else { "success" }.into();
            s.write_all(&report(&answer.to_string()))?;
            if !w.refuses {
                let lamp =
                    serde_json::json!({ "node": order["led_node"], "mode": order["led_mode"] });
                let news = serde_json::json!({ "print": { "lights_report": [lamp] } });
                s.write_all(&report(&news.to_string()))?;
            }
            w.orders.push(order);
            mine.clear();
        } else if text.contains("project_file") {
            // Bestätigter Empfang: 0x32
            assert_eq!(mine[0], 0x32);
            let from = text.find("{\"print\"").unwrap();
            let order: serde_json::Value = serde_json::from_str(&text[from..]).unwrap();
            let mut w = world.lock().unwrap();
            let mut answer = order.clone();
            answer["print"]["result"] = if w.refuses { "fail" } else { "success" }.into();
            answer["print"]["reason"] = if w.refuses { "zu heiß" } else { "" }.into();
            if !w.mute {
                s.write_all(&report(&answer.to_string()))?;
            }
            w.orders.push(order["print"].clone());
            mine.clear();
        }
        let w = world.lock().unwrap();
        if let Some(state) = w.after_upload.filter(|_| !warned && !w.card.is_empty()) {
            warned = true;
            let line = format!(
                r#"{{"print":{{"gcode_state":"{state}","pad":"{:200}"}}}}"#,
                ""
            );
            s.write_all(&report(&line))?;
        }
        drop(w);
        s.flush()?;
    }
}

/// Die Speicherkarte. Wie beim echten muss die zweite Verbindung die erste fortsetzen.
fn store(mut s: Line, world: &Shared, own: &Arc<rustls::ServerConfig>) -> std::io::Result<()> {
    let (mut mine, mut piece) = (String::new(), [0; 1024]);
    let say = |s: &mut Line, t: &str| s.write_all(format!("{t}\r\n").as_bytes()).and(s.flush());
    say(&mut s, "220-Willkommen\r\n220 bereit")?;
    let (from_data, data) = std::sync::mpsc::channel();
    let mut folder = false;
    loop {
        let n = s.read(&mut piece)?;
        if n == 0 {
            return Ok(());
        }
        mine += &String::from_utf8_lossy(&piece[..n]);
        while let Some(end) = mine.find("\r\n") {
            let line: String = mine.drain(..end + 2).collect();
            let (word, rest) = line.trim().split_once(' ').unwrap_or((line.trim(), ""));
            let key = format!("/model/{rest}");
            let answer = match word {
                "USER" => "331 Kennwort".into(),
                "PASS" if rest == CODE => "230 gut".into(),
                "PASS" => "530 nein".into(),
                "TYPE" | "PBSZ" | "PROT" => "200 gut".into(),
                "CWD" if folder => "250 gut".into(),
                "CWD" => "550 fehlt".into(),
                "MKD" => {
                    folder = true;
                    "257 angelegt".into()
                }
                "PASV" => {
                    let (world, from_data) = (world.clone(), from_data.clone());
                    let place = door(own.clone(), move |mut d: Line| {
                        let mut all = Vec::new();
                        let mut piece = [0; 16 << 10];
                        let good = loop {
                            match d.read(&mut piece) {
                                Ok(0) => break true,
                                Ok(n) => all.extend(&piece[..n]),
                                Err(_) => break false,
                            }
                            // Eine Karte ist langsamer als der Rechner
                            std::thread::sleep(Duration::from_micros(500));
                        };
                        let kind = d.conn.handshake_kind();
                        world.lock().unwrap().resumed = kind == Some(HandshakeKind::Resumed);
                        let _ = from_data.send((good, all));
                        Ok(())
                    });
                    let port: u16 = place.rsplit(':').next().unwrap().parse().unwrap();
                    // Eine falsche Adresse, wie sie hinter einer Weiterleitung vorkommt
                    format!("227 gut (10,9,8,7,{},{})", port >> 8, port & 255)
                }
                "STOR" if world.lock().unwrap().full => "552 voll".into(),
                "STOR" => {
                    say(&mut s, "150 los")?;
                    let (good, all) = data.recv().unwrap();
                    world.lock().unwrap().card.insert(key, all);
                    if good { "226 fertig" } else { "426 abgerissen" }.into()
                }
                "SIZE" => format!("213 {}", world.lock().unwrap().card[&key].len()),
                "DELE" => {
                    world.lock().unwrap().card.remove(&key);
                    "250 weg".into()
                }
                _ => "221 Ende".into(),
            };
            say(&mut s, &answer)?;
        }
    }
}

struct Printer {
    link: Link,
    pin: Pin,
    store: String,
    world: Shared,
}

fn printer(new: bool, first: &str) -> Printer {
    let world = Shared::default();
    let own = config(papers(X1C), new);
    let (w, first) = (world.clone(), first.replace('\n', ""));
    let address = door(own.clone(), move |line| talk(line, &w, &first));
    let (w, c) = (world.clone(), own.clone());
    let store = door(own, move |line| store(line, &w, &c));
    let link = Link::open(
        Login {
            address,
            code: CODE.into(),
            known: None,
        },
        || (),
    );
    let pin = wait(|| link.view().status.and(link.view().identity)).pin;
    Printer {
        link,
        pin,
        store,
        world,
    }
}

fn wait<T>(mut get: impl FnMut() -> Option<T>) -> T {
    let since = Instant::now();
    loop {
        if let Some(v) = get() {
            return v;
        }
        assert!(since.elapsed() < Duration::from_secs(10));
        std::thread::sleep(Duration::from_millis(5));
    }
}

/// Ein Druck aus den Plätzen 0 und 3 der Datei.
fn order(trays: &[Option<u16>], long: usize) -> Order {
    let spool = |slot| Spool {
        slot,
        code: "GFL99".into(),
        material: "PLA".into(),
        color: [1, 2, 255],
        metres: 1.5,
        grams: 4.5,
    };
    let used = (0..trays.len()).filter(|i| trays[*i].is_some());
    // Schlecht zu packen, damit das Hochladen dauert
    let mut seed = 1u32;
    let mut noise = || {
        seed ^= seed << 13;
        seed ^= seed >> 17;
        seed ^= seed << 5;
        char::from(33 + (seed % 90) as u8)
    };
    Order {
        parcel: Parcel {
            gcode: (0..long).map(|_| noise()).collect(),
            name: "Halter <groß> & schön".into(),
            model: "X1 Carbon".into(),
            nozzle: 0.4,
            plate: "Textured PEI Plate".into(),
            seconds: 3600.0,
            spools: used.map(spool).collect(),
            supports: true,
            area: [10.0, 20.0, 30.0, 50.0],
            first_layer: 0.2,
            picture: Picture {
                width: 512,
                height: 512,
                pixels: vec![200; 512 * 512 * 4],
            },
        },
        trays: trays.to_vec(),
        level: true,
        flow: false,
    }
}

fn run(p: &Printer, order: Order) -> Stage {
    let s = Sending::open(&p.link, &p.store, CODE, p.pin, order, || ());
    wait(|| Some(s.stage()).filter(|s| matches!(s, Stage::Started | Stage::Failed(_))))
}

fn failed(stage: Stage) -> String {
    match stage {
        Stage::Failed(why) => why,
        other => panic!("{other:?}"),
    }
}

#[test]
fn a_print_arrives_and_starts_once() {
    for new in [false, true] {
        let p = printer(new, IDLE);
        let stage = run(&p, order(&[Some(3), None, None, Some(0)], 300_000));
        assert_eq!(stage, Stage::Started);
        std::thread::sleep(Duration::from_millis(100));
        let w = p.world.lock().unwrap();
        assert!(w.resumed, "the printer insists on that");
        let [order] = &w.orders[..] else {
            panic!("{:?}", w.orders)
        };
        assert_eq!(order["ams_mapping"], serde_json::json!([3, -1, -1, 0]));
        assert_eq!(
            (&order["use_ams"], &order["bed_levelling"]),
            (&true.into(), &true.into())
        );
        let url = order["url"].as_str().unwrap();
        let file = &w.card[url.strip_prefix("file:///mnt/sdcard").unwrap()];
        assert!(file.starts_with(b"PK\x03\x04") && file.len() > 100_000);
        if let Some(folder) = std::env::var_os("STRALAR_PAKET") {
            std::fs::write(folder, file).unwrap();
        }
    }
}

#[test]
fn the_outer_spool_prints_alone() {
    let p = printer(true, IDLE);
    assert_eq!(run(&p, order(&[None, Some(254)], 10)), Stage::Started);
    let sent = p.world.lock().unwrap().orders[0].clone();
    assert_eq!(
        (&sent["use_ams"], &sent["ams_mapping"]),
        (&false.into(), &serde_json::json!([]))
    );
    let why = failed(run(&p, order(&[Some(0), Some(254)], 10)));
    assert_eq!(why, "Außenspule und Materialfächer gehen nicht zusammen");
    assert_eq!(p.world.lock().unwrap().orders.len(), 1);
}

#[test]
fn nothing_starts_unless_everything_fits() {
    let one = || order(&[Some(0)], 10);
    let mut wrong = one();
    wrong.parcel.nozzle = 0.6;
    let mut other = one();
    other.parcel.model = "A1".into();
    let cases = [
        (
            IDLE.to_owned(),
            wrong,
            "Der Druck passt nicht zum verbundenen Drucker",
        ),
        (
            IDLE.to_owned(),
            other,
            "Der Druck passt nicht zum verbundenen Drucker",
        ),
        (
            IDLE.to_owned(),
            order(&[Some(2)], 10),
            "Ein benötigtes Fach ist leer",
        ),
        (
            IDLE.replace("FINISH", "RUNNING"),
            one(),
            "Der Drucker ist beschäftigt",
        ),
        (
            IDLE.replace("FINISH", "WASNEUES"),
            one(),
            "Der Drucker ist beschäftigt",
        ),
        (
            IDLE.replace("1830F", "1A30F"),
            one(),
            "Am Drucker ist der Entwicklermodus aus",
        ),
        (
            IDLE.replace("true", "false"),
            one(),
            "Im Drucker steckt keine Speicherkarte",
        ),
    ];
    for (first, order, want) in cases {
        let p = printer(true, &first);
        assert_eq!(failed(run(&p, order)), want);
        let w = p.world.lock().unwrap();
        assert!(w.orders.is_empty() && w.card.is_empty(), "{want}");
    }
}

#[test]
fn trouble_on_the_way_stops_the_start() {
    let p = printer(true, IDLE);
    // Während des Hochladens beginnt jemand am Display einen Druck
    p.world.lock().unwrap().after_upload = Some("RUNNING");
    let mut big = order(&[Some(0)], 10);
    big.parcel.gcode = "x".into();
    let stage = run(&p, big);
    let w = p.world.lock().unwrap();
    // Je nach Augenblick vor oder nach der Prüfung, aber nie ein stiller Fehler
    match stage {
        Stage::Failed(why) => {
            assert_eq!(why, "Der Drucker ist beschäftigt");
            assert!(w.orders.is_empty());
        }
        _ => assert_eq!(w.orders.len(), 1),
    }
    drop(w);
    let p = printer(true, IDLE);
    p.world.lock().unwrap().refuses = true;
    let why = failed(run(&p, order(&[Some(0)], 10)));
    assert_eq!(why, "Der Drucker hat abgelehnt: zu heiß");
    p.world.lock().unwrap().full = true;
    let why = failed(run(&p, order(&[Some(0)], 10)));
    assert_eq!(why, "Die Speicherkarte im Drucker nimmt die Datei nicht an");
    let s = Sending::open(
        &p.link,
        &p.store,
        "falsch",
        p.pin,
        order(&[Some(0)], 10),
        || (),
    );
    let end = wait(|| Some(s.stage()).filter(|s| matches!(s, Stage::Failed(_))));
    assert_eq!(failed(end), "Der Drucker hat die Anmeldung abgelehnt");
    assert_eq!(p.world.lock().unwrap().orders.len(), 1);
}

#[test]
fn cancelling_leaves_nothing_behind() {
    let p = printer(true, IDLE);
    let s = Sending::open(
        &p.link,
        &p.store,
        CODE,
        p.pin,
        order(&[Some(0)], 8_000_000),
        || (),
    );
    wait(|| matches!(s.stage(), Stage::Uploading(1..=90)).then_some(()));
    drop(s);
    std::thread::sleep(Duration::from_millis(500));
    let w = p.world.lock().unwrap();
    assert!(w.card.is_empty() && w.orders.is_empty());
}

/// Eine andere Kennung an der Tür zur Karte: Der Code bleibt geheim.
#[test]
fn a_foreign_card_gets_nothing() {
    let (p, other) = (printer(true, IDLE), printer(true, IDLE));
    let s = Sending::open(
        &p.link,
        &other.store,
        CODE,
        p.pin,
        order(&[Some(0)], 10),
        || (),
    );
    let end = wait(|| Some(s.stage()).filter(|s| matches!(s, Stage::Failed(_))));
    assert_eq!(failed(end), "Der Drucker hat die Anmeldung abgelehnt");
    assert!(other.world.lock().unwrap().card.is_empty());
}

#[test]
fn a_running_print_can_be_paused_resumed_and_stopped() {
    let p = printer(true, &IDLE.replace("FINISH", "RUNNING"));
    let now = |a: Activity| {
        wait(|| {
            let v = p.link.view();
            v.status.filter(|s| s.activity == a).map(|_| ())
        });
    };
    assert_eq!(p.link.control(Control::Resume), None, "nothing to resume");
    for (what, then) in [
        (Control::Pause, Activity::Paused),
        (Control::Resume, Activity::Printing),
        (Control::Stop, Activity::Failed),
    ] {
        let number = p.link.control(what).unwrap();
        now(then);
        assert_eq!(p.link.view().answer, Some((number, Answer::Taken)));
        assert_eq!(p.link.control(what), None, "once is enough");
    }
    assert_eq!(p.world.lock().unwrap().orders.len(), 3);
    let p = printer(
        true,
        &IDLE.replace("1830F", "1A30F").replace("FINISH", "RUNNING"),
    );
    assert_eq!(p.link.control(Control::Stop), None, "locked");
    let p = printer(true, &IDLE.replace("FINISH", "RUNNING"));
    p.world.lock().unwrap().refuses = true;
    let number = p.link.control(Control::Pause).unwrap();
    let answer = wait(|| p.link.view().answer);
    assert!(answer.0 == number && matches!(answer.1, Answer::Denied(_)));
}

#[test]
fn the_light_goes_on_and_off_even_while_printing() {
    let dark = r#""lights_report":[{"node":"chamber_light","mode":"off"}],"gcode_state":"RUNNING""#;
    let first = IDLE.replace(r#""gcode_state":"FINISH""#, dark);
    let p = printer(true, &first);
    let light = || p.link.view().status.and_then(|s| s.light);
    assert_eq!(light(), Some(false));
    for on in [true, false] {
        let number = p.link.light(on).unwrap();
        wait(|| (light() == Some(on)).then_some(()));
        assert_eq!(p.link.view().answer, Some((number, Answer::Taken)));
    }
    let orders = p.world.lock().unwrap().orders.clone();
    assert_eq!(
        (&orders[0]["led_mode"], &orders[1]["led_mode"]),
        (&"on".into(), &"off".into())
    );
    // Der Druck läuft weiter
    assert_eq!(p.link.view().status.unwrap().activity, Activity::Printing);
    p.world.lock().unwrap().refuses = true;
    p.link.light(true).unwrap();
    wait(|| matches!(p.link.view().answer, Some((_, Answer::Denied(_)))).then_some(()));
    assert_eq!(light(), Some(false));
    let p = printer(true, IDLE);
    assert_eq!(p.link.light(true), None, "no light known");
    let p = printer(true, &first.replace("1830F", "1A30F"));
    assert_eq!(p.link.light(true), None, "locked");
}
