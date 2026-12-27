//! Der kleine Teil von MQTT 3.1.1, den Drucker brauchen: anmelden, zuhören, fragen.

/// Größer ist keine Meldung eines Druckers.
const MOST: usize = 4 << 20;

#[derive(Debug, PartialEq, Eq)]
pub enum Packet {
    /// Antwort auf die Anmeldung, 0 heißt angenommen.
    Welcome(u8),
    Message(Vec<u8>),
    /// Bestätigungen, die niemanden interessieren.
    Other,
}

fn frame(kind: u8, body: &[u8]) -> Vec<u8> {
    let mut out = vec![kind];
    let mut n = body.len();
    loop {
        let more = n > 0x7f;
        out.push((n & 0x7f) as u8 | if more { 0x80 } else { 0 });
        n >>= 7;
        if !more {
            break;
        }
    }
    out.extend(body);
    out
}

fn text(out: &mut Vec<u8>, s: &str) {
    out.extend((s.len() as u16).to_be_bytes());
    out.extend(s.as_bytes());
}

pub fn hello(client: &str, user: &str, password: &str, seconds: u16) -> Vec<u8> {
    let mut b = Vec::new();
    text(&mut b, "MQTT");
    // Fassung 4, frischer Anfang, mit Name und Kennwort
    b.extend([4, 0b1100_0010]);
    b.extend(seconds.to_be_bytes());
    for s in [client, user, password] {
        text(&mut b, s);
    }
    frame(0x10, &b)
}

pub fn listen(topic: &str) -> Vec<u8> {
    let mut b = vec![0, 1];
    text(&mut b, topic);
    b.push(0);
    frame(0x82, &b)
}

pub fn publish(topic: &str, message: &str) -> Vec<u8> {
    let mut b = Vec::new();
    text(&mut b, topic);
    b.extend(message.as_bytes());
    frame(0x30, &b)
}

/// Wie [`publish`], aber der Empfang wird bestätigt. Einen beschäftigten Drucker erreicht nur das.
pub fn publish_surely(topic: &str, message: &str) -> Vec<u8> {
    let mut b = Vec::new();
    text(&mut b, topic);
    // Nummer der Nachricht, je Verbindung gibt es nur eine solche. 1 trägt schon das Zuhören
    b.extend([0, 2]);
    b.extend(message.as_bytes());
    frame(0x32, &b)
}

/// Hält die Verbindung wach.
pub const ALIVE: [u8; 2] = [0xc0, 0];

/// Nimmt eine vollständige Nachricht vom Anfang des Puffers. `Ok(None)` heißt: Es fehlt
/// noch etwas, `Err`: Das ist kein MQTT.
pub fn take(buffer: &mut Vec<u8>) -> Result<Option<Packet>, ()> {
    let (mut long, mut at) = (0usize, 1);
    loop {
        let Some(b) = buffer.get(at) else {
            return Ok(None);
        };
        long |= usize::from(b & 0x7f) << (7 * (at - 1));
        at += 1;
        if b & 0x80 == 0 {
            break;
        }
        if at > 4 {
            return Err(());
        }
    }
    if long > MOST {
        return Err(());
    }
    if buffer.len() < at + long {
        return Ok(None);
    }
    let kind = buffer[0];
    let body = &buffer[at..at + long];
    let packet = match kind >> 4 {
        2 => Packet::Welcome(*body.get(1).ok_or(())?),
        3 => {
            let topic = body.get(..2).ok_or(())?;
            let mut from = 2 + usize::from(u16::from_be_bytes([topic[0], topic[1]]));
            // Mit Bestätigung steht noch eine Nummer davor
            if kind & 0b110 != 0 {
                from += 2;
            }
            Packet::Message(body.get(from..).ok_or(())?.to_vec())
        }
        _ => Packet::Other,
    };
    buffer.drain(..at + long);
    Ok(Some(packet))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn messages_arrive_in_pieces() {
        let long = "x".repeat(20_000);
        let all = [
            vec![0x20, 2, 0, 5],
            publish("a/b", &long),
            vec![0x32, 7, 0, 1, b't', 0, 9, b'h', b'i'],
            vec![0xd0, 0],
        ]
        .concat();
        let (mut buffer, mut got) = (Vec::new(), Vec::new());
        for piece in all.chunks(700) {
            buffer.extend(piece);
            while let Some(p) = take(&mut buffer).unwrap() {
                got.push(p);
            }
        }
        assert!(buffer.is_empty());
        assert_eq!(
            got,
            [
                Packet::Welcome(5),
                Packet::Message(long.into_bytes()),
                Packet::Message(b"hi".to_vec()),
                Packet::Other
            ]
        );
    }

    #[test]
    fn nonsense_is_refused() {
        assert!(take(&mut vec![0x30, 0xff, 0xff, 0xff, 0xff, 1]).is_err());
        assert!(take(&mut vec![0x30, 0xff, 0xff, 0xff, 0x7f]).is_err());
        assert!(take(&mut vec![0x30, 2, 0, 9]).is_err());
        assert!(take(&mut vec![0x20, 0]).is_err());
    }
}
