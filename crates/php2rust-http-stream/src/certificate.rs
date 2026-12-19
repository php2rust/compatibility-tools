//! Certificates: `OpenSSLCertificate`, which `capture_peer_cert` puts in the
//! context, and what PHP and OpenSSL ask of a certificate beyond its chain.
//!
//! What cannot be read counts against the certificate.

use std::fmt::Write as _;

use php2rust_hash::{Output, hash};
use php2rust_value::{PhpArray, PhpObject, Value};
use x509_parser::asn1_rs::Tag;
use x509_parser::certificate::X509Certificate;
use x509_parser::extensions::GeneralName;
use x509_parser::prelude::FromDer as _;
use x509_parser::time::ASN1Time;
use x509_parser::x509::{RelativeDistinguishedName, X509Name};

/// The digests for `peer_fingerprint`.
const DIGESTS: [&str; 6] = ["md5", "sha1", "sha224", "sha256", "sha384", "sha512"];

/// PHP's class `OpenSSLCertificate`, with the certificate's DER bytes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OpenSslCertificate {
    der: Vec<u8>,
}

impl OpenSslCertificate {
    pub(crate) fn value(der: &[u8]) -> Value {
        Value::new_object(Self { der: der.to_vec() })
    }

    /// The certificate in DER.
    pub fn der(&self) -> &[u8] {
        &self.der
    }
}

impl PhpObject for OpenSslCertificate {
    fn class(&self) -> &'static str {
        "OpenSSLCertificate"
    }

    fn properties(&self) -> PhpArray {
        PhpArray::new()
    }
}

/// A host or an address among a certificate's alternative names.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AlternativeName<'a> {
    Host(&'a [u8]),
    Address(&'a [u8]),
    /// One that cannot be read, and so names nothing.
    Unreadable,
}

/// A certificate that has been read.
pub struct Certificate<'a>(X509Certificate<'a>);

impl<'a> Certificate<'a> {
    pub fn parse(der: &'a [u8]) -> Option<Self> {
        let (rest, certificate) = X509Certificate::from_der(der).ok()?;
        rest.is_empty().then_some(Self(certificate))
    }

    /// The hosts and addresses among the alternative names.
    pub fn alternative_names(&self) -> Vec<AlternativeName<'_>> {
        let names = match self.0.subject_alternative_name() {
            Ok(Some(extension)) => &extension.value.general_names,
            Ok(None) => return Vec::new(),
            Err(_) => return vec![AlternativeName::Unreadable],
        };
        let names = names.iter().filter_map(|name| match name {
            GeneralName::DNSName(name) => Some(AlternativeName::Host(name.as_bytes())),
            GeneralName::IPAddress(address) => Some(AlternativeName::Address(address)),
            GeneralName::Invalid(..) => Some(AlternativeName::Unreadable),
            _ => None,
        });
        names.collect()
    }

    /// The first common name of the subject.
    pub fn common_name(&self) -> Option<&[u8]> {
        let mut names = self.0.subject().iter_common_name();
        names.next().map(|name| name.as_slice())
    }

    /// Whether the dates include `now`, in seconds.
    pub fn is_valid_at(&self, now: i64) -> bool {
        ASN1Time::from_timestamp(now).is_ok_and(|now| self.0.validity().is_valid_at(now))
    }

    pub fn is_expired_at(&self, now: i64) -> bool {
        self.0.validity().not_after.timestamp() < now
    }

    /// Whether the certificate names itself as its issuer.
    pub fn is_self_issued(&self) -> bool {
        self.0.subject().as_raw() == self.0.issuer().as_raw()
    }

    /// Whether its own key has signed the certificate.
    pub fn is_self_signed(&self) -> bool {
        self.is_self_issued() && self.0.verify_signature(None).is_ok()
    }

    /// Whether a server may use it.
    pub fn is_for_servers(&self) -> bool {
        self.0
            .extended_key_usage()
            .is_ok_and(|usage| usage.is_none_or(|usage| usage.value.server_auth || usage.value.any))
    }

    /// Whether it may sign the certificates of servers at `now`.
    pub fn is_authority_at(&self, now: i64) -> bool {
        let constraints = self.0.basic_constraints();
        let usage = self.0.key_usage();
        constraints.is_ok_and(|constraints| constraints.is_some_and(|c| c.value.ca))
            && usage.is_ok_and(|usage| usage.is_none_or(|usage| usage.value.key_cert_sign()))
            && self.is_for_servers()
            && self.is_valid_at(now)
    }

    /// How many other authorities may be below this one.
    pub fn path_length(&self) -> Option<u32> {
        let constraints = self.0.basic_constraints().ok().flatten()?;
        constraints.value.path_len_constraint
    }

    /// The public key, as `SubjectPublicKeyInfo`.
    pub fn public_key(&self) -> &[u8] {
        self.0.public_key().raw
    }

    /// The name of its file in a `capath`, without the number after the dot.
    pub fn file_stem(&self) -> Option<String> {
        subject_hash(self.0.subject()).map(|hash| format!("{hash:08x}"))
    }
}

