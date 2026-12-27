//! Das Kamerabild, solange jemand hinsieht.

use crate::cert::Pin;
use crate::tls::{TICK, place};
use crate::video::{End, PORT, watch};
use rusty_h264_decoder::Decoder;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

/// Ein fertiges Bild, je Punkt Rot, Grün, Blau und Deckkraft.
#[derive(Debug, PartialEq, Eq)]
pub struct Picture {
    pub width: u32,
    pub height: u32,
    pub pixels: Vec<u8>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Sight {
    Starting,
    Live,
    /// Der Drucker gibt kein Bild heraus.
    Off,
    /// Niemand hat mehr hingesehen.
    Asleep,
}

/// Holt niemand mehr Bilder ab, etwa bei verdecktem Fenster, endet der Strom nach dieser Zeit.
const UNSEEN: Duration = Duration::from_secs(5);
const PAUSE: Duration = Duration::from_secs(3);

struct State {
    sight: Sight,
    picture: Option<Arc<Picture>>,
    seen: Instant,
}

struct Shared {
    state: Mutex<State>,
    stop: AtomicBool,
}

impl Shared {
    fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn unseen(&self) -> bool {
        self.state().seen.elapsed() > UNSEEN
    }
}

/// Ein laufender Abruf. Fallen lassen beendet ihn.
pub struct Camera(Arc<Shared>);

impl Camera {
    /// Beginnt im Hintergrund. `tell` meldet jedes neue Bild und jede Änderung.
    pub fn open(address: &str, code: &str, known: Pin, tell: impl Fn() + Send + 'static) -> Self {
        let shared = Arc::new(Shared {
            state: Mutex::new(State {
                sight: Sight::Starting,
                picture: None,
                seen: Instant::now(),
            }),
            stop: AtomicBool::new(false),
        });
        let (mine, address, code) = (shared.clone(), address.to_owned(), code.to_owned());
        std::thread::spawn(move || keep(&mine, &address, &code, known, &tell));
        Self(shared)
    }

    /// Das neueste Bild. Wer fragt, sieht hin.
    pub fn look(&self) -> (Sight, Option<Arc<Picture>>) {
        let mut s = self.0.state();
        s.seen = Instant::now();
        (s.sight, s.picture.clone())
    }
}

impl Drop for Camera {
    fn drop(&mut self) {
        self.0.stop.store(true, Relaxed);
    }
}

fn keep(shared: &Shared, address: &str, code: &str, known: Pin, tell: &dyn Fn()) {
    let (host, port) = place(address);
    let place = (host, port.unwrap_or(PORT));
    let stopped = || shared.stop.load(Relaxed);
    while !stopped() {
        let mut decoder = Decoder::new();
        let mut each = |packed: Vec<u8>| {
            // Nach einem Fehler geht es mit dem nächsten vollständigen Bild weiter
            if let Ok(Some(f)) = decoder.decode(&packed)
                && let Some(p) = picture([&f.y, &f.u, &f.v], f.width, f.height)
            {
                let mut s = shared.state();
                s.picture = Some(Arc::new(p));
                s.sight = Sight::Live;
                drop(s);
                tell();
            }
            !shared.unseen()
        };
        let end = watch(place, code, known, &stopped, &mut each);
        if stopped() {
            return;
        }
        let mut s = shared.state();
        s.sight = match end {
            End::Stopped => Sight::Asleep,
            End::Off | End::Refused => Sight::Off,
            End::Lost => Sight::Starting,
        };
        s.picture = None;
        let over = s.sight == Sight::Asleep;
        drop(s);
        tell();
        let since = Instant::now();
        // Am Drucker lässt sich das Bild auch später noch einschalten
        while !over && since.elapsed() < PAUSE && !stopped() {
            std::thread::sleep(TICK / 5);
        }
        if over || shared.unseen() {
            shared.state().sight = Sight::Asleep;
            return;
        }
    }
}

/// Rechnet Helligkeit und Farbe in Rot, Grün und Blau um (BT.601, voller Umfang,
/// wie es Abspieler tun, wenn der Strom nichts dazu sagt).
fn picture([y, u, v]: [&[u8]; 3], width: usize, height: usize) -> Option<Picture> {
    let half = width.div_ceil(2);
    let enough = y.len() >= width * height && u.len().min(v.len()) >= half * height.div_ceil(2);
    if !enough || width == 0 {
        return None;
    }
    let mut pixels = Vec::with_capacity(width * height * 4);
    for (row, line) in y.chunks_exact(width).take(height).enumerate() {
        let from = row / 2 * half;
        let colors = u[from..].iter().zip(&v[from..]);
        for (pair, (u, v)) in line.chunks(2).zip(colors) {
            // In 1/65536 gerechnet: Das geht 60 Millionen Mal in der Sekunde
            let (u, v) = (i32::from(*u) - 128, i32::from(*v) - 128);
            let add = [91_881 * v, -22_554 * u - 46_802 * v, 116_130 * u];
            for y in pair {
                let y = i32::from(*y) << 16 | 1 << 15;
                let [r, g, b] = add.map(|a| ((y + a) >> 16).clamp(0, 255) as u8);
                pixels.extend([r, g, b, 255]);
            }
        }
    }
    Some(Picture {
        width: width as u32,
        height: height as u32,
        pixels,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn colours_come_out_right() {
        let p = picture([&[255, 0, 76, 76, 76, 76], &[128, 85], &[128, 255]], 3, 2).unwrap();
        assert_eq!(p.pixels[..8], [255, 255, 255, 255, 0, 0, 0, 255]);
        let [r, g, b, _] = p.pixels[8..12] else {
            panic!()
        };
        assert!(r > 250 && g < 3 && b < 3, "{r} {g} {b}");
        assert_eq!(p.pixels.len(), 24);
        assert_eq!(picture([&[0; 5], &[0; 2], &[0; 2]], 3, 2), None);
    }
}
