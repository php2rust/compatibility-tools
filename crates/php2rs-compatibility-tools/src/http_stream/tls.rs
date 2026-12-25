//! TLS with the options of the context's `ssl`, through rustls: no other file
//! of this crate knows the library.
//!
//! An option never makes the check of the other side weaker than PHP's. What
//! rustls cannot do as PHP's OpenSSL does is refused ([`Refused::Unsupported`]),
//! and what this file does not know counts against the other side.
#![expect(
    clippy::disallowed_types,
    reason = "rustls takes its settings and its verifier in an Arc"
)]

use std::collections::BTreeSet;
use std::io::{self, BufRead as _, Read, Write};
use std::net::{IpAddr, Ipv4Addr, TcpStream};
use std::path::Path;
use std::sync::Arc;
use std::time::{Duration, Instant};
use std::{fs, ptr, str};

use pkcs8::{EncryptedPrivateKeyInfoRef, SecretDocument};
use rustls::client::Resumption;
use rustls::client::danger::{HandshakeSignatureValid, ServerCertVerified, ServerCertVerifier};
use rustls::crypto::{
    self, CryptoProvider, WebPkiSupportedAlgorithms, verify_tls13_signature_with_raw_key,
};
use rustls::pki_types::pem::PemObject as _;
use rustls::pki_types::{
    CertificateDer, PrivateKeyDer, PrivatePkcs8KeyDer, ServerName, SubjectPublicKeyInfoDer,
    UnixTime,
};
use rustls::{
    AlertDescription, CertificateError, CipherSuite, ClientConfig, ClientConnection,
    DigitallySignedStruct, Error, InvalidMessage, ProtocolVersion, SignatureScheme, Stream,
    SupportedProtocolVersion, version,
};
use webpki::{
    EndEntityCert, Error as ChainError, KeyUsage, RawPublicKeyEntity, VerifiedPath,
    anchor_from_trusted_cert,
};

use crate::http_stream::certificate::{
    AlternativeName, Certificate, OpenSslCertificate, has_fingerprint, is_digest,
};
use crate::http_stream::ciphers::{Refusal, chosen};
use crate::http_stream::context::{Options, Wait};
use crate::http_stream::failure::{warn, warn_in};
use crate::http_stream::ini::ini;
use crate::http_stream::transport::{Socket, is_nothing};
use crate::value::dateparse::Unsupported;
use crate::value::ops::to_int;
use crate::value::path::to_path;
use crate::value::stream::{
    Resource, StreamError, WrapperOrOptions, stream_context_get_options, stream_context_set_option,
};
use crate::value::{PhpArray, PhpString, Thrown, Value};

/// The cipher suites with OpenSSL's names and their bits, in the order in
/// which PHP offers them without the option `ciphers`.
const CIPHERS: [(CipherSuite, &str, i64); 9] = [
    (
        CipherSuite::TLS13_AES_256_GCM_SHA384,
        "TLS_AES_256_GCM_SHA384",
        256,
    ),
    (
        CipherSuite::TLS13_CHACHA20_POLY1305_SHA256,
        "TLS_CHACHA20_POLY1305_SHA256",
        256,
    ),
    (
        CipherSuite::TLS13_AES_128_GCM_SHA256,
        "TLS_AES_128_GCM_SHA256",
        128,
    ),
    (
        CipherSuite::TLS_ECDHE_RSA_WITH_AES_128_GCM_SHA256,
        "ECDHE-RSA-AES128-GCM-SHA256",
        128,
    ),
    (
        CipherSuite::TLS_ECDHE_ECDSA_WITH_AES_128_GCM_SHA256,
        "ECDHE-ECDSA-AES128-GCM-SHA256",
        128,
    ),
    (
        CipherSuite::TLS_ECDHE_RSA_WITH_AES_256_GCM_SHA384,
        "ECDHE-RSA-AES256-GCM-SHA384",
        256,
    ),
    (
        CipherSuite::TLS_ECDHE_ECDSA_WITH_AES_256_GCM_SHA384,
        "ECDHE-ECDSA-AES256-GCM-SHA384",
        256,
    ),
    (
        CipherSuite::TLS_ECDHE_ECDSA_WITH_CHACHA20_POLY1305_SHA256,
        "ECDHE-ECDSA-CHACHA20-POLY1305",
        256,
    ),
    (
        CipherSuite::TLS_ECDHE_RSA_WITH_CHACHA20_POLY1305_SHA256,
        "ECDHE-RSA-CHACHA20-POLY1305",
        256,
    ),
];

/// PHP's `verify_depth` without the option.
const DEFAULT_DEPTH: i64 = 9;
/// The highest `security_level` whose demands (112 bits: RSA of 2048 bits, no
/// SHA-1) rustls makes of every connection.
const SECURITY_LEVEL: i64 = 2;

const TLS1: i64 = 8;
const TLS1_1: i64 = 16;
const TLS1_2: i64 = 32;
const TLS1_3: i64 = 64;