/// OpenSSL's `X509_NAME_hash()`: the start of the SHA-1 of the subject, with
/// each text in lower case and with single spaces.
///
/// `None` for names with other types of text or with several values in a
/// part, which were not recorded.
fn subject_hash(subject: &X509Name<'_>) -> Option<u32> {
    let parts: Option<Vec<Vec<u8>>> = subject.iter_rdn().map(canonical_part).collect();
    let digest = hash(b"sha1", &parts?.concat(), Output::Binary).ok()?;
    let start = digest.as_bytes().first_chunk()?;
    Some(u32::from_le_bytes(*start))
}

fn canonical_part(part: &RelativeDistinguishedName<'_>) -> Option<Vec<u8>> {
    const OBJECT_IDENTIFIER: u8 = 0x06;
    const UTF8_STRING: u8 = 0x0c;
    const SEQUENCE: u8 = 0x30;
    const SET: u8 = 0x31;
    let mut values = part.iter();
    let value = values.next().filter(|_| values.next().is_none())?;
    let text = value.attr_value();
    let is_text = matches!(
        text.tag(),
        Tag::Utf8String | Tag::PrintableString | Tag::Ia5String
    );
    if !is_text {
        return None;
    }
    let words = value.as_slice().split(u8::is_ascii_whitespace);
    let words: Vec<_> = words
        .filter(|word| !word.is_empty())
        .map(<[u8]>::to_ascii_lowercase)
        .collect();
    let name = [
        element(OBJECT_IDENTIFIER, value.attr_type().as_bytes())?,
        element(UTF8_STRING, &words.join(&b' '))?,
    ];
    element(SET, &element(SEQUENCE, &name.concat())?)
}

/// A DER element of at most 65535 bytes.
fn element(tag: u8, contents: &[u8]) -> Option<Vec<u8>> {
    let [high, low] = u16::try_from(contents.len()).ok()?.to_be_bytes();
    let mut element = vec![tag];
    match (high, low) {
        (0, ..=0x7f) => element.push(low),
        (0, _) => element.extend([0x81, low]),
        _ => element.extend([0x82, high, low]),
    }
    element.extend(contents);
    Some(element)
}

/// Whether PHP's OpenSSL has this digest, as far as it was recorded.
pub fn is_digest(algorithm: &str) -> bool {
    DIGESTS
        .iter()
        .any(|digest| digest.eq_ignore_ascii_case(algorithm))
}

/// Whether the digest of the certificate `der` is `expected`, in hexadecimal.
pub fn has_fingerprint(der: &[u8], algorithm: &str, expected: &[u8]) -> bool {
    let algorithm = algorithm.to_ascii_lowercase();
    is_digest(&algorithm)
        && hash(algorithm.as_bytes(), der, Output::Binary).is_ok_and(|digest| {
            let hex = digest
                .as_bytes()
                .iter()
                .fold(String::new(), |mut hex, byte| {
                    // Writing to a string does not fail
                    let _ = write!(hex, "{byte:02x}");
                    hex
                });
            hex.as_bytes().eq_ignore_ascii_case(expected)
        })
}

#[cfg(test)]
#[allow(
    clippy::unwrap_used,
    reason = "test helpers; a panic is a test failure"
)]
mod tests {
    use rcgen::{CertificateParams, DistinguishedName, DnType, KeyPair};
    use rstest::rstest;

    use super::Certificate;

    /// From `openssl x509 -subject_hash`.
    #[rstest]
    #[case::common_name(&[(DnType::CommonName, "Test CA")], "3387b84d")]
    #[case::spaces_and_case(
        &[
            (DnType::CountryName, "DE"),
            (DnType::OrganizationName, "Some  Example Org "),
            (DnType::CommonName, "Root X1"),
        ],
        "7a78e415"
    )]
    fn file_stem(#[case] subject: &[(DnType, &str)], #[case] expected: &str) {
        let mut params = CertificateParams::default();
        params.distinguished_name = DistinguishedName::new();
        for (kind, text) in subject {
            params.distinguished_name.push(kind.clone(), *text);
        }
        let certificate = params.self_signed(&KeyPair::generate().unwrap()).unwrap();
        let certificate = Certificate::parse(certificate.der()).unwrap();
        assert_eq!(certificate.file_stem().as_deref(), Some(expected));
    }
}
