//! Drucker mit Klipper: Zustand lesen, eingreifen und Drucke senden, über Moonraker. Das ist
//! derselbe Dienst, aus dem auch Mainsail seine Anzeige bezieht.

use crate::cert::Identity;
use crate::control::Control;
use crate::cover::with_cover;
use crate::fit::misfits;
use crate::http::{Fault, Host};
use crate::link::{Answer, End, Link, Phase, Shared, View};
use crate::parcel::Parcel;
use crate::sending::{Job, Stage, file_name};
use crate::status::{Activity, Status};
use serde_json::Value;
use std::sync::Arc;
use std::time::{Duration, Instant};

/// Woran der Drucker zu erkennen ist. Eine Seriennummer hat er nicht, also muss sein Bauraum
/// stimmen, und die Abläufe, die Stralar aufruft, müssen da sein.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Shape {
    pub model: &'static str,
    /// Größte Wege von X, Y und Z.
    pub most: [f32; 3],
}

const MACROS: [&str; 2] = ["gcode_macro print_start", "gcode_macro print_end"];
const NOW: &str = "/printer/objects/query?webhooks&print_stats&display_status\
                   &extruder=temperature,target&heater_bed=temperature,target";
const CONFIG: &str = "/printer/objects/query?configfile=settings";
/// So oft wird nachgesehen.
const BEAT: Duration = Duration::from_secs(2);
/// Ein Abbruch wird erst angenommen, wenn der laufende Schritt fertig ist, etwa das Heizen.
const LONG: Duration = Duration::from_secs(900);
/// Nach dem Hochladen liest Moonraker erst die ganze Datei.
const READING: Duration = Duration::from_secs(180);

/// Was in der Konfiguration des Druckers steht.
struct Config {
    fits: bool,
    nozzle: Option<f32>,
}

fn config(host: &Host, shape: &Shape) -> Result<Config, Fault> {
    let all = host.get(CONFIG)?;
    let set = &all["status"]["configfile"]["settings"];
    if !set.is_object() {
        return Err(Fault::Stranger);
    }
    let axes = ["stepper_x", "stepper_y", "stepper_z"];
    let size = axes.iter().zip(shape.most).all(|(axis, want)| {
        let most = set[*axis]["position_max"].as_f64();
        most.is_some_and(|m| (m - f64::from(want)).abs() < 0.5)
    });
    let names = set.as_object().into_iter().flat_map(|o| o.keys());
    let names: Vec<String> = names.map(|k| k.to_lowercase()).collect();
    let macros = MACROS.iter().all(|m| names.iter().any(|n| n == m));
    Ok(Config {
        fits: size && macros,
        nozzle: set["extruder"]["nozzle_diameter"]
            .as_f64()
            .map(|n| n as f32),
    })
}

/// Der Zustand, und ob Klipper läuft.
fn status(host: &Host, nozzle: Option<f32>) -> Result<(Status, bool), Fault> {
    let all = host.get(NOW)?;
    let s = &all["status"];
    let running = s["webhooks"]["state"] == "ready";
    Ok((read(s, nozzle, running), running))
}

fn read(s: &Value, nozzle: Option<f32>, running: bool) -> Status {
    let print = &s["print_stats"];
    let state = print["state"].as_str().unwrap_or("");
    let took = print["print_duration"].as_f64().unwrap_or(0.0);
    let done = s["display_status"]["progress"].as_f64().unwrap_or(0.0);
    let activity = match state {
        // Steht Klipper still, geht gar nichts
        _ if !running => Activity::Unknown,
        "standby" => Activity::Idle,
        // Bis das erste Filament läuft, heizt und misst er
        "printing" if took <= 0.0 => Activity::Preparing,
        "printing" => Activity::Printing,
        "paused" => Activity::Paused,
        "complete" => Activity::Finished,
        "cancelled" | "error" => Activity::Failed,
        _ => Activity::Unknown,
    };
    let heat = |name: &str| {
        let now = s[name]["temperature"].as_f64()?;
        Some((now, s[name]["target"].as_f64().unwrap_or(0.0)))
    };
    let name = print["filename"].as_str().unwrap_or("");
    let name = name.rsplit('/').next().unwrap_or(name);
    let name = name.strip_suffix(".gcode").unwrap_or(name);
    let name = name.strip_suffix("_stralar").unwrap_or(name);
    let count = |key: &str| print["info"][key].as_u64().map(|n| n as u32);
    let first_line = |v: &Value| {
        let text = v.as_str()?.lines().next()?.trim();
        (!text.is_empty()).then(|| text.to_owned())
    };
    Status {
        activity,
        job: (!name.is_empty()).then(|| name.to_owned()),
        percent: Some((done.clamp(0.0, 1.0) * 100.0) as u8),
        // Der Fortschritt zählt Zeit. Ganz am Anfang wäre die Rechnung zu grob
        minutes_left: (done > 0.03 && done <= 1.0 && took > 0.0)
            .then(|| (took / done * (1.0 - done) / 60.0).ceil() as u32),
        layer: count("current_layer").zip(count("total_layer")),
        nozzle: heat("extruder"),
        bed: heat("heater_bed"),
        nozzles: nozzle.into_iter().collect(),
        trouble: !running || state == "error",
        notice: if running {
            first_line(&print["message"]).filter(|_| state == "error")
        } else {
            first_line(&s["webhooks"]["state_message"])
        },
        ..Status::default()
    }
}