/// The bits of the TLS versions in `crypto_method` and the options
/// `min_proto_version` and `max_proto_version`.
const VERSIONS: [i64; 4] = [TLS1, TLS1_1, TLS1_2, TLS1_3];

/// The lowest and the highest version that PHP offers. Between those of
/// `method` it leaves none out. The other two options replace its ends,
/// unless they are 0: with the next version at or above `min`, and at or
/// below `max`. When that leaves nothing, PHP offers TLS 1.3.
fn version_range(method: i64, min: i64, max: i64) -> (i64, i64) {
    let is_enabled = |bit: &i64| method & bit != 0;
    let mut versions = VERSIONS.into_iter();
    let lowest = match min {
        0 => versions.find(is_enabled),
        min => versions.find(|bit| *bit >= min),
    };
    let mut versions = VERSIONS.into_iter();
    let highest = match max {
        0 => versions.rfind(is_enabled),
        max => versions.rfind(|bit| *bit <= max),
    };
    match (lowest, highest) {
        (Some(lowest), Some(highest)) if lowest <= highest => (lowest, highest),
        // A `crypto_method` without a version has no end of its own.
        (Some(lowest), None) if max == 0 => (lowest, TLS1_3),
        _ => (TLS1_3, TLS1_3),
    }
}

/// Why there is no TLS.
#[derive(Debug)]
pub enum Refused {
    /// An error of the handshake or of an option, after the warning that
    /// PHP has for it.
    Failed,
    /// What an error handler threw.
    Thrown(Thrown),
    /// PHP's OpenSSL does this, rustls does not.
    Unsupported(String),
}

impl From<Thrown> for Refused {
    fn from(thrown: Thrown) -> Self {
        Self::Thrown(thrown)
    }
}

/// What PHP's `crypto` tells of a connection.
#[derive(Debug, Clone, Copy)]
pub struct Crypto {
    pub protocol: &'static str,
    pub cipher_name: &'static str,
    pub cipher_bits: i64,
}

/// PHP's `stream_socket_enable_crypto($socket, true)` for a client, as after
/// SMTP's `STARTTLS`: encrypts `socket` and checks the other side, with the
/// options `ssl` of `context`. `stream_socket_client('ssl://...')` is this on
/// a new connection.
///
/// `host` is the name that the certificate has to have when there is no option
/// `peer_name`. The handshake takes at most `timeout`. `None` stands for PHP's
/// `false`: the reason went to the error handler, in warnings that name the
/// PHP function `function`. Captured certificates are put into `context`.
///
/// # Errors
///
/// What an error handler throws, and [`StreamError::Unsupported`] for options
/// that rustls cannot follow.
pub fn enable_crypto(
    socket: TcpStream,
    host: &[u8],
    context: &Resource,
    timeout: Option<Duration>,
    function: &str,
) -> Result<Option<TlsStream<TcpStream>>, StreamError> {
    let options = stream_context_get_options(context)?;
    let tls = Tls {
        context,
        ssl: Options::new(&options, "ssl"),
        host,
        method: None,
        wait: Wait::from_duration(timeout),
        function,
    };
    match tls.connect(socket) {
        Ok(stream) => {
            // A socket that is broken tells so with the next read
            let _ = stream.socket.set_wait(Wait::Forever);
            Ok(Some(*stream))
        }
        Err(Refused::Failed) => Ok(None),
        Err(Refused::Thrown(thrown)) => Err(thrown.into()),
        Err(Refused::Unsupported(what)) => Err(Unsupported(what).into()),
    }
}

/// An encrypted connection, from [`enable_crypto()`].
///
/// Reads and writes wait without limit, unless [`socket()`](Self::socket) is
/// given a limit. A read gives bytes of one record. A connection that ends
/// without TLS's closing message is an
/// [`UnexpectedEof`](io::ErrorKind::UnexpectedEof), where PHP reads an end.
#[derive(Debug)]
pub struct TlsStream<S> {
    connection: ClientConnection,
    socket: S,
    /// Whether the next read has an answer without the socket.
    is_pending: bool,
}

impl TlsStream<TcpStream> {
    /// Whether bytes or the end can be read without waiting.
    ///
    /// The socket is one that waits afterwards; its limits stay.
    pub fn is_ready(&mut self) -> bool {
        if self.is_pending {
            return true;
        }
        if self.socket.set_nonblocking(true).is_err() {
            return true;
        }
        // An error is for the next read
        let is_ready = !self.fill().is_err_and(|error| is_nothing(&error));
        self.socket.set_nonblocking(false).is_err() || is_ready
    }
}

impl<S: Socket> TlsStream<S> {
    fn new(connection: ClientConnection, socket: S) -> Self {
        let mut this = Self {
            connection,
            socket,
            is_pending: false,
        };
        this.look();
        this
    }

    /// The socket below, for its time limits and addresses.
    pub const fn socket(&self) -> &S {
        &self.socket
    }

    pub(crate) const fn is_pending(&self) -> bool {
        self.is_pending
    }

    /// Whether there is something to read, or the end.
    pub(crate) fn peek(&mut self) -> io::Result<bool> {
        self.fill()
    }

