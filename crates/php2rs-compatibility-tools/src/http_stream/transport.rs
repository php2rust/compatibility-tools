//! The connection: TCP, or TLS over it.

use std::io::{self, ErrorKind, Read as _, Write as _};
use std::net::{IpAddr, SocketAddr, TcpStream, ToSocketAddrs as _};
use std::time::{Duration, Instant};

use socket2::{Domain, Protocol, Type};

use crate::http_stream::context::{Options, Wait};
use crate::http_stream::events::Events;
use crate::http_stream::failure::Failure;
use crate::http_stream::tls::TlsStream;
use crate::http_stream::url::split_address;

/// The bytes PHP asks for at once.
const CHUNK: usize = 8192;

/// How long a limit of 0 seconds waits for a connection.
const SHORTEST: Duration = Duration::from_millis(1);

/// What a read gives.
#[derive(Debug)]
pub enum Received {
    Bytes(Vec<u8>),
    /// The other side has closed the connection.
    End,
    /// The connection broke.
    Reset,
    /// Nothing in the time given.
    Nothing,
}

/// A socket whose reads can be given a time. [`Tls`](crate::http_stream::tls::Tls) works
/// over any of them.
pub trait Socket: io::Read + io::Write {
    /// Makes the reads wait as long as `wait` says.
    fn set_wait(&self, wait: Wait) -> io::Result<()>;
}

impl Socket for TcpStream {
    fn set_wait(&self, wait: Wait) -> io::Result<()> {
        self.set_nonblocking(wait == Wait::No)?;
        self.set_read_timeout(match wait {
            Wait::For(timeout) => Some(timeout),
            Wait::Forever | Wait::No => None,
        })
    }
}

/// An open connection.
#[derive(Debug)]
pub enum Link {
    Plain(TcpStream),
    Tls(Box<TlsStream<TcpStream>>),
}

impl Link {
    fn socket(&self) -> &TcpStream {
        match self {
            Self::Plain(socket) => socket,
            Self::Tls(tls) => tls.socket(),
        }
    }

    /// Makes the reads of the socket wait as long as `wait` says.
    fn prepare(&self, wait: Wait) -> io::Result<()> {
        self.socket().set_wait(wait)
    }

    /// Up to 8192 bytes.
    pub fn read(&mut self, wait: Wait) -> Received {
        if self.prepare(wait).is_err() {
            return Received::Reset;
        }
        let mut buffer = vec![0; CHUNK];
        let count = match self {
            Self::Plain(socket) => match retried(|| socket.read(&mut buffer)) {
                Ok(0) => return Received::End,
                Ok(count) => count,
                Err(error) if is_nothing(&error) => return Received::Nothing,
                Err(_) => return Received::Reset,
            },
            Self::Tls(tls) => match retried(|| tls.read(&mut buffer)) {
                Err(error) if is_nothing(&error) => return Received::Nothing,
                Ok(0) | Err(_) => return Received::End,
                Ok(count) => count,
            },
        };
        buffer.truncate(count);
        Received::Bytes(buffer)
    }

    /// Writes all of `data`.
    pub fn write(&mut self, data: &[u8]) -> io::Result<()> {
        self.prepare(Wait::Forever)?;
        match self {
            Self::Plain(socket) => socket.write_all(data),
            Self::Tls(tls) => {
                tls.write_all(data)?;
                tls.flush()
            }
        }
    }

    /// Whether the other side has closed the connection, without reading.
    pub fn is_closed(&mut self) -> bool {
        if self.prepare(Wait::No).is_err() {
            return true;
        }
        let mut byte = [0];
        match self {
            Self::Plain(socket) => match retried(|| socket.peek(&mut byte)) {
                Ok(count) => count == 0,
                Err(error) => !is_nothing(&error),
            },
            Self::Tls(tls) => match tls.peek() {
                Ok(has_data) => !has_data,
                Err(error) => !is_nothing(&error),
            },
        }
    }

    /// Whether the socket has bytes or its end, within `wait`.
    pub fn is_ready(&self, wait: Wait) -> bool {
        if let Self::Tls(tls) = self
            && tls.is_pending()
        {
            return true;
        }
        if self.prepare(wait).is_err() {
            return true;
        }
        match retried(|| self.socket().peek(&mut [0])) {
            Ok(_) => true,
            Err(error) => !is_nothing(&error),
        }
    }

    /// Ends the connection: over TLS with its closing message, which may
    /// not arrive any more.
    pub fn close(&mut self) {
        if let Self::Tls(tls) = self {
            tls.shutdown();
        }
    }
}

/// `call`, again after a signal.
fn retried(mut call: impl FnMut() -> io::Result<usize>) -> io::Result<usize> {
    loop {
        match call() {
            Err(error) if error.kind() == ErrorKind::Interrupted => {}
            result => return result,
        }
    }
}

/// Whether a read ended because its time was over.
pub fn is_nothing(error: &io::Error) -> bool {
    matches!(error.kind(), ErrorKind::WouldBlock | ErrorKind::TimedOut)
}