impl Link {
    /// Verbindet mit einem Drucker, auf dem Moonraker läuft.
    pub fn klipper(address: &str, shape: Shape, tell: impl Fn() + Send + Sync + 'static) -> Self {
        let host = Host::new(address);
        Self::begin(Some((host.clone(), shape)), tell, move |shared| {
            talk(shared, &host, &shape)
        })
    }
}

/// Eine Verbindung vom ersten Fragen, bis der Drucker nicht mehr antwortet.
fn talk(shared: &Arc<Shared>, host: &Host, shape: &Shape) -> End {
    let mut known: Option<Config> = None;
    loop {
        if shared.stopped() {
            return End::Lost;
        }
        if known.is_none() {
            let config = match config(host, shape) {
                Ok(c) => c,
                Err(Fault::Denied(401 | 403, _)) => {
                    return End::Refused("Der Drucker verlangt eine Anmeldung");
                }
                Err(Fault::Stranger | Fault::Denied(404 | 405, _)) => {
                    return End::Refused("Unter dieser Adresse antwortet kein Klipper");
                }
                Err(_) => return End::Lost,
            };
            let model = config.fits.then_some(shape.model);
            shared.change(|v| {
                v.phase = Phase::Online;
                v.identity = Some(Identity::named(model));
            });
            known = Some(config);
        }
        let Ok((now, running)) = status(host, known.as_ref().and_then(|c| c.nozzle)) else {
            return End::Lost;
        };
        // Nach einem Neustart von Klipper kann die Konfiguration eine andere sein
        if !running {
            known = None;
        }
        if shared.view().status.as_ref() != Some(&now) {
            shared.change(|v| v.status = Some(now));
        }
        let since = Instant::now();
        while since.elapsed() < BEAT && !shared.stopped() {
            if let Some((number, path)) = shared.outbox().take() {
                obey(shared.clone(), host.clone(), number, path);
            }
            std::thread::sleep(Duration::from_millis(100));
        }
    }
}

/// Schickt einen Befehl. Der Zustand wird währenddessen weiter gelesen.
fn obey(shared: Arc<Shared>, host: Host, number: String, path: String) {
    std::thread::spawn(move || {
        let answer = match host.post(&path, LONG) {
            Ok(_) => Answer::Taken,
            Err(Fault::Denied(_, why)) => Answer::Denied(why),
            // Ob der Drucker ihn noch bekam, zeigt sein Zustand
            Err(Fault::Lost) => return,
            Err(_) => Answer::Unsent,
        };
        shared.change(|v| v.answer = Some((number, answer)));
    });
}

pub(crate) fn path(what: Control) -> &'static str {
    match what {
        Control::Pause => "/printer/print/pause",
        Control::Resume => "/printer/print/resume",
        Control::Stop => "/printer/print/cancel",
    }
}

/// Was in diesem Augenblick gegen den Start spricht.
fn ready(view: &View, p: &Parcel) -> Result<(), String> {
    let status = view.status.as_ref();
    let Some(status) = status.filter(|_| misfits(view, &p.model, p.nozzle).is_empty()) else {
        return Err("Der Druck passt nicht zum verbundenen Drucker".into());
    };
    if status.is_free() {
        Ok(())
    } else {
        Err("Der Drucker ist beschäftigt".into())
    }
}

/// Lädt hoch, fragt den Drucker noch einmal selbst und startet dann. Nie ein zweites Mal.
pub(crate) fn send(
    job: &Job,
    shared: &Shared,
    (host, shape): (&Host, &Shape),
    parcel: &Parcel,
) -> Result<(), String> {
    ready(&shared.view(), parcel)?;
    let file = with_cover(&parcel.gcode, &parcel.picture).into_bytes();
    let name = file_name(&parcel.name, "gcode");
    let each = |sent: usize| {
        job.set(Stage::Uploading((sent * 100 / file.len().max(1)) as u8));
        !job.stopped()
    };
    host.upload(&name, &file, READING, &each)
        .map_err(|f| match f {
            Fault::Unreachable => "Der Drucker ist nicht erreichbar".into(),
            Fault::Lost | Fault::Stranger => "Die Verbindung ist beim Senden abgerissen".into(),
            Fault::Stopped => "Abgebrochen".into(),
            Fault::Denied(_, why) => format!("Der Drucker nimmt die Datei nicht an: {why}"),
        })?;
    job.set(Stage::Starting);
    // Seit dem letzten Blick kann jemand in Mainsail etwas gestartet oder umgebaut haben
    let now = || -> Result<View, Fault> {
        let config = config(host, shape)?;
        let (status, _) = status(host, config.nozzle)?;
        Ok(View {
            phase: Phase::Online,
            identity: Some(Identity::named(config.fits.then_some(shape.model))),
            status: Some(status),
            answer: None,
        })
    };
    let now = now().map_err(|_| "Der Drucker antwortet nicht mehr, es wurde nichts gestartet")?;
    ready(&now, parcel)?;
    if job.stopped() {
        return Err("Abgebrochen".into());
    }
    let start = format!("/printer/print/start?filename={name}");
    match host.post(&start, READING) {
        Ok(_) => Ok(()),
        Err(Fault::Unreachable) => {
            Err("Die Verbindung ist abgerissen, es wurde nichts gestartet".into())
        }
        Err(Fault::Denied(_, why)) => Err(format!("Der Drucker hat abgelehnt: {why}")),
        Err(_) => Err("Der Drucker antwortet nicht. Bitte nachsehen, ob er druckt".into()),
    }
}
