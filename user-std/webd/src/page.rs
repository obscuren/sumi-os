//! Decode and extract a page incrementally. The transport caps bytes received.
//! Here the limit applies to the UTF-8 bytes that can go back to a client.

use crate::{
    html::Html,
    letters::{self, Encoding},
};
use std::io::{self, Write};
use sumi_http::Answer;
use sumi_proto::web::{ANSWER_MAX, NAME_MAX, Why};

const BUFFER: usize = 8192;

enum Body {
    Html(Html),
    Plain(String, bool),
}

impl Body {
    fn put(&mut self, c: char) {
        match self {
            Self::Html(reader) => reader.put(c),
            Self::Plain(text, cut) => {
                if !*cut && text.len() + c.len_utf8() <= ANSWER_MAX {
                    text.push(c);
                } else {
                    *cut = true;
                }
            }
        }
    }
}

/// A body writer for one successful GET. No bytes are returned on failure.
pub struct Reader {
    bytes: Vec<u8>,
    charset: Option<String>,
    encoding: Option<Encoding>,
    body: Body,
    error: Option<Why>,
}

impl Reader {
    /// Choose a text reader before accepting the body.
    ///
    /// # Errors
    ///
    /// An unsupported media type or content encoding.
    pub fn new(answer: &Answer, search: bool) -> Result<Self, Why> {
        if answer
            .encoding
            .as_deref()
            .is_some_and(|s| !s.eq_ignore_ascii_case("identity"))
        {
            return Err(Why::Broken);
        }
        let content = answer.content_type.as_deref().unwrap_or("");
        let mime = content
            .split(';')
            .next()
            .unwrap_or("")
            .trim()
            .to_ascii_lowercase();
        let body = match mime.as_str() {
            "text/html" | "application/xhtml+xml" => Body::Html(Html::new(search)),
            "text/plain" | "text/markdown" | "text/csv" | "application/json" if !search => {
                Body::Plain(String::new(), false)
            }
            _ => {
                let known = (1..=NAME_MAX).contains(&mime.len())
                    && mime.bytes().all(|b| {
                        b.is_ascii_lowercase() || b.is_ascii_digit() || b".+/-".contains(&b)
                    });
                return Err(Why::NotText(if known { mime } else { "unknown".into() }));
            }
        };
        Ok(Self {
            bytes: Vec::with_capacity(BUFFER),
            charset: letters::charset(content),
            encoding: None,
            body,
            error: None,
        })
    }

    fn decode(&mut self, last: bool) {
        if self.error.is_some() {
            self.bytes.clear();
            return;
        }
        let (encoding, skip) = match self.encoding {
            Some(e) => (e, 0),
            None => match letters::choose(
                &self.bytes,
                self.charset.as_deref(),
                matches!(self.body, Body::Html(_)),
            ) {
                Ok((e, skip)) => {
                    self.encoding = Some(e);
                    (e, skip)
                }
                Err(why) => {
                    self.error = Some(why);
                    self.bytes.clear();
                    return;
                }
            },
        };
        let consumed = encoding.decode(&self.bytes[skip..], last, |c| self.body.put(c));
        self.bytes.drain(..skip + consumed);
    }

    /// Finish the last partial character and say whether anything was cut short.
    ///
    /// # Errors
    ///
    /// An unknown character set or an unexpected search response.
    pub fn end(mut self) -> Result<(String, bool), Why> {
        self.decode(true);
        if let Some(why) = self.error {
            return Err(why);
        }
        match self.body {
            Body::Plain(s, cut) => Ok((s, cut)),
            Body::Html(html) => html.end(),
        }
    }
}

impl Write for Reader {
    fn write(&mut self, mut input: &[u8]) -> io::Result<usize> {
        let len = input.len();
        while !input.is_empty() {
            let take = input.len().min(BUFFER - self.bytes.len());
            self.bytes.extend_from_slice(&input[..take]);
            if self.bytes.len() == BUFFER {
                self.decode(false);
            }
            input = &input[take..];
        }
        Ok(len)
    }
    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;
    use sumi_proto::web::ANSWER_MAX;
    fn read(kind: &str, body: &[u8], search: bool, chunk: usize) -> Result<(String, bool), Why> {
        let head = Answer {
            status: 200,
            location: None,
            content_type: Some(kind.into()),
            encoding: None,
        };
        let mut reader = Reader::new(&head, search)?;
        for part in body.chunks(chunk) {
            reader.write_all(part).unwrap();
        }
        reader.end()
    }

    #[test]
    fn text_at_any_split() {
        let input = r#"<!DOCTYPE html><!-- no --><h2>Naam &amp; prijs</h2><p> één <b>woord</b></p>
          <table><tr><th>One</th><th>Two</th></tr><tr><td>&euro;8</td><td>&#x1F600;</td></tr></table>
          <ul><li>one<li>two</ul><img alt="one &amp; two"><a href='/'>home</a><script>hidden</script>"#;
        let expected = read("text/html", input.as_bytes(), false, 1024).unwrap();
        assert!(
            expected
                .0
                .contains("Naam & prijs\néén woord\nOne | Two\n€8 | 😀"),
            "{expected:?}"
        );
        assert!(expected.0.contains("[picture: one & two]"));
        assert!(expected.0.contains("Left out") && !expected.0.contains("hidden</script>"));
        let long = (input.repeat(8) + "   é &#0; &amp; &#xD800;").into_bytes();
        let whole = read("text/html", &long, false, long.len()).unwrap();
        assert!(whole.0.contains("é � & �"));
        for chunk in [1, 2, 3, 7, 128, 1023, 1024, 1025, 2048] {
            assert_eq!(read("text/html", &long, false, chunk).unwrap(), whole);
        }
    }

