//! `fopen()` of a URL: connections, requests and redirects.

use std::mem;
use std::net::TcpStream;

use crate::http_stream::context::{Options, Wait};
use crate::http_stream::events::Events;
use crate::http_stream::failure::{Failure, warn};
use crate::http_stream::head::{Head, Reading};
use crate::http_stream::ini::ini;
use crate::http_stream::notification::{Notification, Notifier, NotifyCode};
use crate::http_stream::reader::Reader;
use crate::http_stream::request::{self, Request};
use crate::http_stream::stream::HttpStream;
use crate::http_stream::tls::{Refused, Tls};
use crate::http_stream::transport::{Link, Received, connect};
use crate::http_stream::url::{Proxy, ProxyTls, Target, masked};
use crate::value::dateparse::Unsupported;
use crate::value::ops::to_int;
use crate::value::path::to_path;
use crate::value::stream::{
    Resource, StreamError, register_context_opener, stream_context_get_default,
    stream_context_get_options, stream_context_set_options,
};
use crate::value::{PhpArray, Thrown};

/// How many requests PHP makes without the option `max_redirects`.
const MAX_REQUESTS: i64 = 20;

/// PHP's `STREAM_CRYPTO_METHOD_SSLv23_CLIENT`, the method behind a proxy: TLS
/// 1.0 to 1.2, whatever `crypto_method` says.
const TUNNEL_METHOD: i64 = 57;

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
    let mut opening = Opening {
        context: &context,
        options: &options,
        http: Options::new(&options, "http"),
        events: Events::new(notifier.cloned()),
    };
    let opened = opening.open(url, mode);
    if let Some(thrown) = opening.events.take_thrown() {
        return Err(StreamError::Thrown(thrown));
    }
    match opened {
        Ok(stream) => {
            // PHP gives the stream the context it was opened with.
            let resource = Resource::custom(stream);
            stream_context_set_options(&resource, &options).map_err(StreamError::Thrown)?;
            Ok(Some(resource))
        }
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

/// Makes `crate::value::stream::fopen()` and `fopen_with_context()` open
/// `http://` and `https://` URLs with this crate. They have no place for a
/// notification callback: for one, call [`fopen()`].
pub fn register() {
    for scheme in ["http", "https"] {
        register_context_opener(scheme, |url, mode, context| fopen(url, mode, context, None));
    }
}

/// One call of `fopen()`.
struct Opening<'a> {
    context: &'a Resource,
    options: &'a PhpArray,
    http: Options<'a>,
    /// Those of the connection too, while there is none.
    events: Events,
}

impl Opening<'_> {
    fn open(&mut self, url: &[u8], mode: &[u8]) -> Result<HttpStream, Failure> {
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
            auto_decode: self.http.truthy("auto_decode", true),
            ignore_errors: self.http.truthy("ignore_errors", false),
        };

        let mut request = Request::new(self.http);
        let mut wrapper_data = Vec::new();
        let mut sizes = Vec::new();
        loop {
            let mut reader = self.send(&request, &target)?;
            let head = reading.head(&mut reader, &mut wrapper_data);
            let head = head.inspect_err(|_| self.events = mem::take(&mut reader.events))?;
            sizes.push(head.size);
            let Some(location) = redirect(&head).filter(|_| follows) else {
                if head.is_chunked {
                    reader.dechunk();
                }
                // PHP opens the stream of a redirect within the one before,
                // and each of them tells of the body.
                for &size in sizes.iter().rev() {
                    reader.start(size);
                }
                reader.finish(())?;
                return Ok(HttpStream::new(reader, wrapper_data, mode, url));
            };
            self.events = mem::take(&mut reader.events);
            drop(reader);
            self.events.notify(&Notification::with_message(
                NotifyCode::Redirected,
                location,
            ));
            if i64::try_from(sizes.len()).unwrap_or(i64::MAX) >= max_requests {
                return Err(Failure::reason("Redirection limit reached, aborting"));
            }
            let next = target.redirect(location)?;
            request = request.redirected(head.code, &target, &next);
            target = next;
        }
    }

    /// Connects and sends the request.
    fn send(&mut self, request: &Request, target: &Target) -> Result<Reader, Failure> {
        let timeout = self.http.float("timeout");
        let wait = Wait::from_seconds(timeout.unwrap_or_else(|| ini().default_socket_timeout));
        let mut request = request.clone();
        let mut link = self.connect(&mut request, target, wait)?;
        self.events.notify(&Notification::new(NotifyCode::Connect));
        let bytes = request.bytes(target, &mut self.events);
        // After an error PHP reads all the same: the answer may be there.
        let _ = link.write(&bytes);
        Ok(Reader::new(link, wait, mem::take(&mut self.events)))
    }

    /// The connection for the request, which loses the header that only the
    /// proxy gets.
    fn connect(
        &mut self,
        request: &mut Request,
        target: &Target,
        wait: Wait,
    ) -> Result<Link, Failure> {
        let socket = Options::new(self.options, "socket");
        let Some(proxy) = request::proxy(self.http) else {
            let tcp = connect(
                "fopen",
                &target.host,
                target.port,
                wait,
                socket,
                &mut self.events,
            )?;
            return if target.https {
                self.encrypt(tcp, &target.host, None, wait)
            } else {
                Ok(Link::Plain(tcp))
            };
        };

        let proxy = Proxy::parse(proxy)?;
        let tcp = connect(
            "fopen",
            &proxy.host,
            proxy.port,
            wait,
            socket,
            &mut self.events,
        )?;
        let mut link = match proxy.tls {
            None => Link::Plain(tcp),
            Some(ProxyTls::Any) => self.encrypt(tcp, &proxy.host, None, wait)?,
            Some(ProxyTls::Method(method)) => self.encrypt(tcp, &proxy.host, Some(method), wait)?,
        };
        if !target.https {
            return Ok(link);
        }
        let encrypted = if self.tunnel(&mut link, request, target, wait) {
            match link {
                Link::Plain(tcp) => {
                    self.try_encrypt(tcp, &target.host, Some(TUNNEL_METHOD), wait)?
                }
                Link::Tls(_) => {
                    let message = b"SSL/TLS already set-up for this stream";
                    self.events.warn_in("fopen", message);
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
        &mut self,
        tcp: TcpStream,
        host: &[u8],
        method: Option<i64>,
        wait: Wait,
    ) -> Result<Link, Failure> {
        if let Some(link) = self.try_encrypt(tcp, host, method, wait)? {
            return Ok(link);
        }
        self.events.warn_in("fopen", b"Failed to enable crypto");
        Err(Failure::reason("operation failed"))
    }

    /// TLS over `tcp`: `None` when it failed, after the warnings of TLS.
    fn try_encrypt(
        &self,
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
        match self.events.run(|| tls.connect(tcp)) {
            Ok(stream) => Ok(Some(Link::Tls(stream))),
            Err(Refused::Failed) => Ok(None),
            Err(Refused::Thrown(thrown)) => Err(thrown.into()),
            Err(Refused::Unsupported(what)) => Err(Failure::Unsupported(what)),
        }
    }

    /// Asks the proxy for a connection to `target`; whether its answer has
    /// an end. PHP does not look at the status.
    fn tunnel(
        &mut self,
        link: &mut Link,
        request: &mut Request,
        target: &Target,
        wait: Wait,
    ) -> bool {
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
                        return true;
                    }
                }
                // The handshake will tell.
                Received::Nothing => return true,
                Received::End | Received::Reset => {
                    self.events
                        .notify(&Notification::new(NotifyCode::Completed));
                    return false;
                }
            }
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