    /// Sends TLS's closing message, which may not arrive any more.
    pub fn shutdown(&mut self) {
        self.connection.send_close_notify();
        while self.connection.wants_write() {
            if self.connection.write_tls(&mut self.socket).is_err() {
                return;
            }
        }
    }

    pub(crate) fn crypto(&self) -> Option<Crypto> {
        let suite = self.connection.negotiated_cipher_suite()?.suite();
        let (_, cipher_name, cipher_bits) = CIPHERS.into_iter().find(|(s, ..)| *s == suite)?;
        let protocol = match self.connection.protocol_version()? {
            ProtocolVersion::TLSv1_2 => "TLSv1.2",
            ProtocolVersion::TLSv1_3 => "TLSv1.3",
            _ => return None,
        };
        Some(Crypto {
            protocol,
            cipher_name,
            cipher_bits,
        })
    }

    /// Waits for a record: `false` at the end.
    fn fill(&mut self) -> io::Result<bool> {
        loop {
            match self.connection.reader().fill_buf() {
                Ok(record) => return Ok(!record.is_empty()),
                Err(error) if is_nothing(&error) => {}
                Err(error) => return Err(error),
            }
            let result = self.connection.complete_io(&mut self.socket);
            self.look();
            result?;
        }
    }

    fn look(&mut self) {
        let mut reader = self.connection.reader();
        self.is_pending = !reader.fill_buf().is_err_and(|error| is_nothing(&error));
    }

    /// The certificates of the other side in DER, its own first.
    fn certificates(&self) -> &[CertificateDer<'static>] {
        self.connection.peer_certificates().unwrap_or_default()
    }
}

impl<S: Socket> Read for TlsStream<S> {
    /// Reads from one record, as OpenSSL does; 0 at the end.
    fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
        self.fill()?;
        let mut reader = self.connection.reader();
        let record = reader.fill_buf()?;
        let count = record.len().min(buffer.len());
        buffer[..count].copy_from_slice(&record[..count]);
        reader.consume(count);
        self.look();
        Ok(count)
    }
}

impl<S: Socket> Write for TlsStream<S> {
    fn write(&mut self, data: &[u8]) -> io::Result<usize> {
        Stream::new(&mut self.connection, &mut self.socket).write(data)
    }

    fn flush(&mut self) -> io::Result<()> {
        Stream::new(&mut self.connection, &mut self.socket).flush()
    }
}

/// How a connection is encrypted.
#[derive(Clone, Copy)]
pub struct Tls<'a> {
    /// The context, which gets the captured certificates.
    pub context: &'a Resource,
    pub ssl: Options<'a>,
    /// The host, for a context without `peer_name`.
    pub host: &'a [u8],
    /// The `STREAM_CRYPTO_METHOD_*` of a transport, before the option
    /// `crypto_method`.
    pub method: Option<i64>,
    pub wait: Wait,
    /// The PHP function that the warnings name.
    pub function: &'a str,
}

