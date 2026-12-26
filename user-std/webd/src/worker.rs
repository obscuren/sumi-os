//! One worker per call. The loop can cancel at any point, including while
//! the worker is in TLS. Only the helper waits for a socket to shut down.

use std::io::{self, ErrorKind, Read, Write};
use std::net::{Ipv4Addr, Shutdown, SocketAddrV4, TcpStream};
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use rustls::ClientConfig;
use sumi_http::{
    Secure,
    connect::{self, Network},
};
use sumi_proto::web::{Ask, Why};

use crate::{House, Limits, get, page, page_url, search};

/// The loop marks the request cancelled before it asks the helper to
/// interrupt the current socket. The worker checks this at each stage.
#[derive(Default)]
pub struct Cancel {
    stopped: AtomicBool,
    socket: Mutex<Option<TcpStream>>,
}

impl Cancel {
    pub(crate) fn stop(&self) {
        self.stopped.store(true, Ordering::Release);
    }

    pub fn stopped(&self) -> bool {
        self.stopped.load(Ordering::Acquire)
    }

    fn set_socket(&self, socket: Option<TcpStream>) -> Option<TcpStream> {
        let mut current = self.socket.lock().unwrap_or_else(PoisonError::into_inner);
        std::mem::replace(&mut *current, socket)
    }

    /// May block in netd. Called only on the helper thread.
    pub fn interrupt(&self) {
        if let Some(stream) = self.set_socket(None) {
            let _ = stream.shutdown(Shutdown::Both);
        }
    }
}

/// A worker's input. The connection number stays unique after close.
pub struct Work {
    pub conn: u64,
    pub what: Ask,
    pub until: Instant,
    pub cancel: Arc<Cancel>,
}

pub type Answer = Result<(String, bool), Why>;

/// Re-read trust on every request. Neither names nor certificates are
/// looked up on the server's port loop.
pub fn run(work: Work, house: Result<House, Why>) -> Answer {
    let house = house?;
    let (url, search) = match &work.what {
        Ask::Page { address } => (page_url(address)?, false),
        Ask::Lookup { words } => (search::url(words)?, true),
    };
    if work.cancel.stopped() || Instant::now() >= work.until {
        return Err(Why::Silent);
    }
    #[cfg(not(feature = "guest-check"))]
    let trust = sumi_tls::client_config();
    // Only the disposable image has this file. Administrator blocks
    // are still checked, even with an explicit test certificate.
    #[cfg(feature = "guest-check")]
    let trust = sumi_tls::client_config_with(Path::new("/sys/share/test/web-ca.pem"));
    let trust = trust.map_err(|why| match why {
        sumi_tls::Error::NoDate => Why::NoDate,
        // A file name or the precise contents of an administrator's file
        // must never become part of a model request.
        sumi_tls::Error::File { .. } => {
            Why::Certificate("Cannot read the trusted certificates".into())
        }
    })?;
    let limits = Limits {
        all: work.until.saturating_duration_since(Instant::now()),
        ..Limits::default()
    };
    let mut sockets = Sockets {
        trust,
        until: work.until,
        cancel: work.cancel,
        silent: limits.silent,
    };
    read(&mut sockets, &house, &url, &limits, search)
}

pub(crate) fn read<N: Network>(
    net: &mut N,
    house: &House,
    url: &sumi_http::Url,
    limits: &Limits,
    search: bool,
) -> Answer {
    let (_, reader) = get(net, house, url, limits, |head| {
        if search && head.status != 200 {
            return Err(Why::Status(head.status));
        }
        page::Reader::new(head, search)
    })?;
    reader.end()
}

struct Sockets {
    trust: Arc<ClientConfig>,
    until: Instant,
    cancel: Arc<Cancel>,
    silent: Duration,
}

fn time_left(cancel: &Cancel, until: Instant) -> io::Result<Duration> {
    let left = until.saturating_duration_since(Instant::now());
    if cancel.stopped() || left.is_zero() {
        return Err(ErrorKind::TimedOut.into());
    }
    Ok(left)
}

impl Network for Sockets {
    type Stream = Socket;
    type Secure = Secure<Socket>;

    fn trust(&mut self, _: Option<&Path>) -> Result<(), String> {
        // Already loaded for this call, so the caller can distinguish NoDate.
        Ok(())
    }

    fn resolve(&mut self, name: &str) -> io::Result<Vec<Ipv4Addr>> {
        time_left(&self.cancel, self.until)?;
        // A DNS call has its own deadline. A cancellation during it
        // prevents any use of its result.
        let found = connect::resolve(name)?;
        time_left(&self.cancel, self.until)?;
        Ok(found)
    }

