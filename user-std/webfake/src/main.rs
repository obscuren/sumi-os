//! The HTTPS sites of kokoro-check. The disposable guest resolves their names to
//! loopback. Only the guest's test webd trusts this certificate. Only the request
//! number can go in a log.

use rustls::pki_types::{CertificateDer, PrivateKeyDer, pem::PemObject};
use rustls::{ServerConfig, ServerConnection, StreamOwned};
use std::fs;
use std::io::{self, Read, Write};
use std::net::{Ipv4Addr, TcpListener, TcpStream};
use std::process::ExitCode;
use std::sync::Arc;
use std::time::Duration;

const SEARCH: &str = r#"<html><a class="result__a" href="//duckduckgo.com/l/?uddg=https%3A%2F%2Fpage.example%2Fa&amp;rut=ignored">Amsterdam forecast</a>
<a class="result__snippet">Open the forecast for today's temperature.</a></html>"#;
const PAGE: &str = r#"<html><h1>Amsterdam</h1><p>Forecast for Saturday: 12 &deg;C with showers.</p>
<script>script words</script><div hidden>hidden words</div></html>"#;

fn config() -> Arc<ServerConfig> {
    let certificate = CertificateDer::from_pem_slice(include_bytes!("../certs/server.pem"))
        .expect("test certificate");
    let key =
        PrivateKeyDer::from_pem_slice(include_bytes!("../../sumi-tls/tests/certs/server.key"))
            .expect("test key");
    Arc::new(
        ServerConfig::builder_with_provider(sumi_tls::provider())
            .with_safe_default_protocol_versions()
            .unwrap()
            .with_no_client_auth()
            .with_single_cert(vec![certificate], key)
            .unwrap(),
    )
}

fn serve(stream: TcpStream, config: Arc<ServerConfig>, number: usize) -> io::Result<()> {
    for timeout in [TcpStream::set_read_timeout, TcpStream::set_write_timeout] {
        timeout(&stream, Some(Duration::from_secs(12)))?;
    }
    let mut tls = StreamOwned::new(
        ServerConnection::new(config).map_err(io::Error::other)?,
        stream,
    );
    let mut buf = [0; 4096];
    let mut n = 0;
    while !buf[..n].ends_with(b"\r\n\r\n") {
        let got = tls.read(&mut buf[n..])?;
        if got == 0 {
            return Err(io::ErrorKind::UnexpectedEof.into());
        }
        n += got;
    }
    let request = std::str::from_utf8(&buf[..n]).map_err(io::Error::other)?;
    let first = request.lines().next().unwrap_or_default();
    let host = request
        .lines()
        .find_map(|s| s.strip_prefix("Host: "))
        .unwrap_or_default();
    let (status, extra, body) = match (host, first) {
        ("html.duckduckgo.com", "GET /html/?q=Amsterdam HTTP/1.1") => ("200 OK", "", SEARCH),
        ("page.example", "GET /a HTTP/1.1") => ("200 OK", "", PAGE),
        ("page.example", "GET /away HTTP/1.1") => {
            ("302 Found", "Location: https://other.example/b\r\n", "")
        }
        _ => ("404 Not Found", "", ""),
    };
    fs::write(format!("/tmp/web/{number}"), &buf[..n])?;
    println!("webfake: request {number}");
    if host == "page.example" && first == "GET /slow HTTP/1.1" {
        // The script presses Escape before the ten-second deadline. A timeout is a failure.
        tls.sock.set_read_timeout(Some(Duration::from_secs(8)))?;
        return match tls.read(&mut [0]) {
            Ok(0) => {
                println!("webfake: left before answer");
                Ok(())
            }
            Err(e)
                if matches!(
                    e.kind(),
                    io::ErrorKind::UnexpectedEof | io::ErrorKind::ConnectionReset
                ) =>
            {
                println!("webfake: left before answer");
                Ok(())
            }
            _ => Err(io::ErrorKind::InvalidData.into()),
        };
    }
    write!(
        tls,
        "HTTP/1.1 {status}\r\n{extra}Content-Type: text/html; charset=utf-8\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    )?;
    tls.flush()
}

fn run() -> io::Result<()> {
    let config = config();
    fs::create_dir("/tmp/web")?;
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 443))?;
    println!("webfake: ready");
    for number in 1.. {
        let (client, _) = listener.accept()?;
        serve(client, config.clone(), number)?;
    }
    Ok(())
}

fn main() -> ExitCode {
    if run().is_err() {
        println!("webfake: FAIL");
        return ExitCode::FAILURE;
    }
    ExitCode::SUCCESS
}

#[cfg(test)]
mod tests {
    use super::*;
    use sumi_http::Answer;
    use webd::page::Reader;

    #[test]
    fn search_and_page_match_the_service_readers() {
        let _ = config();
        let head = Answer {
            status: 200,
            location: None,
            content_type: Some("text/html; charset=utf-8".into()),
            encoding: None,
        };
        let read = |body: &str, search| {
            let mut reader = Reader::new(&head, search).unwrap();
            reader.write_all(body.as_bytes()).unwrap();
            let (s, cut) = reader.end().unwrap();
            assert!(!cut);
            s
        };
        assert_eq!(
            webd::search::url("Amsterdam").unwrap().path(),
            "/html/?q=Amsterdam"
        );
        assert!(read(SEARCH, true).contains("https://page.example/a"));
        let page = read(PAGE, false);
        assert!(page.contains("12 °C with showers."));
        assert!(!page.contains("hidden words") && !page.contains("script words"));
    }
}
