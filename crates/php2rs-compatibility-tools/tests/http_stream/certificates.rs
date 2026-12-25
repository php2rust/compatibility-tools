//! The certificates of the recordings, as
//! `oracle/recorders/php_http_stream.php` makes them: new for each run, in a
//! directory that goes away with [`Certificates`]. Only the RSA keys are
//! files, as ring does not make any.

#![allow(
    clippy::unwrap_used,
    reason = "test helpers; a panic is a test failure"
)]

use std::path::PathBuf;
use std::{env, fs, process};

use php2rs_compatibility_tools::hash::{Output, hash};
use rcgen::{
    BasicConstraints, Certificate, CertificateParams, DistinguishedName, DnType, IsCa, Issuer,
    KeyPair, SanType, date_time_ymd,
};

const SERVER_KEY: &str = include_str!("data/server.key");
const CLIENT_KEY: &str = include_str!("data/client.key");
/// The key of the client with the passphrase `secret`.
const ENCRYPTED_KEY: &str = include_str!("data/client-encrypted.key");
/// A certificate of X.509 version 1 for `localhost`, with the key
/// `SERVER_KEY`, and its authority: rcgen makes only version 3.
const V1: &str = include_str!("data/v1.crt");
const V1_CA: &str = include_str!("data/v1-ca.crt");
/// `openssl x509 -subject_hash` of "CN=Test CA".
const CA_FILE: &str = "capath/3387b84d.0";

/// The extension of a certificate.
enum Extension<'a> {
    Authority,
    NoAuthority,
    /// `DNS:`, `IP:` and `email:` names.
    Names(&'a [&'a str]),
}

/// A certificate with its key and what it was made of.
struct Pair<'a> {
    certificate: Certificate,
    params: CertificateParams,
    key: &'a KeyPair,
}

impl Pair<'_> {
    fn pem(&self) -> String {
        self.certificate.pem() + &self.key.serialize_pem()
    }
}

/// The directory of the certificates.
pub struct Certificates {
    dir: PathBuf,
    /// `{md5}` and so on, with the fingerprints of `server.crt`.
    pub placeholders: Vec<(String, String)>,
}

impl Certificates {
    pub fn new() -> Self {
        let dir = env::temp_dir().join(format!("The module http_stream-{}", process::id()));
        fs::create_dir_all(dir.join("capath")).unwrap();
        fs::create_dir_all(dir.join("empty")).unwrap();
        let mut this = Self {
            dir,
            placeholders: Vec::new(),
        };
        this.make();
        this
    }

    /// The directory's path, `{dir}`.
    pub fn dir(&self) -> &str {
        self.dir.to_str().unwrap()
    }

    fn write(&self, name: &str, contents: &str) {
        fs::write(self.dir.join(name), contents).unwrap();
    }

