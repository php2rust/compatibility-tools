//! The HTTP server of the recordings: `oracle/recorders/lib/curl_server.php` in
//! Rust.

#![allow(
    clippy::unwrap_used,
    reason = "a server that cannot start fails the test"
)]

use std::io::{self, BufRead as _, BufReader, Read as _, Write as _};
use std::net::{Ipv4Addr, TcpListener, TcpStream};
use std::thread;
use std::time::Duration;

/// Starts a server that lives as long as the process; gives its port.
pub fn start() -> u16 {
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
    let port = listener.local_addr().unwrap().port();
    thread::spawn(move || {
        for connection in listener.incoming().map_while(Result::ok) {
            thread::spawn(move || {
                let mut connection = BufReader::new(connection);
                // An error is a client that went away
                while answer(&mut connection).unwrap_or(false) {}
            });
        }
    });
    port
}

/// Answers one request; false when the connection ends.
fn answer(connection: &mut BufReader<TcpStream>) -> io::Result<bool> {
    let mut head = String::new();
    while !head.ends_with("\r\n\r\n") {
        if connection.read_line(&mut head)? == 0 {
            return Ok(false);
        }
    }
    let lower = head.to_ascii_lowercase();
    if lower.contains("expect: 100-continue") {
        connection
            .get_mut()
            .write_all(b"HTTP/1.1 100 Continue\r\n\r\n")?;
    }
    let body = read_body(connection, &lower)?;

    let mut send = |text: &[u8]| connection.get_mut().write_all(text);
    let ok = |headers: &str, body: &[u8]| {
        let length = body.len();
        let head = format!("HTTP/1.1 200 OK\r\n{headers}Content-Length: {length}\r\n\r\n");
        [head.as_bytes(), body].concat()
    };
    match head.split(' ').nth(1).unwrap_or_default() {
        "/echo" => {
            let echo = [head.as_bytes(), &body].concat();
            send(&ok("X-A: 1\r\nContent-Type: text/plain\r\n", &echo))?;
        }
        "/redirect" => {
            send(b"HTTP/1.1 302 Found\r\nLocation: /ok\r\nContent-Length: 0\r\n\r\n")?;
        }
        "/redirect307" => {
            send(b"HTTP/1.1 307 T\r\nLocation: /echo\r\nContent-Length: 0\r\n\r\n")?;
        }
        "/404" => send(b"HTTP/1.1 404 Not Found\r\nContent-Length: 4\r\n\r\nnope")?,
        "/cookie" => send(&ok("Set-Cookie: a=b; path=/\r\n", b""))?,
        "/short" => {
            send(b"HTTP/1.1 200 OK\r\nContent-Length: 50\r\n\r\nabc")?;
            return Ok(false);
        }
        "/close" => return Ok(false),
        "/chunks" => {
            send(b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n")?;
            for part in ["one", "two", "three"] {
                send(format!("{:x}\r\n{part}\r\n", part.len()).as_bytes())?;
                thread::sleep(Duration::from_millis(50));
            }
            send(b"0\r\n\r\n")?;
        }
        "/slow" => {
            thread::sleep(Duration::from_millis(600));
            send(&ok("", b"slow"))?;
        }
        _ => send(&ok("X-A: 1\r\n", b"ok"))?,
    }
    Ok(true)
}

/// The body of a request with this head, in small letters.
fn read_body(connection: &mut BufReader<TcpStream>, head: &str) -> io::Result<Vec<u8>> {
    let mut body = Vec::new();
    let length = head.split("\r\ncontent-length: ").nth(1);
    if let Some(length) = length.and_then(|rest| rest.split("\r\n").next()) {
        body.resize(length.parse().unwrap(), 0);
        connection.read_exact(&mut body)?;
    } else if head.contains("transfer-encoding: chunked") {
        loop {
            let mut line = String::new();
            connection.read_line(&mut line)?;
            let length = usize::from_str_radix(line.trim(), 16).unwrap_or(0);
            let mut chunk = vec![0; length + 2];
            connection.read_exact(&mut chunk)?;
            if length == 0 {
                break;
            }
            body.extend(&chunk[..length]);
        }
    }
    Ok(body)
}
