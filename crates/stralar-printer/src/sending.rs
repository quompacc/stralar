//! Schickt einen Druck: packen, hochladen, noch einmal prüfen, starten.
//!
//! Hier beginnt sich etwas zu bewegen. Deshalb geht der Startbefehl nur hinaus, wenn Modell,
//! Düse und Zustand in genau diesem Augenblick stimmen, und nie ein zweites Mal.

use crate::cert::Pin;
use crate::fit::{can_send, misfits};
use crate::ftp::{PORT, Trouble, upload};
use crate::link::{Answer, Link, Shared, View, number};
use crate::parcel::Parcel;
use crate::status::Activity;
use crate::tls::place;
use serde_json::json;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

/// Nummer der Außenspule. Sie druckt nur allein, die Materialeinheit bleibt dann aus.
const OUTSIDE: u16 = 254;
const PATIENCE: Duration = Duration::from_secs(20);
const UNSENT: &str = "Die Verbindung ist abgerissen, es wurde nichts gestartet";

pub struct Order {
    pub parcel: Parcel,
    /// Fach für jeden Platz der Datei, `None` für unbenutzte.
    pub trays: Vec<Option<u16>>,
    /// Druckplatte vorher vermessen.
    pub level: bool,
    /// Materialfluss vorher einmessen.
    pub flow: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Stage {
    /// Fortschritt in Prozent.
    Uploading(u8),
    Starting,
    Started,
    Failed(String),
}

pub(crate) struct Job {
    stage: Mutex<Stage>,
    stop: AtomicBool,
    tell: Box<dyn Fn() + Send + Sync>,
}

impl Job {
    pub fn stopped(&self) -> bool {
        self.stop.load(Relaxed)
    }

    pub fn set(&self, stage: Stage) {
        let mut now = self.stage.lock().unwrap_or_else(PoisonError::into_inner);
        if *now != stage {
            *now = stage;
            drop(now);
            (self.tell)();
        }
    }
}

/// Ein laufender Auftrag. Fallen lassen bricht das Hochladen ab. Was schon druckt, druckt weiter.
pub struct Sending(Arc<Job>);

impl Sending {
    /// Beginnt im Hintergrund. Hochgeladen wird zu `address`, gestartet über `link`.
    pub fn open(
        link: &Link,
        address: &str,
        code: &str,
        known: Pin,
        order: Order,
        tell: impl Fn() + Send + Sync + 'static,
    ) -> Self {
        let shared = link.0.clone();
        let (address, code) = (address.to_owned(), code.to_owned());
        Self::begin(tell, move |job| {
            send(job, &shared, (&address, &code, known), &order)
        })
    }

    /// Dasselbe für einen Drucker mit Klipper. `None`, wenn `link` zu einem anderen führt.
    pub fn klipper(
        link: &Link,
        parcel: Parcel,
        tell: impl Fn() + Send + Sync + 'static,
    ) -> Option<Self> {
        let shared = link.0.clone();
        let (host, shape) = shared.klipper.clone()?;
        Some(Self::begin(tell, move |job| {
            crate::klipper::send(job, &shared, (&host, &shape), &parcel)
        }))
    }

    fn begin(
        tell: impl Fn() + Send + Sync + 'static,
        work: impl FnOnce(&Job) -> Result<(), String> + Send + 'static,
    ) -> Self {
        let job = Arc::new(Job {
            stage: Mutex::new(Stage::Uploading(0)),
            stop: AtomicBool::new(false),
            tell: Box::new(tell),
        });
        let mine = job.clone();
        std::thread::spawn(move || {
            let end = work(&mine);
            mine.set(end.map_or_else(Stage::Failed, |()| Stage::Started));
        });
        Self(job)
    }