impl Tls<'_> {
    /// Encrypts `socket` and checks the other side.
    pub fn connect<S: Socket>(self, socket: S) -> Result<Box<TlsStream<S>>, Refused> {
        let config = self.client()?;
        let peer_name = self.ssl.text("peer_name")?;
        let peer_name = peer_name.as_ref().map_or(self.host, PhpString::as_bytes);
        // `check_name()` compares the name. Here it is what the client asks
        // for, which rustls does for hosts only.
        let asked_for = str::from_utf8(peer_name)
            .ok()
            .and_then(|name| ServerName::try_from(name.to_owned()).ok())
            .unwrap_or_else(|| ServerName::IpAddress(Ipv4Addr::UNSPECIFIED.into()));
        let connection =
            ClientConnection::new(Arc::new(config), asked_for).map_err(|_| Refused::Failed)?;
        let stream = self.handshake(connection, socket)?;
        self.capture(stream.certificates())?;
        let Some(certificate) = stream.certificates().first() else {
            return self.refuse("Could not get peer certificate");
        };
        if let Some(fingerprint) = self.ssl.get("peer_fingerprint") {
            self.check_fingerprint(certificate, fingerprint)?;
        }
        if self.ssl.truthy("verify_peer_name", true) {
            self.check_name(certificate, peer_name)?;
        }
        Ok(Box::new(stream))
    }

    /// What the client is told before the handshake, in PHP's order.
    fn client(self) -> Result<ClientConfig, Refused> {
        let versions = self.versions()?;
        let level = self.ssl.get("security_level").map_or(0, to_int);
        if level > SECURITY_LEVEL {
            return unsupported(format!("the option security_level of {level}"));
        }
        let trust = if self.ssl.truthy("verify_peer", true) {
            Some(Trust {
                authorities: self.authorities()?,
                depth: self.ssl.get("verify_depth").map_or(DEFAULT_DEPTH, to_int),
                allow_self_signed: self.ssl.truthy("allow_self_signed", false),
            })
        } else {
            None
        };
        let provider = self.provider()?;
        let verifier = Verifier {
            trust,
            algorithms: provider.signature_verification_algorithms,
        };
        let builder = ClientConfig::builder_with_provider(Arc::new(provider))
            .with_protocol_versions(&versions)
            .map_err(|_| Refused::Failed)?
            .dangerous()
            .with_custom_certificate_verifier(Arc::new(verifier));
        let mut config = match self.ssl.text("local_cert")? {
            None => builder.with_no_client_auth(),
            Some(file) => {
                let chain = self.certificate_chain(file.as_bytes())?;
                let key_file = self.ssl.text("local_pk")?.unwrap_or(file);
                let key_file = key_file.as_bytes();
                let key = self.private_key(key_file)?;
                match builder.with_client_auth_cert(chain, key) {
                    Ok(config) => config,
                    Err(_) => return self.refuse_key(key_file),
                }
            }
        };
        config.enable_sni = self.ssl.truthy("SNI_enabled", true);
        config.resumption = Resumption::disabled();
        Ok(config)
    }

    fn versions(self) -> Result<Vec<&'static SupportedProtocolVersion>, Refused> {
        let option = |name, default| self.ssl.get(name).map_or(default, to_int);
        let all = VERSIONS.iter().sum();
        let method = self.method.unwrap_or_else(|| option("crypto_method", all));
        let (lowest, highest) = version_range(
            method,
            option("min_proto_version", 0),
            option("max_proto_version", 0),
        );
        let known = [(TLS1_3, &version::TLS13), (TLS1_2, &version::TLS12)];
        let versions: Vec<_> = known
            .into_iter()
            .filter(|(bit, _)| (lowest..=highest).contains(bit))
            .map(|(_, version)| version)
            .collect();
        if versions.is_empty() {
            return unsupported("TLS 1.0 and 1.1".to_owned());
        }
        Ok(versions)
    }

    /// The cryptography, with the suites of the option `ciphers`. As with
    /// OpenSSL, those of TLS 1.3 stay.
    fn provider(self) -> Result<CryptoProvider, Refused> {
        #[expect(
            deprecated,
            reason = "no post-quantum key exchange; the other provider needs CMake, and PHP's \
                      OpenSSL 3.0 has none either"
        )]
        let mut provider = crypto::ring::default_provider();
        let all = CIPHERS.iter().map(|(_, name, _)| *name);
        let (mut names, tls12): (Vec<_>, Vec<_>) = all.partition(|name| name.starts_with("TLS_"));
        match self.ssl.text("ciphers")? {
            None => names.extend(tls12),
            Some(list) => {
                let list = list.to_string_lossy();
                match chosen(&list) {
                    Ok(chosen) => names.extend(chosen),
                    Err(Refusal::Rejected) => return Err(Refused::Failed),
                    Err(Refusal::Unsupported(why)) => {
                        return unsupported(format!("the option ciphers '{list}': {why}"));
                    }
                }
            }
        }
        let suites = names.into_iter().filter_map(|name| {
            let (suite, ..) = CIPHERS.iter().find(|(_, known, _)| *known == name)?;
            let mut known = provider.cipher_suites.iter();
            known.find(|known| known.suite() == *suite).copied()
        });
        provider.cipher_suites = suites.collect();
        Ok(provider)
    }

    /// `cafile` and `capath`, or the system's authorities.
    fn authorities(self) -> Result<Vec<CertificateDer<'static>>, Refused> {
        let ini = ini();
        let given = |path: Option<Vec<u8>>| path.filter(|path| !path.is_empty());
        let file = match self.ssl.text("cafile")? {
            Some(file) if file.is_empty() => {
                return Err(Thrown::new("ValueError", "Path must not be empty", 0).into());
            }
            Some(file) => Some(file.as_bytes().to_vec()),
            None => given(ini.cafile),
        };
        let directory = match self.ssl.text("capath")? {
            Some(directory) => given(Some(directory.as_bytes().to_vec())),
            None => given(ini.capath),
        };
        if file.is_none() && directory.is_none() {
            return Ok(rustls_native_certs::load_native_certs().certs);
        }
        let mut authorities = Vec::new();
        if let Some(file) = file {
            let Some(pem) = read_file(&file) else {
                return refuse_plainly(quoted(b"failed loading cafile stream: `", &file, b"'"));
            };
            authorities = certificates_of(&pem);
            if authorities.is_empty() {
                return refuse_plainly(quoted(
                    b"no valid certs found cafile stream: `",
                    &file,
                    b"'",
                ));
            }
        }
        if let Some(directory) = directory.as_deref().and_then(to_path) {
            authorities.extend(hashed_certificates(&directory));
        }
        Ok(authorities)
    }

    /// `local_cert`.
    fn certificate_chain(self, file: &[u8]) -> Result<Vec<CertificateDer<'static>>, Refused> {
        let chain = read_file(file).map(|pem| certificates_of(&pem));
        match chain {
            Some(chain) if !chain.is_empty() => Ok(chain),
            _ => self.refuse(quoted(
                b"Unable to set local cert chain file `",
                file,
                b"'; Check that your cafile/capath settings include details of your certificate \
                  and its issuer",
            )),
        }
    }

    /// The key of `local_cert`, from `local_pk` or the same file.
    fn private_key(self, file: &[u8]) -> Result<PrivateKeyDer<'static>, Refused> {
        const ENCRYPTED: &str = "-----BEGIN ENCRYPTED PRIVATE KEY-----";
        let passphrase = self.ssl.text("passphrase")?.unwrap_or_default();
        let Some(pem) = read_file(file) else {
            return self.refuse_key(file);
        };
        let text = String::from_utf8_lossy(&pem);
        if text.contains("Proc-Type: 4,ENCRYPTED") {
            return unsupported("an encrypted key that is not PKCS #8".to_owned());
        }
        let key = match text.split_once(ENCRYPTED) {
            None => PrivateKeyDer::from_pem_slice(&pem).ok(),
            Some((_, rest)) => decrypted(&format!("{ENCRYPTED}{rest}"), passphrase.as_bytes()),
        };
        key.map_or_else(|| self.refuse_key(file), Ok)
    }

    fn refuse_key<T>(self, file: &[u8]) -> Result<T, Refused> {
        self.refuse(quoted(b"Unable to set private key file `", file, b"'"))
    }

    fn handshake<S: Socket>(
        self,
        mut connection: ClientConnection,
        mut socket: S,
    ) -> Result<TlsStream<S>, Refused> {
        let deadline = match self.wait {
            Wait::Forever => None,
            Wait::For(timeout) => Instant::now().checked_add(timeout),
            Wait::No => Some(Instant::now()),
        };
        // Whether there is time left for another read.
        let set_timeout = |socket: &S| {
            let left = deadline.map(|end| end.saturating_duration_since(Instant::now()));
            let wait = Wait::from_duration(left);
            socket.set_wait(wait).is_ok() && wait != Wait::No
        };
        set_timeout(&socket);
        while connection.is_handshaking() || connection.wants_write() {
            match connection.complete_io(&mut socket) {
                Ok(_) => {}
                Err(error) if is_nothing(&error) => {
                    if !set_timeout(&socket) {
                        return self.refuse("SSL: Handshake timed out");
                    }
                }
                Err(error) => return self.refuse(handshake_text(&error)),
            }
        }
        Ok(TlsStream::new(connection, socket))
    }

    /// `capture_peer_cert` and `capture_peer_cert_chain`.
    fn capture(self, chain: &[CertificateDer<'_>]) -> Result<(), Refused> {
        if self.ssl.truthy("capture_peer_cert", false)
            && let Some(certificate) = chain.first()
        {
            self.set_option(b"peer_certificate", OpenSslCertificate::value(certificate))?;
        }
        if self.ssl.truthy("capture_peer_cert_chain", false) && !chain.is_empty() {
            let chain = chain.iter().map(|der| OpenSslCertificate::value(der));
            let chain = Value::Array(PhpArray::list(chain));
            self.set_option(b"peer_certificate_chain", chain)?;
        }
        Ok(())
    }

    /// `peer_fingerprint`: an MD5 or SHA-1 as a string, or a list by
    /// algorithm, all of which have to match.
    fn check_fingerprint(self, certificate: &[u8], expected: &Value) -> Result<(), Refused> {
        let is_match = match expected {
            Value::String(expected) => {
                let algorithm = match expected.len() {
                    32 => Some("md5"),
                    40 => Some("sha1"),
                    _ => None,
                };
                algorithm.is_some_and(|a| has_fingerprint(certificate, a, expected.as_bytes()))
            }
            Value::Array(list) => self.has_fingerprints(certificate, list)?,
            _ => {
                return self.refuse("Expected peer fingerprint must be a string or an array");
            }
        };
        if is_match {
            return Ok(());
        }
        self.refuse("peer_fingerprint match failure")
    }

    fn has_fingerprints(self, certificate: &[u8], list: &PhpArray) -> Result<bool, Thrown> {
        const INVALID: &str = "Invalid peer_fingerprint array; [algo => fingerprint] form required";
        if list.is_empty() {
            self.warn(INVALID)?;
            return Ok(false);
        }
        for (algorithm, expected) in list {
            let (Some(algorithm), Value::String(expected)) = (algorithm.as_str(), expected) else {
                self.warn(INVALID)?;
                return Ok(false);
            };
            let algorithm = algorithm.to_string_lossy();
            if !is_digest(&algorithm) {
                self.warn("Unknown digest algorithm")?;
                return Ok(false);
            }
            if !has_fingerprint(certificate, &algorithm, expected.as_bytes()) {
                return Ok(false);
            }
        }
        Ok(true)
    }

    /// `verify_peer_name`: the hosts and addresses among the alternative names
    /// when there are any, else the common name.
    fn check_name(self, certificate: &[u8], expected: &[u8]) -> Result<(), Refused> {
        let certificate = Certificate::parse(certificate);
        let names = certificate.as_ref().map(Certificate::alternative_names);
        let names = names.unwrap_or_default();
        if names
            .iter()
            .any(|name| is_alternative_name(expected, *name))
        {
            return Ok(());
        }
        if !names.is_empty() {
            return self.refuse(quoted(
                b"Peer certificate subjectAltName did not match expected name `",
                expected,
                b"'",
            ));
        }
        let Some(name) = certificate.as_ref().and_then(Certificate::common_name) else {
            return self.refuse("Unable to locate peer certificate CN");
        };
        if is_name(expected, name) {
            return Ok(());
        }
        let before = [b"Peer certificate CN=`".as_slice(), name].concat();
        let before = [before.as_slice(), b"' did not match expected CN=`"].concat();
        self.refuse(quoted(&before, expected, b"'"))
    }

    /// Raises `message` and refuses.
    fn refuse<T>(self, message: impl AsRef<[u8]>) -> Result<T, Refused> {
        self.warn(message)?;
        Err(Refused::Failed)
    }

    fn warn(self, message: impl AsRef<[u8]>) -> Result<(), Thrown> {
        warn_in(self.function, message.as_ref())
    }

    fn set_option(self, name: &[u8], value: Value) -> Result<(), Thrown> {
        let wrapper = WrapperOrOptions::Wrapper(b"ssl");
        stream_context_set_option(self.context, wrapper, Some(name), Some(value)).map(|_| ())
    }
}

