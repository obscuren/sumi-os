use std::cell::RefCell;
use std::io::Cursor;
use std::net::Ipv4Addr;
use std::path::Path;
use std::rc::Rc;
use std::time::Duration;

use super::*;

const SITE: &str = "https://page.example/path?q=one";
const ADDRESS: Ipv4Addr = if cfg!(feature = "guest-check") {
    Ipv4Addr::LOCALHOST
} else {
    Ipv4Addr::new(1, 2, 3, 4)
};

struct Stream {
    input: Cursor<Vec<u8>>,
    sent: Rc<RefCell<Vec<u8>>>,
    drip: bool,
}

impl Read for Stream {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        if self.drip && !buf.is_empty() {
            std::thread::sleep(Duration::from_millis(2));
            self.input.read(&mut buf[..1])
        } else {
            self.input.read(buf)
        }
    }
}

impl Write for Stream {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        self.sent.borrow_mut().write(buf)
    }
    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

#[derive(Default)]
struct Fake {
    queries: Vec<String>,
    connected: Vec<SocketAddrV4>,
    requests: Vec<Rc<RefCell<Vec<u8>>>>,
    trust: usize,
    answers: Vec<Vec<Ipv4Addr>>,
    response: Vec<u8>,
    redirects: Vec<String>,
    silence: bool,
    failure: Option<&'static str>,
}

impl Network for Fake {
    type Stream = Stream;
    type Secure = Stream;
    fn resolve(&mut self, name: &str) -> io::Result<Vec<Ipv4Addr>> {
        self.queries.push(name.to_string());
        assert_eq!(self.trust, 1);
        Ok(self
            .answers
            .get(self.queries.len() - 1)
            .cloned()
            .unwrap_or_else(|| vec![ADDRESS]))
    }
    fn connect(&mut self, to: SocketAddrV4, _: Duration) -> io::Result<Stream> {
        self.connected.push(to);
        let sent = Rc::new(RefCell::new(Vec::new()));
        self.requests.push(sent.clone());
        let reply = match self.redirects.get(self.connected.len() - 1) {
            Some(url) => {
                format!("HTTP/1.1 302 Moved\r\nSet-Cookie: a=b\r\nLocation: {url}\r\n\r\n")
                    .into_bytes()
            }
            None => self.response.clone(),
        };
        Ok(Stream {
            input: Cursor::new(reply),
            sent,
            drip: self.silence,
        })
    }
    fn trust(&mut self, ca: Option<&Path>) -> Result<(), String> {
        assert!(ca.is_none());
        self.trust += 1;
        Ok(())
    }
    fn secure(&mut self, stream: Stream, host: &str) -> Result<Stream, String> {
        assert_eq!(self.queries.last().unwrap(), host);
        match self.failure {
            Some(msg) => Err(msg.to_string()),
            None => Ok(stream),
        }
    }
}

impl Fake {
    fn run(&mut self) -> Result<Vec<u8>, Why> {
        self.with_limits(&Limits::default())
    }
    fn with_limits(&mut self, limits: &Limits) -> Result<Vec<u8>, Why> {
        let start = page_url(SITE).unwrap();
        get(self, &House::of(&[]), &start, limits, |_| Ok(Vec::new())).map(|(_, body)| body)
    }
    fn ok() -> Self {
        Self {
            response: b"HTTP/1.1 200 OK\r\nContent-Length: 3\r\n\r\nabc".to_vec(),
            ..Self::default()
        }
    }
    fn request(&self, n: usize) -> String {
        String::from_utf8(self.requests[n].borrow().clone()).unwrap()
    }
}

#[test]
fn refused_before_lookup() {
    for name in [
        "localhost",
        "router",
        "name.LOCAL",
        "a.lan",
        "x.home",
        "x.internal",
        "Home.ARPA",
        "x.home.arpa",
        "x.localhost",
        "172.16.0.2",
        "8.8.8.8",
        "name.example.",
        "0x7f.0x1",
        "name:pw@other.example",
        "name.example:444",
    ] {
        assert!(page_url(&format!("https://{name}/")).is_err(), "{name}");
    }
    let mut net = Fake::ok();
    for url in [
        "http://page.example/",
        "https://page.example:8000/",
        "https://name.local/",
        "https://8.8.8.8/",
    ] {
        assert!(
            get(
                &mut net,
                &House::of(&[]),
                &Url::parse(url).unwrap(),
                &Limits::default(),
                |_| Ok(Vec::new())
            )
            .is_err()
        );
    }
    assert!(net.queries.is_empty() && net.connected.is_empty());
}

#[test]
fn every_address_of_a_name_has_to_be_outside() {
    let mut net = Fake::ok();
    net.answers.push(vec![ADDRESS, [192, 168, 1, 1].into()]);
    assert_eq!(net.run(), Err(Why::Inside));
    assert!(net.connected.is_empty());
}