/// The system's text for an error, without Rust's "(os error 111)".
pub fn system_text(error: &io::Error) -> String {
    let text = error.to_string();
    match text.split_once(" (os error") {
        Some((text, _)) => text.to_owned(),
        None => text,
    }
}

/// Connects to the first address of `host` that answers, with the options
/// `bindto` and `tcp_nodelay`. The warnings name the PHP function `function`.
pub fn connect(
    function: &str,
    host: &[u8],
    port: u16,
    wait: Wait,
    options: Options<'_>,
    events: &mut Events,
) -> Result<TcpStream, Failure> {
    if host.starts_with(b"[") && !host.ends_with(b"]") {
        let address = [host, b":", port.to_string().as_bytes()].concat();
        // Fails: the address has no closing bracket
        split_address(&address)?;
    }
    let local = match options.get("bindto") {
        None => None,
        Some(_) => match options.string("bindto") {
            Some(address) => local_address(function, address, events),
            None => {
                return Err(Failure::reason(
                    "local_addr context option is not a string.",
                ));
            }
        },
    };
    let deadline = match wait {
        Wait::Forever => None,
        Wait::For(timeout) => Instant::now().checked_add(timeout),
        Wait::No => Instant::now().checked_add(SHORTEST),
    };

    let mut reason = String::new();
    for address in addresses(function, host, port, events)? {
        let left = deadline.map(|end| end.saturating_duration_since(Instant::now()));
        match connect_to(function, address, local.as_ref(), left, events) {
            Ok(socket) => {
                if options.truthy("tcp_nodelay", false) {
                    // Only a matter of speed.
                    let _ = socket.set_nodelay(true);
                }
                return Ok(socket);
            }
            Err(error) if error.kind() == ErrorKind::TimedOut => {
                "Connection timed out".clone_into(&mut reason);
            }
            Err(error) => reason = system_text(&error),
        }
    }
    Err(Failure::reason(reason))
}

/// Where the socket is bound before it connects, and the option's text.
struct Local {
    address: SocketAddr,
    text: String,
}

/// The option `bindto`: `None` when it has no address, after PHP's warning
/// unless only a bracket is missing.
fn local_address(function: &str, text: &[u8], events: &mut Events) -> Option<Local> {
    let (host, port) = split_address(text).ok()?;
    let host = String::from_utf8_lossy(&host).into_owned();
    let Some(ip) = ip_address(&host) else {
        events.warn_in(function, format!("Invalid IP Address: {host}").as_bytes());
        return None;
    };
    let port = port.unwrap_or_default();
    Some(Local {
        address: SocketAddr::new(ip, port),
        text: format!("{host}:{port}"),
    })
}

/// An IP address, also one that leaves out bytes (`0`, `127.1`).
fn ip_address(host: &str) -> Option<IpAddr> {
    let host = without_brackets(host);
    if let Ok(ip) = host.parse() {
        return Some(ip);
    }
    let is_number = !host.is_empty() && host.bytes().all(|b| b.is_ascii_digit() || b == b'.');
    let mut found = is_number.then(|| (host, 0).to_socket_addrs().ok())??;
    found.next().map(|address| address.ip())
}

/// A host without the brackets of an IPv6 address.
pub fn without_brackets(host: &str) -> &str {
    host.strip_prefix('[')
        .and_then(|host| host.strip_suffix(']'))
        .unwrap_or(host)
}

/// The addresses of `host`. A name without any is warned about, and is the
/// reason too.
fn addresses(
    function: &str,
    host: &[u8],
    port: u16,
    events: &mut Events,
) -> Result<impl Iterator<Item = SocketAddr> + use<>, Failure> {
    let host = String::from_utf8_lossy(host);
    match (without_brackets(&host), port).to_socket_addrs() {
        Ok(addresses) => Ok(addresses),
        Err(error) => {
            let text = system_text(&error);
            // std puts its own words before those of getaddrinfo().
            let text = text
                .split_once(": ")
                .map_or(text.as_str(), |(_, text)| text);
            let reason = format!("php_network_getaddresses: getaddrinfo for {host} failed: {text}");
            events.warn_in(function, reason.as_bytes());
            Err(Failure::reason(reason))
        }
    }
}

/// Connects to `address`, from `local` when that is possible.
fn connect_to(
    function: &str,
    address: SocketAddr,
    local: Option<&Local>,
    left: Option<Duration>,
    events: &mut Events,
) -> io::Result<TcpStream> {
    let domain = Domain::for_address(address);
    let socket = socket2::Socket::new(domain, Type::STREAM, Some(Protocol::TCP))?;
    if let Some(local) = local
        && local.address.is_ipv4() == address.is_ipv4()
        && let Err(error) = socket.bind(&local.address.into())
    {
        let error = system_text(&error);
        let message = format!("Failed to bind to '{}', system said: {error}", local.text);
        events.warn_in(function, message.as_bytes());
    }
    match left {
        None => socket.connect(&address.into()),
        Some(left) => socket.connect_timeout(&address.into(), left.max(SHORTEST)),
    }?;
    Ok(socket.into())
}