/// Raises `message`, which PHP gives without a function, and refuses.
fn refuse_plainly<T>(message: Vec<u8>) -> Result<T, Refused> {
    warn(message)?;
    Err(Refused::Failed)
}

const fn unsupported<T>(what: String) -> Result<T, Refused> {
    Err(Refused::Unsupported(what))
}

fn read_file(path: &[u8]) -> Option<Vec<u8>> {
    fs::read(to_path(path)?).ok()
}

fn quoted(before: &[u8], text: &[u8], after: &[u8]) -> Vec<u8> {
    [before, text, after].concat()
}

fn certificates_of(pem: &[u8]) -> Vec<CertificateDer<'static>> {
    let certificates = CertificateDer::pem_slice_iter(pem).filter_map(Result::ok);
    let is_readable = |der: &CertificateDer<'_>| Certificate::parse(der).is_some();
    certificates.filter(is_readable).collect()
}

/// The certificates that OpenSSL finds in a `capath`: those in the files
/// `<hash of the subject>.<number>`, numbered without a gap.
fn hashed_certificates(directory: &Path) -> Vec<CertificateDer<'static>> {
    let files = fs::read_dir(directory).into_iter().flatten().flatten();
    let stems: BTreeSet<String> = files
        .filter_map(|file| {
            let name = file.file_name().into_string().ok()?;
            name.strip_suffix(".0").map(str::to_owned)
        })
        .collect();
    let mut certificates = Vec::new();
    for stem in stems {
        let pems = (0..).map_while(|n| fs::read(directory.join(format!("{stem}.{n}"))).ok());
        certificates.extend(pems.flat_map(|pem| certificates_of(&pem)).filter(|der| {
            let certificate = Certificate::parse(der);
            certificate.and_then(|c| c.file_stem()).as_ref() == Some(&stem)
        }));
    }
    certificates
}