    pub fn stage(&self) -> Stage {
        let stage = self.0.stage.lock();
        stage.unwrap_or_else(PoisonError::into_inner).clone()
    }
}

impl Drop for Sending {
    fn drop(&mut self) {
        self.0.stop.store(true, Relaxed);
    }
}

fn send(
    job: &Job,
    shared: &Shared,
    (address, code, known): (&str, &str, Pin),
    order: &Order,
) -> Result<(), String> {
    ready(&shared.view(), order)?;
    let file = order
        .parcel
        .pack()
        .ok_or("Das Paket ließ sich nicht packen")?;
    let name = file_name(&order.parcel.name, "gcode.3mf");
    let (host, port) = place(address);
    let each = |sent: usize| {
        job.set(Stage::Uploading((sent * 100 / file.len().max(1)) as u8));
        !job.stop.load(Relaxed)
    };
    let to = (host, port.unwrap_or(PORT));
    upload(to, code, known, &name, &file, &each).map_err(|t| match t {
        Trouble::Unreachable => "Der Drucker nimmt keine Dateien an",
        Trouble::Refused => "Der Drucker hat die Anmeldung abgelehnt",
        Trouble::Card => "Die Speicherkarte im Drucker nimmt die Datei nicht an",
        Trouble::Lost => "Die Verbindung ist beim Senden abgerissen",
        Trouble::Stopped => "Abgebrochen",
    })?;
    job.set(Stage::Starting);
    start(job, shared, order, &name)
}

/// Was in diesem Augenblick gegen den Start spricht.
fn ready(view: &View, order: &Order) -> Result<(), String> {
    let p = &order.parcel;
    let status = view.status.as_ref();
    let Some(status) = status.filter(|_| misfits(view, &p.model, p.nozzle).is_empty()) else {
        return Err("Der Druck passt nicht zum verbundenen Drucker".into());
    };
    if !can_send(&p.model) {
        return Err(format!("Senden an {} geht noch nicht", p.model));
    }
    if status.locked {
        return Err("Am Drucker ist der Entwicklermodus aus".into());
    }
    if status.card == Some(false) {
        return Err("Im Drucker steckt keine Speicherkarte".into());
    }
    if !status.is_free() {
        return Err("Der Drucker ist beschäftigt".into());
    }
    let used: Vec<u16> = order.trays.iter().flatten().copied().collect();
    for s in &p.spools {
        let number = order.trays.get(s.slot).copied().flatten();
        let tray = status.trays.iter().find(|t| Some(t.number) == number);
        if tray.is_none_or(|t| t.empty) {
            return Err("Ein benötigtes Fach ist leer".into());
        }
    }
    if used.is_empty() || used.contains(&OUTSIDE) && used.iter().any(|n| *n != OUTSIDE) {
        return Err("Außenspule und Materialfächer gehen nicht zusammen".into());
    }
    Ok(())
}

fn start(job: &Job, shared: &Shared, order: &Order, file: &str) -> Result<(), String> {
    let number = number();
    let text = command(order, file, &number);
    // Zwischen Prüfung und Befehl liegt nichts mehr, was dauert
    if job.stop.load(Relaxed) {
        return Err("Abgebrochen".into());
    }
    ready(&shared.view(), order)?;
    *shared.outbox() = Some((number.clone(), text));
    let since = Instant::now();
    while since.elapsed() < PATIENCE {
        std::thread::sleep(Duration::from_millis(50));
        let v = shared.view();
        if let Some((n, result)) = &v.answer
            && *n == number
        {
            return match result {
                Answer::Taken => Ok(()),
                Answer::Denied(why) if why.is_empty() => {
                    Err("Der Drucker hat den Auftrag abgelehnt".into())
                }
                Answer::Denied(why) => Err(format!("Der Drucker hat abgelehnt: {why}")),
                Answer::Unsent => Err(UNSENT.into()),
            };
        }
        let busy = |a| matches!(a, Activity::Preparing | Activity::Printing);
        let ours = |j: &Option<String>| j.as_ref() == Some(&order.parcel.name);
        if v.status.is_some_and(|s| busy(s.activity) && ours(&s.job)) {
            return Ok(());
        }
    }
    // Liegt er noch da, ging er sicher nicht hinaus
    if shared.outbox().take().is_some() {
        return Err(UNSENT.into());
    }
    Err("Der Drucker antwortet nicht. Bitte am Display nachsehen, ob er druckt".into())
}

fn command(order: &Order, file: &str, number: &str) -> String {
    let outside = order.trays.iter().flatten().any(|n| *n == OUTSIDE);
    // Je Platz der Datei ein Eintrag, −1 heißt unbenutzt
    let trays = |n: &Option<u16>| n.map_or(-1, i32::from);
    let mapping: Vec<i32> = order.trays.iter().map(trays).collect();
    json!({ "print": {
        "sequence_id": number,
        "command": "project_file",
        "param": "Metadata/plate_1.gcode",
        "url": format!("file:///mnt/sdcard/model/{file}"),
        "subtask_name": order.parcel.name,
        "file": "", "md5": "",
        "project_id": "0", "profile_id": "0", "task_id": "0", "subtask_id": "0",
        "bed_type": "auto",
        "bed_levelling": order.level,
        "flow_cali": order.flow,
        "vibration_cali": false,
        "layer_inspect": true,
        "timelapse": false,
        "use_ams": !outside,
        "ams_mapping": if outside { Vec::new() } else { mapping },
    } })
    .to_string()
}

/// Nur Zeichen, die überall gehen. Die Endung hält fremde Dateien gleichen Namens heil.
pub(crate) fn file_name(name: &str, ending: &str) -> String {
    let mut out = String::new();
    for c in name.chars() {
        match c {
            'ä' => out += "ae",
            'ö' => out += "oe",
            'ü' => out += "ue",
            'Ä' => out += "Ae",
            'Ö' => out += "Oe",
            'Ü' => out += "Ue",
            'ß' => out += "ss",
            c if c.is_ascii_alphanumeric() || c == '-' => out.push(c),
            _ => out.push('_'),
        }
    }
    out.truncate(60);
    format!("{out}_stralar.{ending}")
}

#[cfg(test)]
mod tests {
    use super::file_name;

    #[test]
    fn names_are_harmless() {
        assert_eq!(file_name("Große Tür", "gcode"), "Grosse_Tuer_stralar.gcode");
        assert_eq!(
            file_name("../a\r\nDELE b", "gcode.3mf"),
            "___a__DELE_b_stralar.gcode.3mf"
        );
    }
}
