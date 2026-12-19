//! `fopen()` of a URL: connections, requests and redirects.

use std::net::TcpStream;

use php2rust_value::dateparse::Unsupported;
use php2rust_value::ops::to_int;
use php2rust_value::path::to_path;
use php2rust_value::stream::{
    Resource, StreamError, register_context_opener, stream_context_get_default,
    stream_context_get_options,
};
use php2rust_value::{PhpArray, Thrown};

use crate::context::{Options, Wait};
use crate::failure::{Failure, warn};
use crate::head::{Head, Reading};
use crate::ini::ini;
use crate::notification::{Notification, Notifier, NotifyCode};
use crate::reader::Reader;
use crate::request::Request;
use crate::stream::HttpStream;
use crate::tls::{Refused, Tls};
use crate::transport::{Link, Received, connect};
use crate::url::{Proxy, ProxyTls, Target, masked};

/// How many requests PHP makes without the option `max_redirects`.
const MAX_REQUESTS: i64 = 20;

/// `fopen($url, $mode, false, $context)`, with the context's parameter
/// `notification`. `Ok(None)` is PHP's `false`, after its warnings.
///
/// # Errors
///
/// What the callback or an error handler throws, PHP's `TypeError` for a
/// resource that is not a context, and [`StreamError::Unsupported`] for a
/// redirect to `ftp://` and a proxy that is neither TCP nor TLS.
pub fn fopen(
    url: &[u8],
    mode: &[u8],
    context: Option<&Resource>,
    notifier: Option<&Notifier>,
) -> Result<Option<Resource>, StreamError> {
    let context = context.cloned().unwrap_or_else(stream_context_get_default);
    let options = stream_context_get_options(&context).map_err(|_| {
        Thrown::new(
            "TypeError",
            "fopen(): supplied resource is not a valid Stream-Context resource",
            0,
        )
    })?;
    let opening = Opening {
        context: &context,
        options: &options,
        http: Options::new(&options, "http"),
        notifier,
    };
    match opening.open(url, mode) {
        Ok(stream) => Ok(Some(Resource::custom(stream))),
        Err(Failure::Reason(reason)) => {
            let message = [
                b"fopen(".as_slice(),
                &masked(url),
                b"): Failed to open stream: ",
                reason.as_bytes(),
            ]
            .concat();
            warn(message)?;
            Ok(None)
        }
        Err(Failure::Thrown(thrown)) => Err(StreamError::Thrown(thrown)),
        Err(Failure::Unsupported(what)) => Err(StreamError::Unsupported(Unsupported(what))),
    }
}

/// Makes `php2rust_value::stream::fopen()` and `fopen_with_context()` open
/// `http://` and `https://` URLs with this crate. They have no place for a
/// notification callback: for one, call [`fopen()`].
pub fn register() {
    for scheme in ["http", "https"] {
        register_context_opener(scheme, |url, mode, context| fopen(url, mode, context, None));
    }
}

/// One call of `fopen()`.
#[derive(Clone, Copy)]
struct Opening<'a> {
    context: &'a Resource,
    options: &'a PhpArray,
    http: Options<'a>,
    notifier: Option<&'a Notifier>,
}