/// The first key in `pem`, which is an encrypted PKCS #8 key.
fn decrypted(pem: &str, passphrase: &[u8]) -> Option<PrivateKeyDer<'static>> {
    const END: &str = "-----END ENCRYPTED PRIVATE KEY-----";
    let (body, _) = pem.split_once(END)?;
    let (_, document) = SecretDocument::from_pem(&format!("{body}{END}\n")).ok()?;
    let key = EncryptedPrivateKeyInfoRef::try_from(document.as_bytes()).ok()?;
    let key = key.decrypt(passphrase).ok()?;
    Some(PrivatePkcs8KeyDer::from(key.as_bytes().to_vec()).into())
}

/// PHP's warning for a handshake that failed. Where OpenSSL's text was not
/// recorded, the reason is rustls's, without a code.
fn handshake_text(error: &io::Error) -> String {
    let error = error.get_ref().and_then(|error| error.downcast_ref());
    let reason = match error {
        None => return "SSL: Connection reset by peer".to_owned(),
        Some(Error::InvalidCertificate(
            CertificateError::UnknownIssuer
            | CertificateError::Expired
            | CertificateError::ApplicationVerificationFailure,
        )) => "error:0A000086:SSL routines::certificate verify failed",
        Some(Error::InvalidMessage(InvalidMessage::InvalidContentType)) => {
            "error:0A00010B:SSL routines::wrong version number"
        }
        Some(Error::AlertReceived(AlertDescription::HandshakeFailure)) => {
            "error:0A000410:SSL routines::sslv3 alert handshake failure"
        }
        Some(Error::AlertReceived(AlertDescription::ProtocolVersion)) => {
            "error:0A00042E:SSL routines::tlsv1 alert protocol version"
        }
        Some(error) => &error.to_string(),
    };
    format!("SSL operation failed with code 1. OpenSSL Error messages:\n{reason}")
}

