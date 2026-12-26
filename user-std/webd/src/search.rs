use sumi_http::Url;
use sumi_proto::web::{SEARCH_HOST, WORDS_MAX, Why};

/// Only the query comes from the model. The recipient and all other request fields are fixed.
pub fn url(words: &str) -> Result<Url, Why> {
    use std::fmt::Write;
    if words.trim().is_empty() || words.len() > WORDS_MAX || words.chars().any(char::is_control) {
        return Err(Why::Address);
    }
    let mut address = format!("https://{SEARCH_HOST}/html/?q=");
    for b in words.bytes() {
        if b.is_ascii_alphanumeric() || b"-_.~".contains(&b) {
            address.push(char::from(b));
        } else {
            let _ = write!(address, "%{b:02X}");
        }
    }
    Url::parse(&address).map_err(|_| Why::Address)
}

/// An HTML result includes a direct link or a link through DuckDuckGo's redirector.
/// Recover the destination locally. The user can authorize a separate fetch later.
fn destination(href: &str) -> Option<String> {
    let href = crate::html::unescape(href);
    let mut address = if let Some(params) = href
        .strip_prefix("//duckduckgo.com/l/?")
        .or_else(|| href.strip_prefix("https://duckduckgo.com/l/?"))
        .or_else(|| href.strip_prefix("/l/?"))
    {
        let encoded = params.split('&').find_map(|p| p.strip_prefix("uddg="))?;
        let mut bytes = encoded.bytes();
        let mut value = Vec::new();
        let digit = |b: u8| char::from(b).to_digit(16).map(|d| d as u8);
        while let Some(b) = bytes.next() {
            value.push(match b {
                b'%' => digit(bytes.next()?)? * 16 + digit(bytes.next()?)?,
                b'+' => b' ',
                _ => b,
            });
        }
        String::from_utf8(value).ok()?
    } else {
        href
    };
    if let Some((before, _)) = address.split_once('#') {
        address.truncate(before.len());
    }
    crate::page_url(&address).ok()?;
    Some(address)
}

#[derive(Default)]
struct ResultLink {
    title: String,
    address: String,
    snippet: String,
}

#[derive(Default)]
enum Capture {
    #[default]
    None,
    Title,
    Snippet,
}

/// The selector names here are specific to DuckDuckGo's HTML search. A different
/// layout, a challenge or an error page cannot stand in for an empty answer.
#[derive(Default)]
pub(crate) struct Results {
    links: Vec<ResultLink>,
    capture: Capture,
    accept_snippet: bool,
    no_results: bool,
    cut: bool,
}

impl Results {
    pub(crate) fn tag(&mut self, tag: &str, params: &str) {
        use crate::html::attr;
        if tag == "/a" {
            self.capture = Capture::None;
            return;
        }
        let class = attr(params, "class").unwrap_or_default();
        let has = |value| class.split_ascii_whitespace().any(|c| c == value);
        self.no_results |= has("no-results") || has("no-results__message");
        if tag != "a" {
            return;
        }
        self.capture = Capture::None;
        if has("result__a") {
            // A skipped link's snippet never belongs to the preceding result.
            self.accept_snippet = false;
            if self.links.last().is_some_and(|link| link.title.is_empty()) {
                self.links.pop();
            }
            let Some(address) = attr(params, "href").as_deref().and_then(destination) else {
                return;
            };
            if self.links.len() >= 5 {
                self.cut = true;
                return;
            }
            self.links.push(ResultLink {
                address,
                ..ResultLink::default()
            });
            self.accept_snippet = true;
            self.capture = Capture::Title;
        } else if has("result__snippet") && self.accept_snippet {
            self.accept_snippet = false;
            self.capture = Capture::Snippet;
        }
    }

    pub(crate) fn put(&mut self, c: char) {
        let Some(link) = self.links.last_mut() else {
            return;
        };
        let (text, limit) = match self.capture {
            Capture::None => return,
            Capture::Title => (&mut link.title, 256),
            Capture::Snippet => (&mut link.snippet, 640),
        };
        if text.len() + c.len_utf8() > limit {
            self.cut = true;
            text.push('…');
            self.capture = Capture::None;
        } else if c.is_whitespace() || c.is_control() {
            if !text.is_empty() && !text.ends_with(' ') {
                text.push(' ');
            }
        } else {
            text.push(c);
        }
    }

    pub(crate) fn end(self) -> Result<(String, bool), Why> {
        use std::fmt::Write;
        let mut text = String::new();
        for link in &self.links {
            if link.title.trim().is_empty() {
                continue;
            }
            let _ = writeln!(
                text,
                "{}\n{}\n{}\n",
                link.title.trim(),
                link.address,
                link.snippet.trim()
            );
        }
        if text.is_empty() {
            if !self.no_results {
                return Err(Why::Changed);
            }
            return Ok(("No results.".into(), false));
        }
        Ok((text, self.cut))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn repeated_snippets_cannot_grow_the_result() {
        let mut results = Results::default();
        results.tag("a", "class='result__a' href='https://page.example/a'");
        results.put('a');
        for _ in 0..1000 {
            results.tag("a", "class='result__snippet'");
            for _ in 0..641 {
                results.put('b');
            }
            results.tag("/a", "");
        }
        let (text, cut) = results.end().unwrap();
        assert!(text.len() < 700);
        assert!(cut, "an excerpt was shortened");
    }

    #[test]
    fn a_shortened_title_does_not_hide_the_snippet_or_next_link() {
        let mut results = Results::default();
        results.tag("a", "class='result__a' href='https://page.example/a'");
        for _ in 0..86 {
            results.put('雨');
        }
        results.tag("/a", "");
        results.tag("a", "class='result__snippet'");
        results.put('A');
        results.tag("/a", "");
        results.tag("a", "class='result__a' href='https://page.example/b'");
        results.put('B');
        results.tag("/a", "");
        let (text, cut) = results.end().unwrap();
        assert!(cut);
        assert!(text.contains("…\nhttps://page.example/a\nA\n"));
        assert!(text.contains("B\nhttps://page.example/b"));
    }
    #[test]
    fn only_query_words_go_to_search() {
        let url = url("São Tomé &x=1?+#").unwrap();
        assert_eq!(
            url.path(),
            "/html/?q=S%C3%A3o%20Tom%C3%A9%20%26x%3D1%3F%2B%23"
        );
        assert!(url.secure());
        assert_eq!(url.host().label(), SEARCH_HOST);
    }
    #[test]
    fn bad_links_stay_out() {
        for value in [
            "//duckduckgo.com/l/?uddg=%GG",
            "javascript:bad",
            "http://wrong.example/",
            "https://secret.local/",
            "https://a@b.example/",
        ] {
            assert!(destination(value).is_none());
        }
    }
}
