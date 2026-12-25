//! The URLs of requests, proxies and redirects.

use crate::http_stream::failure::Failure;
use crate::value::PhpString;
use crate::value::url::{Url, parse_url, urldecode};

/// A URL of the wrapper.
#[derive(Debug, Clone)]
pub struct Target {
    /// The URL as it was given.
    pub text: Vec<u8>,
    pub https: bool,
    /// The host as written, with the brackets of an IPv6 address.
    pub host: Vec<u8>,
    pub port: u16,
    /// `user:password`, decoded, when the URL has a user.
    pub credentials: Option<Vec<u8>>,
    path: Option<Vec<u8>>,
    query: Option<Vec<u8>>,
}

impl Target {
    /// `None` for a URL PHP cannot take apart.
    pub fn parse(text: &[u8]) -> Option<Self> {
        let Url {
            scheme,
            host,
            port,
            user,
            pass,
            path,
            query,
            ..
        } = parse_url(text)?;
        let https = scheme?.eq_ignore_ascii_case(b"https");
        let port = match port {
            Some(port) => u16::try_from(port).ok()?,
            None => default_port(https),
        };
        let credentials = user.map(|user| {
            let pass = pass.unwrap_or_default();
            [urldecode(&user).as_slice(), b":", &urldecode(&pass)].concat()
        });
        Some(Self {
            text: text.to_vec(),
            https,
            host: host?,
            port,
            credentials,
            path,
            query,
        })
    }

    /// The header `Host`: without the scheme's own port.
    pub fn host_header(&self) -> Vec<u8> {
        if self.port == default_port(self.https) || self.port == 0 {
            self.host.clone()
        } else {
            self.authority()
        }
    }

    /// `host:port`.
    pub fn authority(&self) -> Vec<u8> {
        let port = self.port.to_string();
        [self.host.as_slice(), b":", port.as_bytes()].concat()
    }

    /// The path and query, for the request line.
    pub fn path_and_query(&self) -> Vec<u8> {
        let mut out = self.path.clone().unwrap_or_else(|| b"/".to_vec());
        if let Some(query) = &self.query {
            out.push(b'?');
            out.extend_from_slice(query);
        }
        out
    }

    /// Whether a redirect to `other` stays on this server.
    pub fn same_server(&self, other: &Self) -> bool {
        self.https == other.https
            && self.port == other.port
            && self.host.eq_ignore_ascii_case(&other.host)
    }

    /// The URL that a `Location` means.
    pub fn redirect(&self, location: &[u8]) -> Result<Self, Failure> {
        let starts = |scheme: &[u8]| {
            location.len() > b"http://".len()
                && location
                    .get(..scheme.len())
                    .is_some_and(|start| start.eq_ignore_ascii_case(scheme))
        };
        if starts(b"ftp://") {
            return Err(Failure::Unsupported(format!(
                "a redirect to {}",
                String::from_utf8_lossy(location)
            )));
        }
        let url = if starts(b"http://") || starts(b"https://") {
            location.to_vec()
        } else {
            let scheme: &[u8] = if self.https { b"https://" } else { b"http://" };
            [scheme, &self.host_header(), &self.resolve(location)].concat()
        };
        Self::parse(&url).ok_or_else(|| {
            let message = [b"Invalid redirect URL! ".as_slice(), &url].concat();
            Failure::Reason(message.into())
        })
    }

    /// The path that a relative `Location` means: PHP puts it behind the
    /// directory of the old path and a slash.
    fn resolve(&self, location: &[u8]) -> Vec<u8> {
        if location.starts_with(b"/") {
            return location.to_vec();
        }
        let path = self.path.as_deref().unwrap_or_default();
        let directory = path
            .iter()
            .rposition(|&byte| byte == b'/')
            .map_or(&path[..0], |at| &path[..=at]);
        if location.len() <= 1 || directory.len() <= 1 {
            return [b"/", location].concat();
        }
        [directory, b"/", location].concat()
    }
}

const fn default_port(https: bool) -> u16 {
    if https { 443 } else { 80 }
}

/// The URL as PHP's messages show it: `...` for what could be credentials.
pub fn masked(url: &[u8]) -> Vec<u8> {
    let start = url
        .windows(3)
        .position(|window| window == b"://")
        .map(|at| at + 3);
    let Some(start) = start else {
        return url.to_vec();
    };
    match url[start..].iter().position(|&byte| byte == b'@') {
        Some(at) => [&url[..start], b"...", &url[start + at..]].concat(),
        None => url.to_vec(),
    }
}

