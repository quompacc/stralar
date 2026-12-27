//! Begleitet eine Rechnung: Sie lässt sich abbrechen und sagt, wie weit sie ist.

/// Zeigt einem Rechenschritt, welcher Abschnitt des Ganzen seiner ist.
#[derive(Clone, Copy)]
pub struct Watch<'a> {
    stop: &'a (dyn Fn() -> bool + Sync),
    tell: &'a (dyn Fn(f64) + Sync),
    from: f64,
    to: f64,
}

impl<'a> Watch<'a> {
    /// `stop` fragt, ob Schluss ist, `tell` bekommt den Fortschritt von 0 bis 1.
    pub fn new(stop: &'a (dyn Fn() -> bool + Sync), tell: &'a (dyn Fn(f64) + Sync)) -> Self {
        Self {
            stop,
            tell,
            from: 0.0,
            to: 1.0,
        }
    }

    /// Für Rechnungen, denen niemand zusieht.
    pub fn idle() -> Watch<'static> {
        Watch::new(&|| false, &|_| ())
    }

    /// Der Abschnitt für einen Teil der Arbeit, `from` und `to` als Anteile von diesem.
    pub fn part(self, from: f64, to: f64) -> Self {
        let all = self.to - self.from;
        Self {
            from: self.from + all * from,
            to: self.from + all * to,
            ..self
        }
    }

    /// Für Nebenrechnungen: abbrechbar, aber ohne Meldung.
    pub fn quiet(self) -> Self {
        Self {
            tell: &|_| (),
            ..self
        }
    }

    pub fn stopped(self) -> bool {
        (self.stop)()
    }

    /// Meldet, welcher Anteil dieses Abschnitts geschafft ist.
    pub fn done(self, share: f64) {
        (self.tell)(self.from + (self.to - self.from) * share);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Mutex;

    #[test]
    fn sections_nest() {
        let seen = Mutex::new(Vec::new());
        let tell = |v: f64| seen.lock().unwrap().push((v * 1000.0).round());
        let w = Watch::new(&|| false, &tell);
        let half = w.part(0.5, 1.0);
        half.part(0.0, 0.5).done(1.0);
        half.quiet().done(0.1);
        crate::parallel(4, half.part(0.5, 1.0), |i| i).unwrap();
        let mut seen = seen.into_inner().unwrap();
        seen.sort_by(f64::total_cmp);
        assert_eq!(seen, [750.0, 813.0, 875.0, 938.0, 1000.0]);
    }
}
