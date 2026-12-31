//! Hält die Verbindung zu einem Drucker und sammelt, was er meldet.

use crate::cert::{Identity, Pin};
use crate::http::Host;
use crate::klipper::Shape;
use crate::mqtt::{self, Packet};
use crate::status::{Status, merge, read};
use crate::tls::{Refusal, Stream, TICK, connect, place};
use serde_json::{Map, Value};
use std::io::{ErrorKind, Read, Write};
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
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
    /// Nummer des letzten Auftrags und was aus ihm wurde.
    pub answer: Option<(String, Answer)>,
}

/// Was aus einem Auftrag wurde.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Answer {
    Taken,
    /// Abgelehnt, mit dem Grund, den der Drucker nennt.
    Denied(String),
    /// Ging nie hinaus.
    Unsent,
}

/// Eine Nummer für einen Auftrag. Fremde Programme zählen anders, sie kommt also nur einmal vor.
pub(crate) fn number() -> String {
    let since = std::time::SystemTime::UNIX_EPOCH.elapsed();
    since.map_or(1, |d| d.as_micros()).to_string()
}

/// Die Bitte um den ganzen Zustand. Sonst gehen nur Aufträge aus der Ablage hinaus.
const ASK: &str =
    r#"{"pushing":{"sequence_id":"0","command":"pushall","version":1,"push_target":1}}"#;
/// So lange darf es still sein, bevor die Verbindung als tot gilt, in Sekunden.
const SILENCE: u16 = 30;
/// Hier meldet der Drucker seinen Zustand.
const PORT: u16 = 8883;
const PAUSE: Duration = Duration::from_secs(5);

pub(crate) struct Shared {
    view: Mutex<View>,
    /// Ein Auftrag, der noch nicht hinausgegangen ist, hinter seiner Nummer.
    outbox: Mutex<Option<(String, String)>>,
    stop: AtomicBool,
    /// Adresse und Bauart, wenn der Drucker mit Klipper läuft.
    pub klipper: Option<(Host, Shape)>,
    tell: Box<dyn Fn() + Send + Sync>,
}

impl Shared {
    pub fn change(&self, f: impl FnOnce(&mut View)) {
        f(&mut self.view.lock().unwrap_or_else(PoisonError::into_inner));
        self.tell_all();
    }

    fn tell_all(&self) {
        if !self.stopped() {
            (self.tell)();
        }
    }

    pub fn view(&self) -> View {
        let view = self.view.lock();
        view.unwrap_or_else(PoisonError::into_inner).clone()
    }

    pub fn outbox(&self) -> MutexGuard<'_, Option<(String, String)>> {
        self.outbox.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub fn stopped(&self) -> bool {
        self.stop.load(Relaxed)
    }
}

/// Eine offene Verbindung. Fallen lassen trennt sie.
pub struct Link(pub(crate) Arc<Shared>);

impl Link {
    /// Verbindet im Hintergrund. `tell` meldet jede Änderung.
    pub fn open(mut login: Login, tell: impl Fn() + Send + Sync + 'static) -> Self {
        Self::begin(None, tell, move |shared| talk(shared, &mut login))
    }

    /// Hält im Hintergrund, was `talk` aufbaut.
    pub(crate) fn begin(
        klipper: Option<(Host, Shape)>,
        tell: impl Fn() + Send + Sync + 'static,
        talk: impl FnMut(&Arc<Shared>) -> End + Send + 'static,
    ) -> Self {
        let shared = Arc::new(Shared {
            view: Mutex::new(View {
                phase: Phase::Connecting,
                ..View::default()
            }),
            outbox: Mutex::new(None),
            stop: AtomicBool::new(false),
            klipper,
            tell: Box::new(tell),
        });
        let mine = shared.clone();
        std::thread::spawn(move || keep(&mine, talk));
        Self(shared)
    }

    pub fn view(&self) -> View {
        self.0.view()
    }
}

impl Drop for Link {
    fn drop(&mut self) {
        self.0.stop.store(true, Relaxed);
    }
}

pub(crate) enum End {
    Refused(&'static str),
    /// Einen Versuch später noch einmal wert.
    Lost,
}

fn keep(shared: &Arc<Shared>, mut talk: impl FnMut(&Arc<Shared>) -> End) {
    while !shared.stopped() {
        let end = talk(shared);
        // Nach einer Pause kann am Drucker alles anders sein, ein alter Auftrag gilt nicht mehr
        let unsent = shared.outbox().take();
        // Alte Werte könnten für den falschen Zustand gehalten werden
        shared.change(|v| {
            v.status = None;
            if let Some((number, _)) = unsent {
                v.answer = Some((number, Answer::Unsent));
            }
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
    let mut online = false;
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
        if online && let Some((_, order)) = shared.outbox().take() {
            let topic = format!("device/{}/request", id.serial);
            if send(&mut stream, &mqtt::publish_surely(&topic, &order)).is_err() {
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
                    online = true;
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

/// Merkt sich, was der Drucker zu einem Auftrag sagt.
fn reply(shared: &Shared, order: &Map<String, Value>) {
    let text = |key: &str| {
        let value = order.get(key).and_then(Value::as_str);
        value.unwrap_or("").to_owned()
    };
    let result = match text("result").to_lowercase().as_str() {
        "" => return,
        "success" => Answer::Taken,
        _ => Answer::Denied(text("reason")),
    };
    shared.change(|v| v.answer = Some((text("sequence_id"), result)));
}

/// Wertet eine Meldung aus. Unverständliches wird übergangen.
fn hear(shared: &Shared, known: &mut Map<String, Value>, message: &[u8]) {
    let Ok(Value::Object(mut all)) = serde_json::from_slice(message) else {
        return;
    };
    if let Some(Value::Object(system)) = all.get("system")
        && system.get("command").and_then(Value::as_str) == Some(crate::control::LIGHT)
    {
        reply(shared, system);
    }
    let Some(Value::Object(print)) = all.remove("print") else {
        return;
    };
    // Der Drucker wiederholt Aufträge samt Ergebnis. Das ist kein Zustand
    let command = print.get("command").and_then(Value::as_str);
    if command.is_some_and(crate::control::is_order) {
        return reply(shared, &print);
    }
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
