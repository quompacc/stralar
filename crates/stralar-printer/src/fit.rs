//! Vergleicht den verbundenen Drucker mit dem, für den gerechnet wurde.
//!
//! Ein Druck für ein anderes Modell hat schon einmal einen Druckkopf zerstört. Was der
//! Drucker nicht eindeutig sagt, gilt deshalb als unpassend.

use crate::link::{Phase, View};

#[derive(Debug, Clone, PartialEq)]
pub enum Misfit {
    NotConnected,
    /// Modell des verbundenen Druckers, falls bekannt.
    Model(Option<&'static str>),
    /// Eingestellte Düsen, leer ist unbekannt.
    Nozzle(Vec<f32>),
}

/// Alles, was dagegen spricht. Leer heißt: Der Druck passt zu diesem Drucker.
pub fn misfits(view: &View, model: &str, nozzle: f32) -> Vec<Misfit> {
    let (Phase::Online, Some(id), Some(status)) = (&view.phase, &view.identity, &view.status)
    else {
        return vec![Misfit::NotConnected];
    };
    let mut out = Vec::new();
    if id.model != Some(model) {
        out.push(Misfit::Model(id.model));
    }
    let same = |n: &f32| (n - nozzle).abs() < 0.01;
    if status.nozzles.is_empty() || !status.nozzles.iter().all(same) {
        out.push(Misfit::Nozzle(status.nozzles.clone()));
    }
    out
}

/// Ob der Weg zum Senden für dieses Modell bekannt ist. Andere suchen die Datei anderswo.
pub fn can_send(model: &str) -> bool {
    ["X1", "X1 Carbon", "X1E"].contains(&model)
}