/// Whether one of the alternative names is `expected`.
fn is_alternative_name(expected: &[u8], name: AlternativeName<'_>) -> bool {
    let address = match name {
        AlternativeName::Host(name) => return is_name(expected, name),
        AlternativeName::Address(address) => address,
        AlternativeName::Unreadable => return false,
    };
    let expected = str::from_utf8(expected).ok();
    match expected.and_then(|name| name.parse::<IpAddr>().ok()) {
        Some(IpAddr::V4(ip)) => address == ip.octets(),
        Some(IpAddr::V6(ip)) => address == ip.octets(),
        None => false,
    }
}

/// Whether a certificate's `pattern` names `name`: the same, or with `*` in
/// its first label for a part of one label.
fn is_name(name: &[u8], pattern: &[u8]) -> bool {
    if name.eq_ignore_ascii_case(pattern) {
        return true;
    }
    let Some(star) = pattern.iter().position(|&byte| byte == b'*') else {
        return false;
    };
    let (before, after) = (&pattern[..star], &pattern[star + 1..]);
    let is_wildcard = !before.contains(&b'.') && after.contains(&b'.');
    if !is_wildcard || name.len() < before.len() + after.len() {
        return false;
    }
    let (start, rest) = name.split_at(before.len());
    let (label, end) = rest.split_at(rest.len() - after.len());
    start.eq_ignore_ascii_case(before) && end.eq_ignore_ascii_case(after) && !label.contains(&b'.')
}

/// Whom `verify_peer` trusts.
#[derive(Debug)]
struct Trust {
    authorities: Vec<CertificateDer<'static>>,
    depth: i64,
    allow_self_signed: bool,
}

impl Trust {
    /// Checks the chain, not the name. webpki looks only at the name and the
    /// key of an authority; the rest of what OpenSSL asks of it is
    /// [`Certificate::is_authority_at()`] and the length of the path.
    fn check(
        &self,
        der: &CertificateDer<'_>,
        others: &[CertificateDer<'_>],
        algorithms: WebPkiSupportedAlgorithms,
        now: UnixTime,
    ) -> Result<(), CertificateError> {
        let entity = EndEntityCert::try_from(der).map_err(|_| CertificateError::BadEncoding)?;
        let certificate = Certificate::parse(der).ok_or(CertificateError::BadEncoding)?;
        let seconds = i64::try_from(now.as_secs()).map_err(|_| CertificateError::Expired)?;
        if self.depth < 0 {
            return Err(CertificateError::ApplicationVerificationFailure);
        }
        if certificate.is_self_issued() && self.takes_self_signed(der, &certificate) {
            return if certificate.is_expired_at(seconds) {
                Err(CertificateError::Expired)
            } else if !certificate.is_valid_at(seconds) {
                Err(CertificateError::NotValidYet)
            } else if certificate.is_for_servers() {
                Ok(())
            } else {
                Err(CertificateError::InvalidPurpose)
            };
        }

        // An authority that another one has signed is no end of a chain
        let mut others = others.to_vec();
        let mut roots = Vec::new();
        for der in &self.authorities {
            match Certificate::parse(der) {
                Some(authority) if !authority.is_self_issued() => others.push(der.clone()),
                Some(authority) if authority.is_authority_at(seconds) => {
                    if let Ok(anchor) = anchor_from_trusted_cert(der) {
                        roots.push((anchor, authority.path_length()));
                    }
                }
                _ => {}
            }
        }
        let (anchors, lengths): (Vec<_>, Vec<_>) = roots.into_iter().unzip();
        let check_length = |path: &VerifiedPath<'_>| {
            let between = path.intermediate_certificates().count();
            let root = anchors.iter().position(|a| ptr::eq(a, path.anchor()));
            let limit = root.map(|root| lengths[root]);
            let is_short = match limit {
                None => false,
                Some(None) => true,
                Some(Some(limit)) => u32::try_from(between).is_ok_and(|count| count <= limit),
            };
            // The certificate itself is at depth 0, the root after those between
            let is_in_depth = i64::try_from(between).is_ok_and(|between| between < self.depth);
            if is_short && is_in_depth {
                Ok(())
            } else {
                Err(ChainError::MaximumPathDepthExceeded)
            }
        };
        let result = entity.verify_for_usage(
            algorithms.all,
            &anchors,
            &others,
            now,
            KeyUsage::server_auth(),
            None,
            Some(&check_length),
        );
        match result {
            Ok(_) => Ok(()),
            Err(ChainError::UnknownIssuer) => Err(CertificateError::UnknownIssuer),
            Err(ChainError::CertExpired { .. }) => Err(CertificateError::Expired),
            // Recorded as OpenSSL's "certificate verify failed": a chain too
            // long, an authority as the server's certificate (also self-signed),
            // and a certificate for clients only.
            Err(
                ChainError::MaximumPathDepthExceeded
                | ChainError::CaUsedAsEndEntity
                | ChainError::EndEntityUsedAsCa
                | ChainError::RequiredEkuNotFoundContext(_),
            ) => Err(CertificateError::ApplicationVerificationFailure),
            Err(_) => Err(CertificateError::BadEncoding),
        }
    }

