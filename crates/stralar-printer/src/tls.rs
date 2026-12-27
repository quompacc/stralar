//! Baut die verschlüsselte Verbindung auf und stellt sicher, dass der richtige Drucker
//! am anderen Ende ist.

use crate::cert::{Cert, Identity, Pin};
use rustls::client::danger::{HandshakeSignatureValid, ServerCertVerified, ServerCertVerifier};
use rustls::crypto::CryptoProvider;
use rustls::pki_types::{CertificateDer, ServerName, UnixTime};
use rustls::{
    CertificateError, ClientConfig, ClientConnection, DigitallySignedStruct, Error, PeerMisbehaved,
    SignatureScheme, StreamOwned,
};
use std::net::{TcpStream, ToSocketAddrs};
use std::sync::Arc;
use std::time::Duration;

pub type Stream = StreamOwned<ClientConnection, TcpStream>;

const PATIENCE: Duration = Duration::from_secs(6);
/// So lange wartet ein einzelnes Lesen, bevor nach dem Rechten gesehen wird.
pub const TICK: Duration = Duration::from_millis(500);

#[derive(Debug, PartialEq, Eq)]
pub enum Refusal {
    Unreachable,
    /// Kein Drucker von Bambu Lab.
    Stranger,
    /// Ein anderer Drucker als der bekannte.
    Other,
}

/// Prüft statt einer Kette von Ausstellern nur, ob es derselbe Drucker ist wie beim ersten Mal.
#[derive(Debug)]
struct Doorman {
    known: Option<Pin>,
    provider: Arc<CryptoProvider>,
}

