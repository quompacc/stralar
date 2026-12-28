//! Spricht mit Druckern im eigenen Netz: von Bambu Lab und solchen mit Klipper (`klipper.rs`).
//!
//! Es liest den Zustand und das Kamerabild und kann einen Druck senden (`sending.rs`),
//! anhalten und abbrechen (`control.rs`). Vor dem Start wird geprüft, ob er zum Drucker passt.
//! Andere Befehle gibt es nicht.

mod camera;
mod cert;
mod control;
mod cover;
mod fit;
mod ftp;
mod http;
mod klipper;
mod link;
mod md5;
mod mqtt;
mod parcel;
mod png;
mod rtsp;
mod sending;
mod status;
mod tls;
mod video;
mod zip;

pub use camera::{Camera, Picture, Sight};
pub use cert::{Identity, Pin};
pub use control::Control;
pub use cover::with_cover;
pub use fit::{Misfit, can_send, misfits};
pub use http::Host;
pub use klipper::Shape;
pub use link::{Answer, Link, Login, Phase, View};
pub use parcel::{Parcel, Spool};
pub use sending::{Order, Sending, Stage};
pub use status::{Activity, Status, Tray};
pub use tls::host;