    #[test]
    fn scripts_styles_and_hidden_elements_are_left_out() {
        let input = r#"<script>"</scr"+"ipt>"; <!-- <p>secret</p></script><SCRIPT/x>secret</sCript>
        <style>.secret {}</style><nav>secret</nav><div hidden><p>secret</p></div><noscript>secret</noscript>
        <template><div>secret</div></template><i style=" display : NONE ">secret</i>
        <p aria-hidden="true">secret</p><p style='visibility:hidden'>secret</p>
        <iframe>secret</iframe><svg>secret</svg><input type=hidden value=secret><pre>hello
  world</pre>"#;
        let (s, cut) = read("text/html", input.as_bytes(), false, 1).unwrap();
        assert!(
            !cut && !s.contains("secret") && s.contains("hello\n  world"),
            "{s:?}"
        );
    }

    #[test]
    fn text_is_bounded_and_never_ends_in_half_a_letter() {
        let long = "一".repeat(ANSWER_MAX);
        let (s, cut) = read("text/plain", long.as_bytes(), false, 1703).unwrap();
        assert!(cut && s.len() <= ANSWER_MAX && s.len() >= ANSWER_MAX - 3 && !s.contains('�'));
        for input in [
            "<div>".repeat(18000),
            format!("<a href='{}", "x".repeat(16 << 20)),
        ] {
            let (s, cut) = read("text/html", input.as_bytes(), false, 4096).unwrap();
            assert!(s.len() < 1024 && cut);
        }
    }

    #[test]
    fn a_mark_wins_then_the_header_then_the_page() {
        for (kind, bytes, want) in [
            ("text/plain; charset=iso-8859-1", &b"\x80"[..], "€"),
            (
                "text/plain; charset=windows-1252",
                &b"\xef\xbb\xbf\xc3\xa9"[..],
                "é",
            ),
            (
                "text/plain",
                &b"\xff\xfe\xe9\x00\x3d\xd8\x00\xde"[..],
                "é😀",
            ),
            (
                "text/plain; charset=\"utf-16be\"",
                &b"\x00\x61\x00"[..],
                "a�",
            ),
            (
                "text/html; charset=utf-8",
                &b"<meta charset=ascii>\xc3\xa9"[..],
                "é",
            ),
            ("text/html", &b"<META charset='windows-1251'>\xcf"[..], "П"),
            ("text/html", &b"<meta charset=windows-1250>\xa3"[..], "Ł"),
            ("text/plain; charset=iso-8859-15", &b"\xa4"[..], "€"),
            ("text/csv", &b"\xf0\x9f\x98"[..], "�"),
        ] {
            assert_eq!(read(kind, bytes, false, 1).unwrap().0, want);
        }
        assert_eq!(
            read("text/plain; charset=koi8-r", b"test", false, 4),
            Err(Why::Charset("koi8-r".into()))
        );
        assert_eq!(
            read("application/pdf", b"%PDF", false, 4),
            Err(Why::NotText("application/pdf".into()))
        );
    }

    #[test]
    fn only_usable_results_count_and_snippets_stay_with_their_link() {
        let link = |n| format!("<a class='result__a' href='https://page.example/{n}'>Link {n}</a>");
        let mut html = link(1);
        html.push_str(&"<a class='result__a' href='http://else.example/'>Bad</a><a class='result__snippet'>Wrong</a>".repeat(6));
        for i in 2..=6 {
            html.push_str(&link(i));
        }
        let (text, cut) = read("text/html", html.as_bytes(), true, 3).unwrap();
        assert!(cut);
        assert_eq!(text.matches("https://page.example/").count(), 5);
        assert!(text.contains("Link 5"));
        assert!(!text.contains("Link 6") && !text.contains("Wrong"));
    }

    #[test]
    fn excessive_nesting_and_incomplete_markup_bound_the_output() {
        for html in [
            "<div>".repeat(600),
            format!("<span title='{}", "★".repeat(12000)),
            "<script>unfinished".into(),
        ] {
            let (text, cut) = read("text/html", html.as_bytes(), false, 71).unwrap();
            assert!(cut && !text.contains("unfinished"));
        }
    }

    #[test]
    fn web_search_finds_sources_and_never_visits_a_result() {
        let input = r#"<a class="result__a" href="//duckduckgo.com/l/?uddg=https%3A%2F%2Fpage.example%2F%3Fa%3D%2520%26q%3D2&amp;rut=zzz">Weather <b>forecast</b></a>
          <a class="result__snippet">Today 12 &deg;C</a>
          <a href="https://rust.example/" class='result__a'>Rust</a>
          <a class="result__a" href="javascript:bad">ignored</a>"#;
        let (s, _) = read("text/html", input.as_bytes(), true, 1).unwrap();
        for word in [
            "Weather forecast",
            "https://page.example/?a=%20&q=2",
            "Today 12 °C",
            "https://rust.example/",
        ] {
            assert!(s.contains(word), "{word} in {s}");
        }
        assert!(!s.contains("ignored") && !s.contains("rut="));
        assert_eq!(
            read("text/html", b"rate limited", true, 1),
            Err(Why::Changed)
        );
        let none = read(
            "text/html",
            br#"<div class="no-results">No results</div>"#,
            true,
            1,
        )
        .unwrap();
        assert!(none.0.contains("No results"));
    }
}