/// How a proxy is reached.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Proxy {
    pub host: Vec<u8>,
    pub port: u16,
    pub tls: Option<ProxyTls>,
}

/// The TLS versions of a proxy's transport.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ProxyTls {
    /// `ssl` and `tls`: those of the context.
    Any,
    /// `tlsv1.2` and so on: a `STREAM_CRYPTO_METHOD_*_CLIENT`.
    Method(i64),
}

impl Proxy {
    /// The option `proxy`.
    pub fn parse(proxy: &[u8]) -> Result<Self, Failure> {
        let (scheme, address) = proxy
            .windows(3)
            .position(|window| window == b"://")
            .map_or((b"tcp".as_slice(), proxy), |at| {
                (&proxy[..at], &proxy[at + 3..])
            });
        let tls = match scheme {
            b"tcp" => None,
            b"ssl" | b"tls" => Some(ProxyTls::Any),
            b"tlsv1.0" => Some(ProxyTls::Method(9)),
            b"tlsv1.1" => Some(ProxyTls::Method(17)),
            b"tlsv1.2" => Some(ProxyTls::Method(33)),
            b"tlsv1.3" => Some(ProxyTls::Method(65)),
            b"udp" | b"unix" | b"udg" => {
                return Err(Failure::Unsupported(format!(
                    "a proxy on the transport {}",
                    String::from_utf8_lossy(scheme)
                )));
            }
            _ => {
                return Err(Failure::reason(message(
                    b"Unable to find the socket transport \"",
                    scheme,
                    b"\" - did you forget to enable it when you configured PHP?",
                )));
            }
        };
        let (host, port) = split_address(address)?;
        Ok(Self {
            host,
            port: port.ok_or_else(|| {
                Failure::reason(message(b"Failed to parse address \"", address, b"\""))
            })?,
            tls,
        })
    }
}

fn message(before: &[u8], text: &[u8], after: &[u8]) -> PhpString {
    [before, text, after].concat().into()
}

/// `host:port` or `[v6]:port`, with `None` for a missing port. A port that
/// is no number is 0, and what follows its digits is ignored.
pub fn split_address(address: &[u8]) -> Result<(Vec<u8>, Option<u16>), Failure> {
    let end = if address.starts_with(b"[") {
        let end = address.iter().position(|&byte| byte == b']');
        end.ok_or_else(|| {
            Failure::reason(message(b"Failed to parse IPv6 address \"", address, b"\""))
        })? + 1
    } else {
        address
            .iter()
            .position(|&byte| byte == b':')
            .unwrap_or(address.len())
    };
    let (host, rest) = address.split_at(end);
    let port = rest.strip_prefix(b":").map(|port| {
        port.iter()
            .map_while(|&byte| char::from(byte).to_digit(10))
            .fold(0_u16, |port, digit| {
                // What PHP's 16 bits keep of a larger number.
                let digit = u16::try_from(digit).unwrap_or_default();
                port.wrapping_mul(10).wrapping_add(digit)
            })
    });
    Ok((host.to_vec(), port))
}

#[cfg(test)]
mod tests {
    use rstest::rstest;

    use super::{Target, masked};

    /// From the recorded cases "redirect to".
    #[rstest]
    #[case::relative("http://h/dir/page?old=1", "next", "/dir//next")]
    #[case::from_the_top("http://h/x", "zz", "/zz")]
    #[case::from_two_slashes("http://h//x", "zz", "///zz")]
    #[case::one_byte("http://h/x/y", "z", "/z")]
    #[case::empty("http://h/x/y", "", "/")]
    #[case::other_scheme("http://h/dir/page", "gopher://h/x", "/dir//gopher://h/x")]
    fn redirect_path(#[case] from: &str, #[case] location: &str, #[case] path: &str) {
        let target = Target::parse(from.as_bytes()).unwrap();
        let next = target.redirect(location.as_bytes()).unwrap();
        assert_eq!(path.as_bytes(), next.path_and_query());
    }

    #[rstest]
    #[case::none("http://h/a", "http://h/a")]
    #[case::user("http://u:p@h/a", "http://...@h/a")]
    #[case::in_the_path("http://h/a@b", "http://...@b")]
    fn masked_urls(#[case] url: &str, #[case] shown: &str) {
        assert_eq!(shown.as_bytes(), masked(url.as_bytes()));
    }
}
