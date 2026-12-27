//! Der Ausweis und die verschlüsselte Tür eines nachgestellten Druckers.

use rcgen::{CertificateParams, DistinguishedName, DnType, KeyPair};
use rustls::pki_types::{CertificateDer, PrivateKeyDer};
use rustls::server::{ClientHello, ResolvesServerCert};
use rustls::sign::CertifiedKey;
use rustls::{ServerConfig, ServerConnection, StreamOwned};
use std::net::{TcpListener, TcpStream};
use std::sync::Arc;

pub const CODE: &str = "geheim12";
pub const X1C: &str = "00M00TEST000001";

pub type Line = StreamOwned<ServerConnection, TcpStream>;
pub type Papers = (CertificateDer<'static>, PrivateKeyDer<'static>);

/// Ausweis und Schlüssel. Zusammen passen sie nur, wenn beide von hier stammen.
pub fn papers(serial: &str) -> (CertificateDer<'static>, PrivateKeyDer<'static>) {
    let key = KeyPair::generate().unwrap();
    let mut p = CertificateParams::default();
    p.distinguished_name = DistinguishedName::new();
    p.distinguished_name.push(DnType::CommonName, serial);
    let cert = p.self_signed(&key).unwrap();
    (cert.der().clone(), key.serialize_der().try_into().unwrap())
}

#[derive(Debug)]
struct Fixed(Arc<CertifiedKey>);

impl ResolvesServerCert for Fixed {
    fn resolve(&self, _: ClientHello<'_>) -> Option<Arc<CertifiedKey>> {
        Some(self.0.clone())
    }
}

/// Der Ausweis, wie ihn jede Tür dieses Druckers zeigt. Türen mit derselben Angabe gelten
/// als ein Drucker, bei dem sich eine Verbindung fortsetzen lässt.
pub fn config((cert, key): Papers, new: bool) -> Arc<ServerConfig> {
    #[expect(deprecated, reason = "dieselbe Bibliothek wie im Programm")]
    let provider = Arc::new(rustls::crypto::ring::default_provider());
    let signer = provider.key_provider.load_private_key(key).unwrap();
    let fixed = Fixed(Arc::new(CertifiedKey::new(vec![cert], signer)));
    let version = if new {
        &rustls::version::TLS13
    } else {
        &rustls::version::TLS12
    };
    let config = ServerConfig::builder_with_provider(provider)
        .with_protocol_versions(&[version])
        .unwrap()
        .with_no_client_auth()
        .with_cert_resolver(Arc::new(fixed));
    Arc::new(config)
}

/// Öffnet eine Tür, hinter der `serve` jeden Anrufer bedient. Gibt die Adresse zurück.
pub fn door(
    config: Arc<ServerConfig>,
    serve: impl Fn(Line) -> std::io::Result<()> + Send + Sync + 'static,
) -> String {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = listener.local_addr().unwrap().to_string();
    let serve = Arc::new(serve);
    std::thread::spawn(move || {
        for socket in listener.incoming() {
            let tls = ServerConnection::new(config.clone()).unwrap();
            let serve = serve.clone();
            // Wie der echte: mehrere Teilnehmer zugleich
            std::thread::spawn(move || {
                let _ = serve(StreamOwned::new(tls, socket.unwrap()));
            });
        }
    });
    address
}