    /// A certificate that is its own issuer is trusted when it is one of the
    /// authorities, or with `allow_self_signed` when its key has signed it.
    fn takes_self_signed(&self, der: &CertificateDer<'_>, certificate: &Certificate<'_>) -> bool {
        self.authorities.contains(der) || (self.allow_self_signed && certificate.is_self_signed())
    }
}

/// `verify_peer`: rustls's own verifier would also check the name, in its own
/// way.
#[derive(Debug)]
struct Verifier {
    /// `None` without `verify_peer`.
    trust: Option<Trust>,
    algorithms: WebPkiSupportedAlgorithms,
}

impl ServerCertVerifier for Verifier {
    fn verify_server_cert(
        &self,
        end_entity: &CertificateDer<'_>,
        intermediates: &[CertificateDer<'_>],
        _server_name: &ServerName<'_>,
        _ocsp_response: &[u8],
        now: UnixTime,
    ) -> Result<ServerCertVerified, Error> {
        if let Some(trust) = &self.trust {
            trust.check(end_entity, intermediates, self.algorithms, now)?;
        }
        Ok(ServerCertVerified::assertion())
    }

    /// Whether the other side has the key of its certificate, which OpenSSL
    /// checks without `verify_peer` too.
    fn verify_tls12_signature(
        &self,
        message: &[u8],
        cert: &CertificateDer<'_>,
        dss: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, Error> {
        let key = public_key(cert)?;
        let key = RawPublicKeyEntity::try_from(&key).map_err(|_| CertificateError::BadEncoding)?;
        let mut schemes = self.algorithms.mapping.iter();
        let algorithms = schemes.find(|(scheme, _)| *scheme == dss.scheme);
        let mut algorithms = algorithms
            .into_iter()
            .flat_map(|(_, algorithms)| *algorithms);
        if algorithms.any(|a| key.verify_signature(*a, message, dss.signature()).is_ok()) {
            return Ok(HandshakeSignatureValid::assertion());
        }
        Err(CertificateError::BadSignature.into())
    }

    fn verify_tls13_signature(
        &self,
        message: &[u8],
        cert: &CertificateDer<'_>,
        dss: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, Error> {
        verify_tls13_signature_with_raw_key(message, &public_key(cert)?, dss, &self.algorithms)
    }

    fn supported_verify_schemes(&self) -> Vec<SignatureScheme> {
        self.algorithms.supported_schemes()
    }
}

fn public_key(der: &[u8]) -> Result<SubjectPublicKeyInfoDer<'static>, CertificateError> {
    let certificate = Certificate::parse(der).ok_or(CertificateError::BadEncoding)?;
    Ok(certificate.public_key().to_vec().into())
}

#[cfg(test)]
mod tests {
    use rstest::rstest;

    use super::{TLS1, TLS1_1, TLS1_2, TLS1_3, version_range};

    /// From the `ClientHello` messages of PHP 8.4.27; its options 8 and 16
    /// are TLS 1.0 and 1.1, 32 and 64 are 1.2 and 1.3.
    #[rstest]
    #[case::any(120, 0, 0, TLS1, TLS1_3)]
    #[case::no_version(0, 0, 0, TLS1_3, TLS1_3)]
    #[case::no_version_but_a_lowest(0, 8, 0, TLS1, TLS1_3)]
    #[case::no_version_but_a_highest(0, 0, 32, TLS1_3, TLS1_3)]
    #[case::one_version(33, 0, 0, TLS1_2, TLS1_2)]
    #[case::versions_apart(73, 0, 0, TLS1, TLS1_3)]
    #[case::highest_above_the_method(33, 0, 64, TLS1_2, TLS1_3)]
    #[case::highest_below_the_method(33, 0, 16, TLS1_3, TLS1_3)]
    #[case::lowest_above_the_method(9, 16, 0, TLS1_3, TLS1_3)]
    #[case::lowest_below_the_method(65, 8, 0, TLS1, TLS1_3)]
    #[case::crossed(120, 32, 16, TLS1_3, TLS1_3)]
    #[case::lowest_of_two(120, 24, 0, TLS1_2, TLS1_3)]
    #[case::highest_of_two(120, 0, 24, TLS1, TLS1_1)]
    #[case::lowest_unknown(120, 1, 0, TLS1, TLS1_3)]
    #[case::highest_unknown(120, 0, 1, TLS1_3, TLS1_3)]
    #[case::lowest_too_high(120, 96, 0, TLS1_3, TLS1_3)]
    #[case::highest_negative(33, 0, -1, TLS1_3, TLS1_3)]
    fn versions(
        #[case] method: i64,
        #[case] min: i64,
        #[case] max: i64,
        #[case] lowest: i64,
        #[case] highest: i64,
    ) {
        assert_eq!(version_range(method, min, max), (lowest, highest));
    }
}