    fn connect(&mut self, to: SocketAddrV4, limit: Duration) -> io::Result<Self::Stream> {
        let wait = time_left(&self.cancel, self.until)?.min(limit);
        let stream = TcpStream::connect_timeout(&to.into(), wait)?;
        let socket = Socket::new(stream, self.cancel.clone(), self.until, self.silent)?;
        Ok(socket)
    }

    fn secure(&mut self, stream: Socket, host: &str) -> Result<Self::Secure, String> {
        sumi_http::secure(stream, self.trust.clone(), host)
    }
}

/// Below TLS, so that a handshake made of many short reads also has
/// the overall deadline and sees a cancellation before its next write.
struct Socket {
    stream: TcpStream,
    cancel: Arc<Cancel>,
    until: Instant,
    silent: Duration,
}

impl Socket {
    fn new(
        stream: TcpStream,
        cancel: Arc<Cancel>,
        until: Instant,
        silent: Duration,
    ) -> io::Result<Self> {
        let socket = Self {
            stream,
            cancel,
            until,
            silent,
        };
        drop(socket.cancel.set_socket(Some(socket.stream.try_clone()?)));
        // If a cancellation raced the installation of the socket, do
        // not begin TLS. Dropping this socket releases the clone too.
        socket.wait()?;
        Ok(socket)
    }

    fn wait(&self) -> io::Result<Duration> {
        Ok(time_left(&self.cancel, self.until)?.min(self.silent))
    }
}

impl Drop for Socket {
    fn drop(&mut self) {
        // One connection at a time. Drop its second handle before the
        // next hop even if the last hop failed.
        drop(self.cancel.set_socket(None));
    }
}

impl Read for Socket {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        self.stream.set_read_timeout(Some(self.wait()?))?;
        self.stream.read(buf)
    }
}

impl Write for Socket {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        self.stream.set_write_timeout(Some(self.wait()?))?;
        self.stream.write(buf)
    }

    fn flush(&mut self) -> io::Result<()> {
        self.wait()?;
        self.stream.flush()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::net::TcpListener;
    use std::sync::mpsc::channel;
    use std::thread;

    const LONG: Duration = Duration::from_secs(30);

    #[test]
    fn cancellation_before_connection_prevents_writes() {
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
        let stream = TcpStream::connect(listener.local_addr().unwrap()).unwrap();
        let (mut peer, _) = listener.accept().unwrap();
        let cancel = Arc::new(Cancel::default());
        cancel.stop();
        assert!(Socket::new(stream, cancel.clone(), Instant::now() + LONG, LONG).is_err());
        assert!(cancel.set_socket(None).is_none());
        peer.set_read_timeout(Some(LONG)).unwrap();
        assert_eq!(peer.read(&mut [0]).unwrap(), 0);
    }

    /// The peer is silent after the client hello. Interrupting a blocked
    /// TLS read must not wait for the socket's 30-second timeout.
    #[test]
    fn cancellation_interrupts_a_handshake() {
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
        let stream = TcpStream::connect(listener.local_addr().unwrap()).unwrap();
        let (mut peer, _) = listener.accept().unwrap();
        let cancel = Arc::new(Cancel::default());
        let client = Socket::new(stream, cancel.clone(), Instant::now() + LONG, LONG).unwrap();
        let (ended, done) = channel();
        let worker = thread::spawn(move || {
            // No authority is trusted in this test. The peer sends no certificate.
            let trust = ClientConfig::builder_with_provider(sumi_tls::provider())
                .with_safe_default_protocol_versions()
                .unwrap()
                .with_root_certificates(rustls::RootCertStore::empty())
                .with_no_client_auth();
            let tls = sumi_http::secure(client, Arc::new(trust), "page.example");
            assert!(tls.is_err());
            ended.send(()).unwrap();
        });
        peer.set_read_timeout(Some(LONG)).unwrap();
        let mut hello = [0; 5];
        peer.read_exact(&mut hello).unwrap();
        assert_eq!(hello[0], 22);
        let len = u16::from_be_bytes([hello[3], hello[4]]);
        peer.read_exact(&mut vec![0; usize::from(len)]).unwrap();
        assert!(done.try_recv().is_err());
        cancel.stop();
        cancel.interrupt();
        done.recv_timeout(Duration::from_secs(5)).unwrap();
        worker.join().unwrap();
        assert!(cancel.set_socket(None).is_none());
    }
}
