//! The server of the recordings: follows the steps of a case on each
//! connection, as the server in `oracle/recorders/php_http_stream.php` does.

#![allow(
    clippy::unwrap_used,
    reason = "test helpers; a panic is a test failure"
)]
#![expect(
    clippy::disallowed_types,
    reason = "rustls takes its settings in an Arc"
)]

use std::io::{self, Read as _, Write as _};
use std::net::{TcpListener, TcpStream};
use std::sync::Arc;
use std::sync::mpsc::{self, Receiver, Sender};
use std::thread;
use std::time::Duration;

use php2rs_compatibility_tools::value::base64;
use rustls::crypto::{CryptoProvider, ring};
use rustls::pki_types::pem::PemObject as _;
use rustls::pki_types::{CertificateDer, PrivateKeyDer};
use rustls::server::WebPkiClientVerifier;
use rustls::{
    CipherSuite, ProtocolVersion, RootCertStore, ServerConfig, ServerConnection, StreamOwned,
    version,
};
use serde_json::{Value as Json, json};
use x509_parser::prelude::{FromDer as _, X509Certificate};

/// OpenSSL's names and bits of the suites in the recordings.
const CIPHERS: [(CipherSuite, &str, i64); 3] = [
    (
        CipherSuite::TLS13_AES_256_GCM_SHA384,
        "TLS_AES_256_GCM_SHA384",
        256,
    ),
    (
        CipherSuite::TLS_ECDHE_RSA_WITH_AES_128_GCM_SHA256,
        "ECDHE-RSA-AES128-GCM-SHA256",
        128,
    ),
    (
        CipherSuite::TLS_ECDHE_RSA_WITH_AES_256_GCM_SHA384,
        "ECDHE-RSA-AES256-GCM-SHA384",
        256,
    ),
];

/// What the server tells of the other side.
pub enum Observed {
    Request(Vec<u8>),
    /// The common name of the client's certificate.
    Client(String),
    Crypto(Json),
}

/// Follows `connections` on `listener`, with the TLS options `ssl`.
pub fn start(listener: TcpListener, connections: Vec<Json>, ssl: Json) -> Receiver<Observed> {
    let (observed, observations) = mpsc::channel();
    thread::spawn(move || {
        for steps in &connections {
            let Ok((socket, _)) = listener.accept() else {
                return;
            };
            let mut connection = Connection {
                link: Link::Plain(socket),
                buffer: Vec::new(),
                encrypted: None,
                observed: observed.clone(),
            };
            if !connection.follow(steps, &ssl) {
                return;
            }
        }
    });
    observations
}

enum Link {
    Plain(TcpStream),
    Tls(Box<StreamOwned<ServerConnection, TcpStream>>),
}

impl Link {
    fn socket(&self) -> &TcpStream {
        match self {
            Self::Plain(socket) => socket,
            Self::Tls(tls) => &tls.sock,
        }
    }

    fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
        match self {
            Self::Plain(socket) => socket.read(buffer),
            Self::Tls(tls) => tls.read(buffer),
        }
    }

    fn write(&mut self, data: &[u8]) {
        // A client that has gone is part of some cases
        let _ = match self {
            Self::Plain(socket) => socket.write_all(data),
            Self::Tls(tls) => tls.write_all(data),
        };
    }
}

struct Connection {
    link: Link,
    /// Bytes that were read and not used.
    buffer: Vec<u8>,
    /// Whether the last handshake went well.
    encrypted: Option<bool>,
    observed: Sender<Observed>,
}

impl Connection {
    /// Follows the steps; whether the server goes on.
    fn follow(&mut self, steps: &Json, ssl: &Json) -> bool {
        for step in steps.as_array().unwrap() {
            let argument = &step[1];
            match step[0].as_str().unwrap() {
                "request" => {
                    let request = self.request();
                    // Not the bytes of a handshake that failed
                    let is_readable = self.encrypted != Some(false);
                    let request = if is_readable { request } else { Vec::new() };
                    self.tell(Observed::Request(request));
                }
                "send" => self.link.write(argument.as_str().unwrap().as_bytes()),
                "send64" => {
                    let bytes = base64::decode(argument.as_str().unwrap().as_bytes());
                    self.link.write(&bytes);
                }
                "pause" => thread::sleep(Duration::from_millis(argument.as_u64().unwrap())),
                "tls" => self.encrypt(config(ssl, argument)),
                "client" => self.tell_client(),
                "crypto" => self.tell_crypto(),
                "die" => return false,
                other => panic!("{other}"),
            }
        }
        // Not at once, so that what the client reads before the end is the
        // same each time
        thread::sleep(Duration::from_millis(40));
        if let Link::Tls(tls) = &mut self.link {
            tls.conn.send_close_notify();
            let _ = tls.flush();
        }
        true
    }

    fn tell(&self, observed: Observed) {
        // The case may be over
        let _ = self.observed.send(observed);
    }