impl Doorman {
    /// Beweist, dass der Drucker den Schlüssel zu seinem Ausweis auch besitzt.
    ///
    /// Die eingebaute Prüfung lehnt die Zertifikate älterer Drucker ab, weil sie einem alten
    /// Muster folgen. Gerechnet wird mit denselben Verfahren.
    fn signed(
        &self,
        message: &[u8],
        der: &[u8],
        dss: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, Error> {
        let bad = |e| Err(Error::InvalidCertificate(e));
        let Some(cert) = Cert::read(der) else {
            return bad(CertificateError::BadEncoding);
        };
        let all = &self.provider.signature_verification_algorithms.mapping;
        let ways = all.iter().filter(|m| m.0 == dss.scheme).flat_map(|m| m.1);
        for way in ways {
            let fits = way.public_key_alg_id().as_ref() == cert.method;
            if fits
                && way
                    .verify_signature(cert.key, message, dss.signature())
                    .is_ok()
            {
                return Ok(HandshakeSignatureValid::assertion());
            }
        }
        bad(CertificateError::BadSignature)
    }
}

impl ServerCertVerifier for Doorman {
    fn verify_server_cert(
        &self,
        cert: &CertificateDer<'_>,
        _: &[CertificateDer<'_>],
        _: &ServerName<'_>,
        _: &[u8],
        _: UnixTime,
    ) -> Result<ServerCertVerified, Error> {
        let id = Cert::read(cert).and_then(|c| c.identity());
        let refuse = |e| Err(Error::InvalidCertificate(e));
        match (id, self.known) {
            (None, _) => refuse(CertificateError::BadEncoding),
            (Some(id), Some(known)) if id.pin != known => refuse(CertificateError::UnknownIssuer),
            _ => Ok(ServerCertVerified::assertion()),
        }
    }

    fn verify_tls12_signature(
        &self,
        message: &[u8],
        cert: &CertificateDer<'_>,
        dss: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, Error> {
        self.signed(message, cert, dss)
    }

    fn verify_tls13_signature(
        &self,
        message: &[u8],
        cert: &CertificateDer<'_>,
        dss: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, Error> {
        use SignatureScheme as S;
        // Diese Verfahren sind in der neueren Fassung verboten
        if matches!(
            dss.scheme,
            S::RSA_PKCS1_SHA256 | S::RSA_PKCS1_SHA384 | S::RSA_PKCS1_SHA512
        ) {
            return Err(PeerMisbehaved::SignedHandshakeWithUnadvertisedSigScheme.into());
        }
        self.signed(message, cert, dss)
    }

    fn supported_verify_schemes(&self) -> Vec<SignatureScheme> {
        self.provider
            .signature_verification_algorithms
            .supported_schemes()
    }
}

/// Zerlegt eine Adresse. Ein Anschluss dahinter ist erlaubt, etwa für eine Weiterleitung.
pub fn place(address: &str) -> (&str, Option<u16>) {
    let address = address.trim();
    let split = address.rsplit_once(':');
    // Mehrere Doppelpunkte gehören zu einer IPv6-Adresse
    match split.and_then(|(host, port)| Some((host, port.parse().ok()?))) {
        Some((host, port)) if !host.contains(':') => (host, Some(port)),
        _ => (address, None),
    }
}

/// Die Adresse ohne Anschluss. Die Kamera hat ihren eigenen.
pub fn host(address: &str) -> &str {
    place(address).0
}

/// Der Weg zu einem Drucker. Weitere Verbindungen darüber setzen die erste fort, das
/// verlangt er beim Hochladen.
pub struct Route {
    host: String,
    config: Arc<ClientConfig>,
}

impl Route {
    pub fn new(host: &str, known: Option<Pin>) -> Result<Self, Refusal> {
        #[expect(
            deprecated,
            reason = "ohne Schutz vor Quantenrechnern, den aber auch kein Drucker kennt"
        )]
        let provider = Arc::new(rustls::crypto::ring::default_provider());
        let config = ClientConfig::builder_with_provider(provider.clone())
            .with_safe_default_protocol_versions()
            .map_err(|_| Refusal::Unreachable)?
            .dangerous()
            .with_custom_certificate_verifier(Arc::new(Doorman { known, provider }))
            .with_no_client_auth();
        Ok(Self {
            host: host.to_owned(),
            config: Arc::new(config),
        })
    }

    /// Öffnet die Leitung, noch unverschlüsselt und ohne ein Wort.
    pub fn reach(&self, port: u16) -> Result<TcpStream, Refusal> {
        (self.host.as_str(), port)
            .to_socket_addrs()
            .map_err(|_| Refusal::Unreachable)?
            .take(4)
            .find_map(|a| TcpStream::connect_timeout(&a, PATIENCE).ok())
            .ok_or(Refusal::Unreachable)
    }

    /// Verschlüsselt und prüft den Ausweis. Bis hierhin ist nichts Geheimes hinausgegangen.
    pub fn greet(&self, mut socket: TcpStream) -> Result<(Stream, Identity), Refusal> {
        let name = ServerName::try_from(self.host.clone()).map_err(|_| Refusal::Unreachable)?;
        let timeouts = |s: &TcpStream, read| {
            s.set_read_timeout(Some(read))
                .and_then(|()| s.set_write_timeout(Some(PATIENCE)))
                .map_err(|_| Refusal::Unreachable)
        };
        timeouts(&socket, PATIENCE)?;
        let mut tls =
            ClientConnection::new(self.config.clone(), name).map_err(|_| Refusal::Unreachable)?;
        while tls.is_handshaking() {
            tls.complete_io(&mut socket).map_err(|e| {
                let inner = e.get_ref().and_then(|e| e.downcast_ref::<Error>());
                match inner {
                    Some(Error::InvalidCertificate(CertificateError::UnknownIssuer)) => {
                        Refusal::Other
                    }
                    Some(_) => Refusal::Stranger,
                    None => Refusal::Unreachable,
                }
            })?;
        }
        let identity = tls
            .peer_certificates()
            .and_then(|c| Cert::read(c.first()?)?.identity())
            .ok_or(Refusal::Stranger)?;
        timeouts(&socket, TICK)?;
        Ok((StreamOwned::new(tls, socket), identity))
    }
}

/// Eine einzelne Verbindung.
pub fn connect(host: &str, port: u16, known: Option<Pin>) -> Result<(Stream, Identity), Refusal> {
    let route = Route::new(host, known)?;
    route.greet(route.reach(port)?)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn addresses_may_name_a_port() {
        assert_eq!(place("10.0.0.7"), ("10.0.0.7", None));
        assert_eq!(place("drucker.lan:99"), ("drucker.lan", Some(99)));
        assert_eq!(place("fe80::1"), ("fe80::1", None));
    }
}
