//! Ein nachgestellter Drucker mit Moonraker. Am echten bewegt sich dabei nichts.

use serde_json::{Value, json};
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use stralar_printer::{
    Activity, Answer, Control, Link, Parcel, Phase, Picture, Sending, Shape, Stage, misfits,
};

const SHAPE: Shape = Shape {
    model: "Voron 350",
    most: [350.0, 350.0, 290.0],
};

struct Fake {
    state: &'static str,
    took: f64,
    done: f64,
    klippy: &'static str,
    nozzle: f64,
    high: f64,
    /// Was gleich nach dem Hochladen mit dem Zustand geschieht.
    after_upload: Option<&'static str>,
    /// Statt aller Antworten.
    code: Option<u16>,
    /// Alle Befehle und der Inhalt der letzten Datei.
    posts: Vec<String>,
    file: Vec<u8>,
}

type Shared = Arc<Mutex<Fake>>;

fn answer(f: &mut Fake, line: &str, body: &[u8]) -> (u16, Value) {
    if let Some(code) = f.code {
        return (code, json!({ "error": { "message": "nein" } }));
    }
    let mut words = line.split(' ');
    let (method, path) = (words.next().unwrap(), words.next().unwrap());
    if method == "POST" {
        f.posts.push(path.to_owned());
        match path {
            "/server/files/upload" => {
                f.file = body.to_vec();
                if let Some(state) = f.after_upload {
                    f.state = state;
                }
                return (201, json!({ "action": "create_file" }));
            }
            p if p.starts_with("/printer/print/start") => (f.state, f.took) = ("printing", 0.0),
            "/printer/print/pause" => f.state = "paused",
            "/printer/print/cancel" => f.state = "cancelled",
            _ => return (404, json!({})),
        }
        return (200, json!({ "result": "ok" }));
    }
    let status = if path.contains("configfile") {
        json!({ "configfile": { "settings": {
            "stepper_x": { "position_max": 350.0 }, "stepper_y": { "position_max": 350.0 },
            "stepper_z": { "position_max": f.high }, "extruder": { "nozzle_diameter": f.nozzle },
            "gcode_macro print_start": {}, "gcode_macro PRINT_END": {},
        } } })
    } else {
        json!({
            "webhooks": { "state": f.klippy, "state_message": "Lost communication\nmit dem MCU" },
            "print_stats": { "state": f.state, "print_duration": f.took, "message": "",
                "filename": "ordner/Deckel_stralar.gcode",
                "info": { "current_layer": 3, "total_layer": 40 } },
            "display_status": { "progress": f.done },
            "extruder": { "temperature": 219.6, "target": 220.0 },
            "heater_bed": { "temperature": 60.1, "target": 60.0 },
        })
    };
    (200, json!({ "result": { "status": status } }))
}

fn serve(mut stream: TcpStream, fake: &Shared) {
    let (mut all, mut piece) = (Vec::new(), [0; 4096]);
    let (head, end) = loop {
        let n = stream.read(&mut piece).unwrap_or(0);
        if n == 0 {
            return;
        }
        all.extend(&piece[..n]);
        if let Some(end) = all.windows(4).position(|w| w == b"\r\n\r\n") {
            break (String::from_utf8_lossy(&all[..end]).into_owned(), end + 4);
        }
    };
    let length = head
        .lines()
        .find_map(|l| l.strip_prefix("Content-Length: "));
    let length: usize = length.map_or(0, |l| l.parse().unwrap());
    while all.len() < end + length {
        let n = stream.read(&mut piece).unwrap_or(0);
        if n == 0 {
            return;
        }
        all.extend(&piece[..n]);
    }
    let line = head.lines().next().unwrap();
    let (code, value) = answer(&mut fake.lock().unwrap(), line, &all[end..]);
    let text = value.to_string();
    let _ = write!(
        stream,
        "HTTP/1.1 {code} x\r\ncontent-length: {}\r\n\r\n{text}",
        text.len()
    );
}

fn fake() -> (Shared, String) {
    let shared = Arc::new(Mutex::new(Fake {
        state: "standby",
        took: 0.0,
        done: 0.0,
        klippy: "ready",
        nozzle: 0.4,
        high: 290.0,
        after_upload: None,
        code: None,
        posts: Vec::new(),
        file: Vec::new(),
    }));
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = listener.local_addr().unwrap().to_string();
    let mine = shared.clone();
    std::thread::spawn(move || {
        for stream in listener.incoming().flatten() {
            serve(stream, &mine);
        }
    });
    (shared, address)
}

fn wait<T>(mut f: impl FnMut() -> Option<T>) -> T {
    let since = Instant::now();
    loop {
        if let Some(v) = f() {
            return v;
        }
        assert!(since.elapsed() < Duration::from_secs(10), "too long");
        std::thread::sleep(Duration::from_millis(10));
    }
}

fn link(address: &str) -> Link {
    let link = Link::klipper(address, SHAPE, || ());
    wait(|| link.view().status);
    link
}

fn parcel() -> Parcel {
    Parcel {
        gcode: "PRINT_START BED=60\nG1 X1\n".into(),
        name: "Großer Deckel".into(),
        model: "Voron 350".into(),
        nozzle: 0.4,
        plate: String::new(),
        seconds: 60.0,
        spools: Vec::new(),
        supports: false,
        area: [0.0; 4],
        first_layer: 0.2,
        picture: Picture {
            width: 32,
            height: 32,
            pixels: vec![200; 32 * 32 * 4],
        },
    }
}