#[test]
fn it_connects_to_the_address_that_was_checked() {
    let mut net = Fake::ok();
    net.answers = vec![vec![ADDRESS], vec![[192, 168, 1, 1].into()]];
    assert_eq!(net.run().unwrap(), b"abc");
    assert_eq!(net.queries, ["page.example"]);
    assert_eq!(net.connected, [SocketAddrV4::new(ADDRESS, 443)]);
    assert!(
        net.request(0)
            .starts_with("GET /path?q=one HTTP/1.1\r\nHost: page.example\r\n")
    );
}

#[test]
fn each_hop_is_looked_at_again() {
    let mut net = Fake::ok();
    net.redirects.push("/two".into());
    net.answers = vec![vec![ADDRESS], vec![[10, 0, 0, 1].into()]];
    assert_eq!(net.run(), Err(Why::Inside));
    assert_eq!(net.queries, ["page.example", "page.example"]);
    assert_eq!(net.connected.len(), 1);
}

#[test]
fn another_host_is_told_and_not_asked() {
    let mut net = Fake::ok();
    let destination = format!("https://other.example/{}", "a".repeat(220));
    net.redirects.push(format!("{destination}#discard-me"));
    assert_eq!(net.run(), Err(Why::Elsewhere(destination)));
    assert_eq!(net.queries, ["page.example"]);
    assert_eq!(net.connected.len(), 1);
}

#[test]
fn redirects_stay_secure_and_carry_no_cookie_or_referer() {
    for target in [
        "http://page.example/",
        "https://page.example:9443/",
        "https://other.local/",
    ] {
        let mut net = Fake::ok();
        net.redirects.push(target.into());
        assert!(matches!(net.run(), Err(Why::Inside | Why::Address)));
        assert_eq!(net.connected.len(), 1);
    }
    let mut net = Fake::ok();
    net.redirects = vec!["//PAGE.example/two#local".into(); 5];
    assert_eq!(net.run().unwrap(), b"abc");
    assert_eq!(net.connected.len(), 6);
    let request = net.request(5).to_ascii_lowercase();
    assert!(request.starts_with("get /two http/1.1\r\n"));
    assert!(request.contains("accept-encoding: identity\r\n"));
    assert!(!request.contains("cookie") && !request.contains("referer"));
    let mut net = Fake::ok();
    net.redirects = vec!["/again".into(); 6];
    assert_eq!(net.run(), Err(Why::Status(302)));
    assert_eq!(net.connected.len(), 6);
}

#[test]
fn a_slow_drip_ends_after_all_the_time() {
    let mut net = Fake::ok();
    net.silence = true;
    let limits = Limits {
        all: Duration::from_millis(10),
        ..Limits::default()
    };
    assert_eq!(net.with_limits(&limits), Err(Why::Silent));
}

#[test]
fn too_large_and_packed_bodies_are_refused() {
    assert_eq!(Limits::default().bytes, 16 << 20);
    assert_eq!(
        Fake::ok().with_limits(&Limits {
            bytes: 2,
            ..Limits::default()
        }),
        Err(Why::Broken)
    );
    assert_eq!(
        Fake::ok()
            .with_limits(&Limits {
                bytes: 3,
                ..Limits::default()
            })
            .unwrap(),
        b"abc"
    );
    let mut net = Fake::ok();
    net.response =
        b"HTTP/1.1 200 OK\r\nContent-Encoding: gzip\r\nContent-Length: 3\r\n\r\nabc".to_vec();
    assert_eq!(net.run(), Err(Why::Broken));
}

#[test]
fn a_refused_connection_sends_nothing() {
    let mut net = Fake::ok();
    net.failure = Some("untrusted");
    assert_eq!(net.run(), Err(Why::Certificate("untrusted".into())));
    assert!(net.request(0).is_empty());
}

#[test]
fn search_gets_only_the_results_page_and_rejects_a_challenge() {
    let house = House::of(&[]);
    let url = crate::search::url("weather tomorrow").unwrap();
    let read = |net: &mut Fake| crate::worker::read(net, &house, &url, &Limits::default(), true);
    let html: String = (0..5)
        .map(|n| {
            format!(
                "<a class='result__a' href='https://page.example/{n}/{}'>{}</a>\
                 <a class='result__snippet'>{}</a>",
                "x".repeat(512),
                "t".repeat(256),
                "s".repeat(640),
            )
        })
        .collect();
    let reply = |status| Fake {
        response: format!(
            "HTTP/1.1 {status}\r\nContent-Type: text/html\r\nContent-Length: {}\r\n\r\n{html}",
            html.len()
        )
        .into_bytes(),
        ..Fake::default()
    };
    let mut net = reply("200 OK");
    let (text, cut) = read(&mut net).unwrap();
    assert!(!cut && text.len() < 12 * 1024);
    assert_eq!(text.matches("https://page.example/").count(), 5);
    assert_eq!(net.queries, ["html.duckduckgo.com"]);
    assert_eq!(net.connected.len(), 1);
    assert!(
        net.request(0)
            .starts_with("GET /html/?q=weather%20tomorrow HTTP/1.1\r\n")
    );
    // Even an otherwise valid page cannot stand in for a completed search.
    assert_eq!(read(&mut reply("202 Accepted")), Err(Why::Status(202)));
}
