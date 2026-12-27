//! Hält die Verbindung zu einem Drucker und sammelt, was er meldet.

use crate::cert::{Identity, Pin};
use crate::mqtt::{self, Packet};
use crate::status::{Status, merge, read};
use crate::tls::{Refusal, Stream, TICK, connect, place};
use serde_json::{Map, Value};
use std::io::{ErrorKind, Read, Write};
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

/// Was zum Verbinden nötig ist.
#[derive(Clone, PartialEq, Eq)]
pub struct Login {
    pub address: String,
    /// Zugangscode, wie ihn der Drucker anzeigt.
    pub code: String,
    /// Der Drucker vom ersten Mal. Ein anderer bekommt den Code nicht.
    pub known: Option<Pin>,
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub enum Phase {
    #[default]
    Offline,
    Connecting,
    Online,
    /// Bricht nicht ab, sondern versucht es weiter.
    Waiting,
    /// Weitere Versuche wären sinnlos.
    Refused(&'static str),
}

/// Was gerade über den Drucker bekannt ist.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct View {
    pub phase: Phase,
    pub identity: Option<Identity>,
    /// Erst da, wenn er sich vollständig gemeldet hat.
    pub status: Option<Status>,
}

/// Die einzige Nachricht, die an den Drucker geht: die Bitte um seinen ganzen Zustand.
const ASK: &str =
    r#"{"pushing":{"sequence_id":"0","command":"pushall","version":1,"push_target":1}}"#;
/// So lange darf es still sein, bevor die Verbindung als tot gilt, in Sekunden.
const SILENCE: u16 = 30;
/// Hier meldet der Drucker seinen Zustand.
const PORT: u16 = 8883;
const PAUSE: Duration = Duration::from_secs(5);

struct Shared {
    view: Mutex<View>,
    stop: AtomicBool,
    tell: Box<dyn Fn() + Send + Sync>,
}

impl Shared {
    fn change(&self, f: impl FnOnce(&mut View)) {
        f(&mut self.view.lock().unwrap_or_else(PoisonError::into_inner));
        self.tell_all();
    }

    fn tell_all(&self) {
        if !self.stopped() {
            (self.tell)();
        }
    }

    fn stopped(&self) -> bool {
        self.stop.load(Relaxed)
    }
}

/// Eine offene Verbindung. Fallen lassen trennt sie.
pub struct Link(Arc<Shared>);

impl Link {
    /// Verbindet im Hintergrund. `tell` meldet jede Änderung.
    pub fn open(login: Login, tell: impl Fn() + Send + Sync + 'static) -> Self {
        let shared = Arc::new(Shared {
            view: Mutex::new(View {
                phase: Phase::Connecting,
                ..View::default()
            }),
            stop: AtomicBool::new(false),
            tell: Box::new(tell),
        });
        let mine = shared.clone();
        std::thread::spawn(move || keep(&mine, login));
        Self(shared)
    }