    /// Reads once into the buffer; whether there was something.
    fn receive(&mut self) -> bool {
        let mut bytes = [0; 8192];
        let count = self.link.read(&mut bytes).unwrap_or_default();
        self.buffer.extend(&bytes[..count]);
        count > 0
    }

    /// A request with its body and what comes within 10 ms after it.
    fn request(&mut self) -> Vec<u8> {
        let end = loop {
            let mut windows = self.buffer.windows(4);
            if let Some(at) = windows.position(|window| window == b"\r\n\r\n") {
                break at + 4;
            }
            if !self.receive() {
                return self.buffer.split_off(0);
            }
        };
        let length = content_length(&self.buffer[..end]);
        while self.buffer.len() < end + length && self.receive() {}

        self.link.socket().set_nonblocking(true).unwrap();
        thread::sleep(Duration::from_millis(10));
        self.receive();
        self.link.socket().set_nonblocking(false).unwrap();
        self.buffer.split_off(0)
    }

    /// Answers the handshake; when it fails the connection stays as it was.
    fn encrypt(&mut self, config: ServerConfig) {
        let mut socket = self.link.socket().try_clone().unwrap();
        let mut connection = ServerConnection::new(Arc::new(config)).unwrap();
        let is_encrypted = connection.complete_io(&mut socket).is_ok();
        self.encrypted = Some(is_encrypted);
        if is_encrypted {
            self.link = Link::Tls(Box::new(StreamOwned::new(connection, socket)));
        }
    }

    fn tell_client(&self) {
        let name = match &self.link {
            Link::Plain(_) => None,
            Link::Tls(tls) => tls.conn.peer_certificates().map(|chain| {
                let (_, certificate) = X509Certificate::from_der(&chain[0]).unwrap();
                let mut names = certificate.subject().iter_common_name();
                names.next().unwrap().as_str().unwrap().to_owned()
            }),
        };
        self.tell(Observed::Client(name.unwrap_or_else(|| "none".to_owned())));
    }

    fn tell_crypto(&self) {
        let crypto = match &self.link {
            Link::Plain(_) => json!([]),
            Link::Tls(tls) => {
                let suite = tls.conn.negotiated_cipher_suite().unwrap().suite();
                let mut ciphers = CIPHERS.iter();
                let (_, name, bits) = ciphers.find(|(s, ..)| *s == suite).unwrap();
                let protocol = match tls.conn.protocol_version() {
                    Some(ProtocolVersion::TLSv1_2) => "TLSv1.2",
                    _ => "TLSv1.3",
                };
                json!({
                    "protocol": protocol,
                    "cipher_name": name,
                    "cipher_bits": bits,
                })
            }
        };
        self.tell(Observed::Crypto(crypto));
    }
}

/// The number in the header `Content-Length`.
fn content_length(head: &[u8]) -> usize {
    let head = String::from_utf8_lossy(head).to_ascii_lowercase();
    let mut lines = head.split('\n');
    let value = lines.find_map(|line| {
        let value = line
            .strip_prefix("content-length:")?
            .trim_start_matches(' ');
        let end = value.find(|c: char| !c.is_ascii_digit());
        value[..end.unwrap_or(value.len())].parse().ok()
    });
    value.unwrap_or_default()
}

/// The TLS of the server: `method` is null for any version, or 64 for TLS
/// 1.3 only.
fn config(options: &Json, method: &Json) -> ServerConfig {
    let option = |name: &str| options[name].as_str();
    let mut provider = provider();
    if let Some(only) = option("ciphers") {
        provider.cipher_suites.retain(|suite| {
            let suite = suite.suite();
            let mut ciphers = CIPHERS.iter();
            ciphers.any(|(s, name, _)| *s == suite && *name == only)
        });
    }
    let versions: &[_] = if method.is_null() {
        &[&version::TLS13, &version::TLS12]
    } else {
        &[&version::TLS13]
    };
    let provider = Arc::new(provider);
    let builder = ServerConfig::builder_with_provider(Arc::clone(&provider));
    let builder = builder.with_protocol_versions(versions).unwrap();
    let builder = if options["verify_peer"].as_bool() == Some(true) {
        let mut roots = RootCertStore::empty();
        for certificate in certificates(option("cafile").unwrap()) {
            roots.add(certificate).unwrap();
        }
        let verifier = WebPkiClientVerifier::builder_with_provider(Arc::new(roots), provider);
        // As PHP's server, which asks for a certificate and goes on without
        builder.with_client_cert_verifier(verifier.allow_unauthenticated().build().unwrap())
    } else {
        builder.with_no_client_auth()
    };
    let file = option("local_cert").unwrap();
    let key = PrivateKeyDer::from_pem_file(file).unwrap();
    builder.with_single_cert(certificates(file), key).unwrap()
}

#[expect(deprecated, reason = "the provider of the crate")]
fn provider() -> CryptoProvider {
    ring::default_provider()
}

fn certificates(file: &str) -> Vec<CertificateDer<'static>> {
    let certificates = CertificateDer::pem_file_iter(file).unwrap();
    certificates.map(Result::unwrap).collect()
}
