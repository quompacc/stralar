//! Prüft die Verbindung an einem nachgestellten Drucker auf dem eigenen Rechner.

mod fake;

use fake::{CODE, Line, Papers, X1C, config, door, papers};
use std::io::{Read, Write};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use stralar_printer::*;

struct Fake {
    address: String,
    /// Alles, was entschlüsselt ankam.
    heard: Arc<Mutex<Vec<u8>>>,
}

/// Antwortet wie ein Drucker und schickt `reports`, sobald danach gefragt wird.
fn fake(papers: Papers, new: bool, reports: Vec<String>) -> Fake {
    let heard = Arc::new(Mutex::new(Vec::new()));
    let log = heard.clone();
    let address = door(config(papers, new), move |line| serve(line, &log, &reports));
    Fake { address, heard }
}

fn serve(mut s: Line, log: &Mutex<Vec<u8>>, reports: &[String]) -> std::io::Result<()> {
    let has = |all: &[u8], what: &str| all.windows(what.len()).any(|w| w == what.as_bytes());
    let (mut mine, mut piece) = (Vec::new(), [0; 4096]);
    let (mut met, mut told) = (false, false);
    loop {
        let n = s.read(&mut piece)?;
        if n == 0 {
            return Ok(());
        }
        mine.extend(&piece[..n]);
        log.lock().unwrap().extend(&piece[..n]);
        if !met && has(&mine, "bblp") {
            met = true;
            let good = has(&mine, CODE);
            s.write_all(&[0x20, 2, 0, if good { 0 } else { 5 }])?;
        }
        if !told && has(&mine, "pushall") {
            told = true;
            for r in reports {
                let topic = b"device/x/report";
                let long = 2 + topic.len() + r.len();
                let mut m = vec![0x30, long as u8 | 0x80, (long >> 7) as u8, 0, 15];
                m.extend(topic);
                m.extend(r.as_bytes());
                s.write_all(&m)?;
            }
        }
        s.flush()?;
    }
}

fn login(f: &Fake, code: &str, known: Option<Pin>) -> Login {
    Login {
        address: f.address.clone(),
        code: code.into(),
        known,
    }
}

fn until(link: &Link, done: impl Fn(&View) -> bool) -> View {
    let since = Instant::now();
    loop {
        let v = link.view();
        if done(&v) {
            return v;
        }
        assert!(since.elapsed() < Duration::from_secs(10), "{v:?}");
        std::thread::sleep(Duration::from_millis(5));
    }
}

fn reports() -> Vec<String> {
    let first =
        r#"{"print":{"gcode_state":"IDLE","nozzle_diameter":"0.4","bed_temper":21.5,"pad":"PAD"}}"#;
    vec![
        first.replace("PAD", &"x".repeat(300)),
        format!(
            r#"{{"print":{{"bed_temper":22,"pad":"{}"}}}}"#,
            "x".repeat(200)
        ),
        // Unverständliches darf nicht stören
        " ".repeat(200),
    ]
}

#[test]
fn a_printer_is_recognised_and_only_ever_asked() {
    for new in [false, true] {
        let f = fake(papers(X1C), new, reports());
        let link = Link::open(login(&f, CODE, None), || ());
        let bed = |v: &View| v.status.as_ref().and_then(|s| s.bed);
        let v = until(&link, |v| bed(v) == Some((22.0, 0.0)));
        assert_eq!(v.phase, Phase::Online);
        assert_eq!(v.identity.as_ref().unwrap().model, Some("X1 Carbon"));
        assert_eq!(misfits(&v, "X1 Carbon", 0.4), []);
        assert_eq!(misfits(&v, "X1 Carbon", 0.6), [Misfit::Nozzle(vec![0.4])]);
        assert_eq!(misfits(&v, "A1", 0.4), [Misfit::Model(Some("X1 Carbon"))]);
        // Sonst ging nichts an den Drucker, vor allem kein Befehl
        let heard = String::from_utf8_lossy(&f.heard.lock().unwrap()).into_owned();
        assert_eq!(heard.matches("\"command\"").count(), 1);
        assert!(heard.contains(r#""command":"pushall""#));
    }
}

#[test]
fn a_wrong_code_ends_the_attempts() {
    let f = fake(papers(X1C), true, reports());
    let link = Link::open(login(&f, "falsch", None), || ());
    let v = until(&link, |v| matches!(v.phase, Phase::Refused(_)));
    assert_eq!(v.phase, Phase::Refused("Der Zugangscode stimmt nicht"));
    assert_eq!(misfits(&v, "X1 Carbon", 0.4), [Misfit::NotConnected]);
}

#[test]
fn another_printer_never_learns_the_code() {
    let first = fake(papers(X1C), true, reports());
    let link = Link::open(login(&first, CODE, None), || ());
    let pin = until(&link, |v| v.identity.is_some()).identity.unwrap().pin;
    // Gleiche Seriennummer, anderer Schlüssel
    let other = fake(papers(X1C), false, reports());
    // Der richtige Ausweis, aber ohne den Schlüssel dazu
    let (real, theft) = (papers(X1C), papers(X1C));
    let thief = fake((real.0, theft.1), true, reports());
    let stranger = fake(papers("router.local"), true, reports());
    for (f, known) in [(&other, Some(pin)), (&thief, None), (&stranger, None)] {
        let link = Link::open(login(f, CODE, known), || ());
        until(&link, |v| matches!(v.phase, Phase::Refused(_)));
        assert!(f.heard.lock().unwrap().is_empty(), "{:?}", link.view());
    }
    // Und der bekannte wird weiter erkannt
    let link = Link::open(login(&first, CODE, Some(pin)), || ());
    drop(until(&link, |v| v.status.is_some()));
}