    pub fn view(&self) -> View {
        let view = self.0.view.lock();
        view.unwrap_or_else(PoisonError::into_inner).clone()
    }
}

impl Drop for Link {
    fn drop(&mut self) {
        self.0.stop.store(true, Relaxed);
    }
}

enum End {
    Refused(&'static str),
    /// Einen Versuch später noch einmal wert.
    Lost,
}

fn keep(shared: &Shared, mut login: Login) {
    while !shared.stopped() {
        let end = talk(shared, &mut login);
        // Alte Werte könnten für den falschen Zustand gehalten werden
        shared.change(|v| {
            v.status = None;
            v.phase = match end {
                End::Refused(why) => Phase::Refused(why),
                End::Lost => Phase::Waiting,
            };
        });
        if matches!(end, End::Refused(_)) {
            return;
        }
        let since = Instant::now();
        while since.elapsed() < PAUSE && !shared.stopped() {
            std::thread::sleep(TICK / 5);
        }
    }
}

/// Eine Verbindung von Anfang bis Ende.
fn talk(shared: &Shared, login: &mut Login) -> End {
    let (host, port) = place(&login.address);
    let (mut stream, id) = match connect(host, port.unwrap_or(PORT), login.known) {
        Ok(c) => c,
        Err(Refusal::Unreachable) => return End::Lost,
        Err(Refusal::Stranger) => {
            return End::Refused("Unter dieser Adresse ist kein Bambu-Drucker");
        }
        Err(Refusal::Other) => {
            return End::Refused("Unter dieser Adresse meldet sich ein anderer Drucker");
        }
    };
    if shared.stopped() {
        return End::Lost;
    }
    // Jeder Teilnehmer braucht einen eigenen Namen, sonst wirft der Drucker den älteren hinaus
    let since = std::time::SystemTime::UNIX_EPOCH.elapsed();
    let name = format!("stralar-{:x}", since.map_or(0, |d| d.as_micros()));
    let hello = mqtt::hello(&name, "bblp", &login.code, SILENCE);
    if send(&mut stream, &hello).is_err() {
        return End::Lost;
    }
    let (mut buffer, mut piece) = (Vec::new(), vec![0; 16 << 10]);
    let (mut heard, mut called) = (Instant::now(), Instant::now());
    let mut known = Map::new();
    let quiet = Duration::from_secs(u64::from(SILENCE));
    loop {
        if shared.stopped() || heard.elapsed() > quiet {
            return End::Lost;
        }
        if called.elapsed() > quiet / 3 {
            called = Instant::now();
            if send(&mut stream, &mqtt::ALIVE).is_err() {
                return End::Lost;
            }
        }
        match stream.read(&mut piece) {
            Ok(0) => return End::Lost,
            Ok(n) => {
                heard = Instant::now();
                buffer.extend(&piece[..n]);
            }
            Err(e) if [ErrorKind::WouldBlock, ErrorKind::TimedOut].contains(&e.kind()) => continue,
            Err(e) if e.kind() == ErrorKind::Interrupted => continue,
            Err(_) => return End::Lost,
        }
        loop {
            match mqtt::take(&mut buffer) {
                Err(()) => return End::Lost,
                Ok(None) => break,
                Ok(Some(Packet::Other)) => {}
                Ok(Some(Packet::Welcome(0))) => {
                    login.known = Some(id.pin);
                    let topic = |end: &str| format!("device/{}/{end}", id.serial);
                    let first = [
                        mqtt::listen(&topic("report")),
                        mqtt::publish(&topic("request"), ASK),
                    ];
                    if send(&mut stream, &first.concat()).is_err() {
                        return End::Lost;
                    }
                    shared.change(|v| {
                        v.phase = Phase::Online;
                        v.identity = Some(id.clone());
                    });
                }
                Ok(Some(Packet::Welcome(4 | 5))) => {
                    return End::Refused("Der Zugangscode stimmt nicht");
                }
                Ok(Some(Packet::Welcome(_))) => return End::Lost,
                Ok(Some(Packet::Message(m))) => hear(shared, &mut known, &m),
            }
        }
    }
}

fn send(stream: &mut Stream, bytes: &[u8]) -> std::io::Result<()> {
    stream.write_all(bytes)?;
    stream.flush()
}

/// Wertet eine Meldung aus. Unverständliches wird übergangen.
fn hear(shared: &Shared, known: &mut Map<String, Value>, message: &[u8]) {
    let Ok(Value::Object(mut all)) = serde_json::from_slice(message) else {
        return;
    };
    let Some(Value::Object(print)) = all.remove("print") else {
        return;
    };
    merge(known, print);
    // Vor der vollständigen Meldung wäre das Bild lückenhaft
    if known.contains_key("gcode_state") {
        let status = read(known);
        let same = |v: &View| v.status.as_ref() == Some(&status);
        if !same(&shared.view.lock().unwrap_or_else(PoisonError::into_inner)) {
            shared.change(|v| v.status = Some(status));
        }
    }
}
