//! One GET, and at most five more on the same host. A resolved address is
//! passed directly to connect. No connector is allowed a second look-up.

use std::io::{self, ErrorKind, Read, Write};
use std::net::SocketAddrV4;
use std::time::{Duration, Instant};

use sumi_http::{Answer, Get, Url, connect::Network};
use sumi_proto::web::{ADDRESS_MAX, CERTIFICATE_MAX, Why, fetch_host};

use crate::House;

const REDIRECTS: usize = 5;
const REQUEST: Get = Get {
    agent: "Sumi/0.1 (https://github.com/obscuren/sumi-os)",
    accept: "text/html, application/xhtml+xml, text/plain, text/markdown, application/json, text/csv",
    head_max: 64 * 1024,
};

/// All waits count towards the same deadline, including redirects.
#[derive(Clone, Copy)]
pub struct Limits {
    pub connect: Duration,
    pub silent: Duration,
    pub all: Duration,
    pub bytes: u64,
}

impl Default for Limits {
    fn default() -> Self {
        Self {
            connect: Duration::from_secs(10),
            silent: Duration::from_secs(10),
            all: Duration::from_secs(60),
            bytes: 16 << 20,
        }
    }
}

/// Parse the same address the client showed. Even a name that means a
/// number on some systems must stay out of name resolution.
pub fn page_url(address: &str) -> Result<Url, Why> {
    let name = fetch_host(address).ok_or(Why::Address)?;
    let url = Url::parse(address).map_err(|_| Why::Address)?;
    if url.host().label() != name {
        return Err(Why::Address);
    }
    host(&url)?;
    Ok(url)
}

fn host(url: &Url) -> Result<String, Why> {
    if !url.secure() || url.port() != 443 {
        return Err(Why::Address);
    }
    let name = url.host().label().to_ascii_lowercase();
    let address = format!("https://{name}{}", url.path());
    if fetch_host(&address).is_none() {
        return Err(Why::Address);
    }
    let numeric = |part: &str| match part.strip_prefix("0x") {
        Some(hex) => !hex.is_empty() && hex.bytes().all(|b| b.is_ascii_hexdigit()),
        None => part.bytes().all(|b| b.is_ascii_digit()),
    };
    if name.split('.').all(numeric)
        || ["localhost", "local", "lan", "home", "internal", "home.arpa"]
            .iter()
            .any(|&suffix| {
                name == suffix || name.strip_suffix(suffix).is_some_and(|s| s.ends_with('.'))
            })
    {
        return Err(Why::Inside);
    }
    Ok(name)
}

fn redirect(url: &Url, location: &str) -> Result<Url, Why> {
    let path = location.split('#').next().unwrap_or_default();
    if path.len() > ADDRESS_MAX || path.contains('\\') {
        return Err(Why::Address);
    }
    let next = url.join(path).map_err(|_| Why::Address)?;
    let name = host(&next)?;
    if !name.eq_ignore_ascii_case(&url.host().label()) {
        // Display cuts long addresses for the terminal. Give the client
        // the entire address, already checked for length by host().
        return Err(Why::Elsewhere(format!("https://{name}{}", next.path())));
    }
    Ok(next)
}

fn remaining(until: Instant) -> Result<Duration, Why> {
    let left = until.saturating_duration_since(Instant::now());
    if left.is_zero() {
        Err(Why::Silent)
    } else {
        Ok(left)
    }
}

/// TLS explanations can contain names from a certificate. No server text
/// ever goes to a log, and only printable bytes can travel in a failure.
fn certificate(message: &str) -> Why {
    if message == "Operation timed out" {
        return Why::Silent;
    }
    let detail = message
        .bytes()
        .take(CERTIFICATE_MAX)
        .map(|b| {
            if b.is_ascii_graphic() || b == b' ' {
                b as char
            } else {
                '?'
            }
        })
        .collect::<String>();
    if detail.trim().is_empty() {
        Why::Broken
    } else {
        Why::Certificate(detail)
    }
}

