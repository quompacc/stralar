//! Prüft den Weg des Kamerabilds an einer nachgestellten Kamera.

mod fake;

use fake::{CODE, Line, X1C, config, door, papers};
use std::io::{Read, Write};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use stralar_printer::*;

/// Fünf rote Bilder.
const VIDEO: &[u8] = include_bytes!("fake/rot.h264");

/// Verpackt jeden Abschnitt des Videos in kleine Stücke, wie es die Kamera tut.
fn packets() -> Vec<Vec<u8>> {
    let mut out = Vec::new();
    let mut send = |last: bool, body: &[u8]| {
        let mut p = vec![0x80, 96 | if last { 0x80 } else { 0 }];
        p.extend([0; 10]);
        p.extend(body);
        let long = (p.len() as u16).to_be_bytes();
        out.push([&[b'$', 0], &long[..], &p].concat());
    };
    let starts: Vec<usize> = (0..VIDEO.len() - 3)
        .filter(|i| VIDEO[*i..].starts_with(&[0, 0, 1]))
        .collect();
    for (n, from) in starts.iter().enumerate() {
        let end = starts.get(n + 1).copied().unwrap_or(VIDEO.len());
        let mut s = &VIDEO[from + 3..end];
        while s.last() == Some(&0) {
            s = &s[..s.len() - 1];
        }
        // Parameter gehören zum Bild dahinter
        let shows = matches!(s[0] & 31, 1 | 5);
        if s.len() < 12 {
            send(shows, s);
            continue;
        }
        let count = s[1..].chunks(10).count();
        for (k, piece) in s[1..].chunks(10).enumerate() {
            let mut mark = s[0] & 31;
            mark |= if k == 0 { 0x80 } else { 0 };
            mark |= if k + 1 == count { 0x40 } else { 0 };
            let head = [s[0] & 0xe0 | 28, mark];
            send(shows && k + 1 == count, &[&head, piece].concat());
        }
    }
    out
}

fn serve(mut line: Line, log: &Mutex<String>, on: bool) -> std::io::Result<()> {
    let (mut mine, mut piece) = (String::new(), [0; 2048]);
    loop {
        let n = line.read(&mut piece)?;
        if n == 0 {
            return Ok(());
        }
        mine += &String::from_utf8_lossy(&piece[..n]);
        // Wer den Zustand wissen will, wird nur begrüßt: So lernt der Test den Ausweis
        if mine.starts_with('\x10') {
            mine.clear();
            line.write_all(&[0x20, 2, 0, 0])?;
            line.flush()?;
            continue;
        }
        while let Some(end) = mine.find("\r\n\r\n") {
            let ask: String = mine.drain(..end + 4).collect();
            log.lock().unwrap().push_str(&ask);
            let answer = match ask.split(' ').next().unwrap() {
                _ if !on => "RTSP/1.0 404 Not Found\r\n\r\n",
                "DESCRIBE" if !ask.contains("Digest") => {
                    "RTSP/1.0 401 Unauthorized\r\nWWW-Authenticate: Digest realm=\"r\", nonce=\"n\"\r\n\r\n"
                }
                "DESCRIBE" => {
                    "RTSP/1.0 200 OK\r\nContent-Length: 38\r\n\r\nm=video 0 RTP/AVP 96\r\na=control:track1"
                }
                "SETUP" => "RTSP/1.0 200 OK\r\nSession: 77;timeout=1\r\n\r\n",
                _ => "RTSP/1.0 200 OK\r\n\r\n",
            };
            line.write_all(answer.as_bytes())?;
            if ask.starts_with("PLAY") {
                for p in packets() {
                    line.write_all(&p)?;
                }
            }
            line.flush()?;
        }
    }
}

fn setup(on: bool) -> (String, Pin, Arc<Mutex<String>>) {
    let log = Arc::new(Mutex::new(String::new()));
    let own = log.clone();
    let address = door(config(papers(X1C), true), move |line| serve(line, &own, on));
    let link = Link::open(
        Login {
            address: address.clone(),
            code: CODE.into(),
            known: None,
        },
        || (),
    );
    let pin = wait(|| Some(link.view().identity?.pin));
    (address, pin, log)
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

#[test]
fn the_picture_arrives_and_stops_when_nobody_looks() {
    let (address, pin, log) = setup(true);
    let camera = Camera::open(&address, CODE, pin, || ());
    let p = wait(|| camera.look().1);
    assert_eq!((p.width, p.height), (64, 48));
    let middle = &p.pixels[(24 * 64 + 32) * 4..][..4];
    for (is, want) in middle.iter().zip([0xe0, 0x40, 0x20, 255]) {
        assert!(is.abs_diff(want) < 6, "{middle:?}");
    }
    assert_eq!(camera.look().0, Sight::Live);
    // Die Kamera gibt eine Sekunde Frist. Also kommen Lebenszeichen, auch ohne neue Bilder
    let since = Instant::now();
    wait(|| (log.lock().unwrap().matches("GET_PARAMETER").count() > 1).then_some(()));
    assert!(since.elapsed() < Duration::from_secs(3));
    drop(camera);
    // Es verabschiedet sich, der Code steht nirgends im Klartext
    wait(|| log.lock().unwrap().contains("TEARDOWN").then_some(()));
    assert!(!log.lock().unwrap().contains(CODE));
}

#[test]
fn a_closed_or_foreign_camera_shows_nothing() {
    let (address, pin, _) = setup(false);
    let camera = Camera::open(&address, CODE, pin, || ());
    wait(|| (camera.look().0 == Sight::Off).then_some(()));
    let (_, other, _) = setup(true);
    let (address, _, log) = setup(true);
    let camera = Camera::open(&address, CODE, other, || ());
    wait(|| (camera.look().0 == Sight::Off).then_some(()));
    assert!(log.lock().unwrap().is_empty());
}