    fn make(&mut self) {
        let ca_key = KeyPair::generate().unwrap();
        let server_key = KeyPair::from_pem(SERVER_KEY).unwrap();
        let client_key = KeyPair::from_pem(CLIENT_KEY).unwrap();
        let authority = Extension::Authority;
        let ca = self.sign("ca", "Test CA", &authority, &ca_key, None);
        self.sign("other-ca", "Other CA", &authority, &server_key, None);

        let names = ["DNS:localhost", "DNS:*.wild.test", "IP:127.0.0.1"];
        let names = Extension::Names(&names);
        let server = self.sign("server", "localhost", &names, &server_key, Some(&ca));
        for (name, common_name) in [
            ("cn-only", "cn.test"),
            ("wildcard-cn", "*.cn.test"),
            ("no-cn", ""),
        ] {
            let extension = Extension::NoAuthority;
            self.sign(name, common_name, &extension, &server_key, Some(&ca));
        }
        let localhost = Extension::Names(&["DNS:localhost"]);
        self.sign("self-signed", "localhost", &localhost, &server_key, None);
        self.sign("expired", "localhost", &localhost, &server_key, Some(&ca));
        let names = [
            "DNS:f*.part.test",
            "DNS:a.*.mid.test",
            "DNS:*.top",
            "DNS:*b.two.test",
            "IP:::1",
        ];
        let names = Extension::Names(&names);
        self.sign("wildcards", "localhost", &names, &server_key, Some(&ca));
        let names = Extension::Names(&["email:a@b.test"]);
        self.sign("email-san", "localhost", &names, &server_key, Some(&ca));

        let name = "Test Intermediate";
        let intermediate = self.sign("intermediate", name, &authority, &client_key, Some(&ca));
        let issuer = Some(&intermediate);
        let leaf = self.sign("leaf", "localhost", &localhost, &server_key, issuer);
        self.write("chain.pem", &(leaf.pem() + &intermediate.certificate.pem()));

        let extension = Extension::NoAuthority;
        let client = self.sign("client", "client.test", &extension, &client_key, Some(&ca));
        self.write("client-encrypted.key", ENCRYPTED_KEY);
        let encrypted = client.certificate.pem() + ENCRYPTED_KEY;
        self.write("client-encrypted.pem", &encrypted);

        self.write("garbage.pem", "garbage\n");
        self.write("v1-ca.crt", V1_CA);
        self.write("v1.pem", &(V1.to_owned() + SERVER_KEY));
        self.write(CA_FILE, &ca.certificate.pem());
        self.placeholders = fingerprints(server.certificate.der());
    }

    /// Writes the files `name`.crt, .key and .pem. Without an issuer the
    /// certificate signs itself; `common_name` `""` is a subject without one.
    fn sign<'a>(
        &self,
        name: &str,
        common_name: &str,
        extension: &Extension<'_>,
        key: &'a KeyPair,
        issuer: Option<&Pair<'_>>,
    ) -> Pair<'a> {
        let mut subject = DistinguishedName::new();
        if common_name.is_empty() {
            subject.push(DnType::OrganizationName, "Test");
        } else {
            subject.push(DnType::CommonName, common_name);
        }
        // Without other dates it is valid from 1975 to 4096
        let mut params = CertificateParams::default();
        params.distinguished_name = subject;
        if name == "expired" {
            params.not_after = date_time_ymd(2020, 1, 1);
        }
        match extension {
            Extension::Authority => params.is_ca = IsCa::Ca(BasicConstraints::Unconstrained),
            Extension::NoAuthority => params.is_ca = IsCa::ExplicitNoCa,
            Extension::Names(names) => {
                params.subject_alt_names = names.iter().map(|name| alternative(name)).collect();
            }
        }
        let certificate = match issuer {
            None => params.self_signed(key),
            Some(issuer) => params.signed_by(key, &Issuer::from_params(&issuer.params, issuer.key)),
        };
        let pair = Pair {
            certificate: certificate.unwrap(),
            params,
            key,
        };
        self.write(&format!("{name}.crt"), &pair.certificate.pem());
        self.write(&format!("{name}.key"), &key.serialize_pem());
        self.write(&format!("{name}.pem"), &pair.pem());
        pair
    }
}

impl Drop for Certificates {
    fn drop(&mut self) {
        // What stays behind is in the system's directory for such files
        let _ = fs::remove_dir_all(&self.dir);
    }
}

fn alternative(name: &str) -> SanType {
    let (kind, name) = name.split_once(':').unwrap();
    match kind {
        "DNS" => SanType::DnsName(name.try_into().unwrap()),
        "IP" => SanType::IpAddress(name.parse().unwrap()),
        "email" => SanType::Rfc822Name(name.try_into().unwrap()),
        other => panic!("{other}"),
    }
}

fn fingerprints(certificate: &[u8]) -> Vec<(String, String)> {
    let fingerprints = ["md5", "sha1", "sha256"].into_iter().flat_map(|algorithm| {
        let digest = hash(algorithm.as_bytes(), certificate, Output::Hex).unwrap();
        let digest = digest.to_string_lossy().into_owned();
        let name = format!("{{{algorithm}}}");
        [(name.to_uppercase(), digest.to_uppercase()), (name, digest)]
    });
    fingerprints.collect()
}