/// Sendet und gibt das Ende zurück.
fn send(link: &Link) -> Stage {
    let s = Sending::klipper(link, parcel(), || ()).unwrap();
    wait(|| Some(s.stage()).filter(|s| matches!(s, Stage::Started | Stage::Failed(_))))
}

fn starts(f: &Shared) -> usize {
    let posts = &f.lock().unwrap().posts;
    posts.iter().filter(|p| p.contains("start")).count()
}

#[test]
fn the_state_reads_like_on_the_printer() {
    let (f, address) = fake();
    (f.lock().unwrap().state, f.lock().unwrap().took) = ("printing", 0.0);
    let l = link(&address);
    let v = l.view();
    let s = v.status.clone().unwrap();
    assert_eq!((v.phase, s.activity), (Phase::Online, Activity::Preparing));
    assert_eq!((s.job.as_deref(), s.layer), (Some("Deckel"), Some((3, 40))));
    assert_eq!(
        (s.nozzle, s.bed),
        (Some((219.6, 220.0)), Some((60.1, 60.0)))
    );
    assert_eq!(misfits(&l.view(), "Voron 350", 0.4), []);
    assert_eq!(misfits(&l.view(), "Voron 350", 0.8).len(), 1);
    {
        let mut f = f.lock().unwrap();
        (f.took, f.done) = (600.0, 0.25);
    }
    let s = wait(|| l.view().status.filter(|s| s.activity == Activity::Printing));
    assert_eq!((s.percent, s.minutes_left), (Some(25), Some(30)));
    f.lock().unwrap().klippy = "shutdown";
    let s = wait(|| l.view().status.filter(|s| s.trouble));
    assert!(!s.is_free());
    assert_eq!(s.notice.as_deref(), Some("Lost communication"));
}

#[test]
fn a_print_goes_up_whole_and_starts_once() {
    let (f, address) = fake();
    let l = link(&address);
    assert_eq!(send(&l), Stage::Started);
    let f = f.lock().unwrap();
    assert_eq!(
        f.posts,
        [
            "/server/files/upload",
            "/printer/print/start?filename=Grosser_Deckel_stralar.gcode"
        ]
    );
    let text = String::from_utf8_lossy(&f.file);
    assert!(text.contains("name=\"root\"\r\n\r\ngcodes\r\n"));
    assert!(text.contains("filename=\"Grosser_Deckel_stralar.gcode\""));
    assert!(text.contains("; thumbnail begin 16x16"));
    assert!(text.contains("; thumbnail end\nPRINT_START BED=60\nG1 X1\n\r\n--"));
    // Hochladen allein darf nie starten
    assert!(!text.contains("name=\"print\""));
}

#[test]
fn nothing_starts_on_the_wrong_or_busy_printer() {
    type Change = fn(&mut Fake);
    let before: [Change; 4] = [
        |f| f.nozzle = 0.8,
        |f| f.high = 250.0,
        |f| f.state = "printing",
        |f| f.klippy = "shutdown",
    ];
    for change in before {
        let (f, address) = fake();
        change(&mut f.lock().unwrap());
        let l = link(&address);
        assert!(matches!(send(&l), Stage::Failed(_)));
        assert!(f.lock().unwrap().posts.is_empty());
    }
    // Erst während des Sendens: Jemand startet in Mainsail oder hat die Düse gewechselt
    let (f, address) = fake();
    let l = link(&address);
    f.lock().unwrap().after_upload = Some("printing");
    assert_eq!(
        send(&l),
        Stage::Failed("Der Drucker ist beschäftigt".into())
    );
    assert_eq!(starts(&f), 0);
    let (f, address) = fake();
    let l = link(&address);
    f.lock().unwrap().nozzle = 0.8;
    assert!(matches!(send(&l), Stage::Failed(_)));
    assert_eq!(starts(&f), 0);
}

#[test]
fn orders_fit_the_state_and_get_an_answer() {
    let (f, address) = fake();
    let l = link(&address);
    assert_eq!(l.control(Control::Pause), None);
    f.lock().unwrap().state = "printing";
    f.lock().unwrap().took = 5.0;
    wait(|| l.view().status.filter(|s| s.activity == Activity::Printing));
    let number = l.control(Control::Pause).unwrap();
    let got = wait(|| l.view().answer);
    assert_eq!(got, (number, Answer::Taken));
    wait(|| l.view().status.filter(|s| s.activity == Activity::Paused));
    l.control(Control::Stop).unwrap();
    wait(|| l.view().status.filter(|s| s.activity == Activity::Failed));
    let posts = &f.lock().unwrap().posts;
    assert_eq!(*posts, ["/printer/print/pause", "/printer/print/cancel"]);
}

#[test]
fn others_are_not_mistaken_for_klipper() {
    for (code, want) in [(401, "Anmeldung"), (404, "kein Klipper")] {
        let (f, address) = fake();
        f.lock().unwrap().code = Some(code);
        let l = Link::klipper(&address, SHAPE, || ());
        let why = wait(|| match l.view().phase {
            Phase::Refused(why) => Some(why),
            _ => None,
        });
        assert!(why.contains(want), "{why}");
    }
}