impl Opening<'_> {
    fn open(self, url: &[u8], mode: &[u8]) -> Result<HttpStream, Failure> {
        if !url.windows(3).any(|window| window == b"://") {
            return Err(local_file(url, mode));
        }
        let mut target = Target::parse(url).ok_or_else(|| Failure::reason("operation failed"))?;
        if is_writable(mode) {
            return Err(Failure::reason(
                "HTTP wrapper does not support writeable connections",
            ));
        }
        let follows = self.http.truthy("follow_location", true);
        let max_requests = self.http.get("max_redirects").map_or(MAX_REQUESTS, to_int);
        let reading = Reading {
            notifier: self.notifier,
            auto_decode: self.http.truthy("auto_decode", true),
            ignore_errors: self.http.truthy("ignore_errors", false),
        };

        let mut request = Request::new(self.http);
        let mut wrapper_data = Vec::new();
        let mut sizes = Vec::new();
        loop {
            let mut reader = self.send(&request, &target)?;
            let head = reading.head(&mut reader, &mut wrapper_data)?;
            sizes.push(head.size);
            let Some(location) = redirect(&head).filter(|_| follows) else {
                if head.is_chunked {
                    reader.dechunk();
                }
                // PHP opens the stream of a redirect within the one before,
                // and each of them tells of the body.
                for &size in sizes.iter().rev() {
                    reader.start(size)?;
                }
                return Ok(HttpStream::new(reader, wrapper_data, mode, url));
            };
            drop(reader);
            self.notify(&Notification::with_message(
                NotifyCode::Redirected,
                location,
            ))?;
            if i64::try_from(sizes.len()).unwrap_or(i64::MAX) >= max_requests {
                return Err(Failure::reason("Redirection limit reached, aborting"));
            }
            let next = target.redirect(location)?;
            request = request.redirected(head.code, &target, &next);
            target = next;
        }
    }

    /// Connects and sends the request.
    fn send(self, request: &Request, target: &Target) -> Result<Reader, Failure> {
        let timeout = self.http.float("timeout");
        let wait = Wait::from_seconds(timeout.unwrap_or_else(|| ini().default_socket_timeout));
        let mut request = request.clone();
        let mut link = self.connect(&mut request, target, wait)?;
        self.notify(&Notification::new(NotifyCode::Connect))?;
        let bytes = request.bytes(target, self.notifier)?;
        // After an error PHP reads all the same: the answer may be there.
        let _ = link.write(&bytes);
        Ok(Reader::new(link, wait, self.notifier.cloned()))
    }

    /// The connection for the request, which loses the header that only the
    /// proxy gets.
    fn connect(self, request: &mut Request, target: &Target, wait: Wait) -> Result<Link, Failure> {
        let socket = Options::new(self.options, "socket");
        let Some(proxy) = self.http.string("proxy").filter(|proxy| !proxy.is_empty()) else {
            let tcp = connect("fopen", &target.host, target.port, wait, socket)?;
            return if target.https {
                self.encrypt(tcp, &target.host, None, wait)
            } else {
                Ok(Link::Plain(tcp))
            };
        };

        let proxy = Proxy::parse(proxy)?;
        let tcp = connect("fopen", &proxy.host, proxy.port, wait, socket)?;
        let mut link = match proxy.tls {
            None => Link::Plain(tcp),
            Some(ProxyTls::Any) => self.encrypt(tcp, &proxy.host, None, wait)?,
            Some(ProxyTls::Method(method)) => self.encrypt(tcp, &proxy.host, Some(method), wait)?,
        };
        if !target.https {
            return Ok(link);
        }
        let encrypted = if self.tunnel(&mut link, request, target, wait)? {
            match link {
                Link::Plain(tcp) => self.try_encrypt(tcp, &target.host, None, wait)?,
                Link::Tls(_) => {
                    warn("fopen(): SSL/TLS already set-up for this stream")?;
                    None
                }
            }
        } else {
            None
        };
        encrypted.ok_or_else(|| Failure::reason("Cannot connect to HTTPS server through proxy"))
    }

    /// TLS over `tcp`.
    fn encrypt(
        self,
        tcp: TcpStream,
        host: &[u8],
        method: Option<i64>,
        wait: Wait,
    ) -> Result<Link, Failure> {
        if let Some(link) = self.try_encrypt(tcp, host, method, wait)? {
            return Ok(link);
        }
        warn("fopen(): Failed to enable crypto")?;
        Err(Failure::reason("operation failed"))
    }

    /// TLS over `tcp`: `None` when it failed, after the warnings of TLS.
    fn try_encrypt(
        self,
        tcp: TcpStream,
        host: &[u8],
        method: Option<i64>,
        wait: Wait,
    ) -> Result<Option<Link>, Failure> {
        let tls = Tls {
            context: self.context,
            ssl: Options::new(self.options, "ssl"),
            host,
            method,
            wait,
            function: "fopen",
        };
        match tls.connect(tcp) {
            Ok(stream) => Ok(Some(Link::Tls(stream))),
            Err(Refused::Failed) => Ok(None),
            Err(Refused::Thrown(thrown)) => Err(thrown.into()),
            Err(Refused::Unsupported(what)) => Err(Failure::Unsupported(what)),
        }
    }

    /// Asks the proxy for a connection to `target`; whether its answer has
    /// an end. PHP does not look at the status.
    fn tunnel(
        self,
        link: &mut Link,
        request: &mut Request,
        target: &Target,
        wait: Wait,
    ) -> Result<bool, Thrown> {
        let mut bytes = [
            b"CONNECT ".as_slice(),
            &target.authority(),
            b" HTTP/1.0\r\n",
        ]
        .concat();
        if let Some(line) = request.take_proxy_authorization() {
            bytes.extend(line);
            bytes.extend_from_slice(b"\r\n");
        }
        bytes.extend_from_slice(b"\r\n");
        // After an error the read finds the end.
        let _ = link.write(&bytes);

        let mut answer = Vec::new();
        loop {
            match link.read(wait) {
                Received::Bytes(bytes) => {
                    answer.extend(bytes);
                    let mut lines = answer.split_inclusive(|&byte| byte == b'\n');
                    if lines.any(|line| matches!(line, b"\n" | b"\r\n")) {
                        return Ok(true);
                    }
                }
                // The handshake will tell.
                Received::Nothing => return Ok(true),
                Received::End | Received::Reset => {
                    self.notify(&Notification::new(NotifyCode::Completed))?;
                    return Ok(false);
                }
            }
        }
    }

    fn notify(self, notification: &Notification) -> Result<(), Thrown> {
        match self.notifier {
            Some(notifier) => notifier.call(notification),
            None => Ok(()),
        }
    }
}

/// A name without `://` is a file for PHP, which this crate does not open.
fn local_file(name: &[u8], mode: &[u8]) -> Failure {
    if is_writable(mode) || to_path(name).is_none_or(|path| path.exists()) {
        let name = String::from_utf8_lossy(name);
        return Failure::Unsupported(format!("the local file {name}"));
    }
    Failure::reason("No such file or directory")
}

fn is_writable(mode: &[u8]) -> bool {
    mode.iter().any(|byte| b"awxc+".contains(byte))
}

/// Where an answer sends the request, when its status is a redirect's.
fn redirect(head: &Head) -> Option<&[u8]> {
    matches!(head.code, 300..=303 | 307 | 308)
        .then_some(head.location.as_deref())
        .flatten()
}