fn connect<N: Network>(
    net: &mut N,
    house: &House,
    name: &str,
    limits: &Limits,
    until: Instant,
) -> Result<N::Secure, Why> {
    remaining(until)?;
    let found = net.resolve(name);
    remaining(until)?;
    let addresses = match found {
        Ok(list) if list.is_empty() => return Err(Why::NoSuchHost),
        Ok(list) => list,
        Err(e) if matches!(e.kind(), ErrorKind::NotFound | ErrorKind::InvalidInput) => {
            return Err(Why::NoSuchHost);
        }
        Err(e) => return Err(connection_error(&e)),
    };
    if addresses.iter().any(|&addr| !house.allows(name, addr)) {
        return Err(Why::Inside);
    }
    let mut why = Why::Offline;
    for addr in addresses {
        let wait = remaining(until)?.min(limits.connect);
        let stream = net.connect(SocketAddrV4::new(addr, 443), wait);
        remaining(until)?;
        match stream {
            Ok(stream) => {
                let secure = net.secure(stream, name);
                remaining(until)?;
                return secure.map_err(|message| certificate(&message));
            }
            Err(e) => why = connection_error(&e),
        }
    }
    Err(why)
}

fn connection_error(e: &io::Error) -> Why {
    match e.kind() {
        ErrorKind::TimedOut | ErrorKind::WouldBlock => Why::Silent,
        _ => Why::Offline,
    }
}

/// Check the time between reads even when a server keeps a connection
/// busy. The socket itself also limits each wait, including in TLS.
struct Timed<S> {
    stream: S,
    until: Instant,
    silent: Duration,
    timed_out: bool,
}

impl<S> Timed<S> {
    fn io<T>(&mut self, f: impl FnOnce(&mut S) -> io::Result<T>) -> io::Result<T> {
        let start = Instant::now();
        if start >= self.until {
            self.timed_out = true;
            return Err(ErrorKind::TimedOut.into());
        }
        let result = f(&mut self.stream);
        let now = Instant::now();
        if now >= self.until
            || now.duration_since(start) >= self.silent
            || result
                .as_ref()
                .is_err_and(|e| connection_error(e) == Why::Silent)
        {
            self.timed_out = true;
            return Err(ErrorKind::TimedOut.into());
        }
        result
    }
}

impl<S: Read> Read for Timed<S> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        self.io(|s| s.read(buf))
    }
}
impl<S: Write> Write for Timed<S> {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        self.io(|s| s.write(buf))
    }
    fn flush(&mut self) -> io::Result<()> {
        self.io(Write::flush)
    }
}

struct Body<W> {
    out: W,
    left: u64,
}

impl<W: Write> Write for Body<W> {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        if buf.len() as u64 > self.left {
            return Err(ErrorKind::InvalidData.into());
        }
        let n = self.out.write(buf)?;
        self.left -= n as u64;
        Ok(n)
    }
    fn flush(&mut self) -> io::Result<()> {
        self.out.flush()
    }
}

/// Fetches the response into the writer selected by its headers. Every
/// redirect needs a new, checked resolution and a fresh TLS connection.
///
/// # Errors
///
/// Refuses a disallowed destination, a change of host, a failed connection,
/// an unsupported response, a timeout or a body beyond the byte limit.
pub fn get<N: Network, W: Write>(
    net: &mut N,
    house: &House,
    from: &Url,
    limits: &Limits,
    mut body: impl FnMut(&Answer) -> Result<W, Why>,
) -> Result<(Url, W), Why> {
    let until = Instant::now().checked_add(limits.all).ok_or(Why::Silent)?;
    let mut url = from.clone();
    let name = host(&url)?;
    net.trust(None).map_err(|detail| certificate(&detail))?;
    for hops in 0..=REDIRECTS {
        let mut connection = Timed {
            stream: connect(net, house, &name, limits, until)?,
            until,
            silent: limits.silent,
            timed_out: false,
        };
        let mut refused = Why::Broken;
        let result = sumi_http::get_with(&mut connection, &url, &REQUEST, |head| {
            if head
                .encoding
                .as_ref()
                .is_some_and(|v| !v.eq_ignore_ascii_case("identity"))
            {
                return Err(String::new());
            }
            body(head)
                .map(|out| Body {
                    out,
                    left: limits.bytes,
                })
                .map_err(|why| {
                    refused = why;
                    String::new()
                })
        });
        if connection.timed_out {
            return Err(Why::Silent);
        }
        remaining(until)?;
        let (head, output) = result.map_err(|_| refused)?;
        if let Some(writer) = output {
            return Ok((url, writer.out));
        }
        if !matches!(head.status, 301 | 302 | 303 | 307 | 308) || hops == REDIRECTS {
            return Err(Why::Status(head.status));
        }
        let location = head.location.ok_or(Why::Status(head.status))?;
        url = redirect(&url, &location)?;
    }
    Err(Why::Broken)
}

#[cfg(test)]
mod tests;
