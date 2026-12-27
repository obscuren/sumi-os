//! Sending a request that the user approved, and quoting the result for a model.

use std::fmt;

use sumi_exchange::semantics::quoted;
use sumi_proto::web::{self, Ask, SEARCH_HOST, Why, fetch_host};

use crate::context::{BEGIN, END};
use crate::{Code, Error, Outcome, Result, Stop};

/// A client of the web service. The caller decides when it may send a request.
/// [`Service`](crate::Service) needs `/svc/web` in the program's view.
///
/// ```
/// use sumi_ai::{Pages, Stop, Web, WebText, fake::Fake};
/// use sumi_proto::web::Ask;
///
/// let web = Fake::new().web(Ok(WebText { text: "Report".into(), cut: false }));
/// let url = "https://page.example/report";
/// let request = Ask::Page { address: url.into() };
/// // In Kokoro the person has already approved sending this address.
/// let text = Web::ask(&web, &request, &Stop::new())?;
/// let mut pages = Pages::default();
/// pages.keep(url.into(), text);
/// assert_eq!(web.web_asked(), [request]);
/// # Ok::<(), sumi_ai::Error>(())
/// ```
pub trait Web {
    /// Whether a connection can be opened now. This sends nothing to a website.
    fn is_there(&self) -> bool;

    /// Sends one approved request and waits for the entire reply. A stop closes the
    /// connection. It cannot recall anything that has already left the computer.
    ///
    /// # Errors
    ///
    /// [`Error::Stopped`] on cancellation, [`Error::Web`] for a failed request, or a
    /// service error. Use [`web_error`] to describe the failure to the person.
    fn ask(&self, what: &Ask, stop: &Stop) -> Result<WebText>;
}

/// The text of a public page or a list of search results. Treat it as untrusted input.
#[derive(Clone, PartialEq, Eq)]
pub struct WebText {
    /// At most [`web::ANSWER_MAX`] bytes.
    pub text: String,
    /// The service shortened page text, a search title or an excerpt, or omitted results.
    pub cut: bool,
}

impl fmt::Debug for WebText {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("WebText")
            .field("bytes", &self.text.len())
            .field("cut", &self.cut)
            .finish()
    }
}

pub(crate) fn encode(what: &Ask) -> Result<Vec<u8>> {
    if let Ask::Page { address } = what
        && fetch_host(address).is_none()
    {
        return Err(Error::Web(Why::Address));
    }
    let mut request = vec![0; web::ASK_MAX];
    let size = what.encode(&mut request).map_err(|_| Error::TooLong)?;
    request.truncate(size);
    Ok(request)
}

/// One conversation's last page. Replace this with [`Pages::default()`] for a new conversation.
#[derive(Default)]
pub struct Pages {
    last: Option<(String, WebText)>,
}

impl Pages {
    /// Keep a page under the exact address used for its request. Forget the previous one.
    pub fn keep(&mut self, url: String, mut text: WebText) {
        if text.text.len() > web::ANSWER_MAX {
            text.text
                .truncate(text.text.floor_char_boundary(web::ANSWER_MAX));
            text.cut = true;
        }
        text.text.shrink_to_fit();
        self.last = Some((url, text));
    }

    /// The given part of the last page, for [`crate::Looking::ran`]. Returns `None` if
    /// there is no such page. Only the first part can require a network request.
    #[must_use]
    pub fn part(&self, url: &str, part: u32, code: &Code) -> Option<Outcome> {
        let (key, text) = self.last.as_ref()?;
        if key != url {
            return None;
        }
        Some(page(fetch_host(url)?, text, part, code))
    }
}

/// Keep room in the 16 KiB result for the source, part number and delimiters.
/// Count bytes after quoting as a single string. Quoting each line separately
/// takes less room than escaping the line breaks.
const PART: usize = 12 * 1024;

/// Divide at a line break when possible. A long line continues in the next part.
/// Every byte belongs to exactly one part, even in a page without line breaks.
fn parts(mut text: &str) -> Vec<&str> {
    let mut out = Vec::new();
    loop {
        let mut n = text.floor_char_boundary(PART - 2);
        loop {
            let size = quoted(&text[..n]).len();
            if size <= PART {
                break;
            }
            // Every omitted byte saves at least one byte. Halve first when
            // there are many escapes, so even a page of quotes makes progress.
            n = text.floor_char_boundary(n - (size - PART).min(n / 2));
        }
        if n == text.len() {
            out.push(text);
            return out;
        }
        if let Some(at) = text[..n].rfind('\n') {
            n = at + 1;
        }
        out.push(&text[..n]);
        text = &text[n..];
    }
}

/// No line of outside text can begin or end the part, even if somebody guessed
/// the code. Looking also removes the code and special signs before sending.
fn outside(text: &str, code: &Code) -> String {
    let mut out = code.write(BEGIN);
    for line in text.split_terminator('\n') {
        out.push_str(&quoted(line));
        out.push('\n');
    }
    out + code.write(END).trim_end()
}

fn page(host: &str, text: &WebText, part: u32, code: &Code) -> Outcome {
    let parts = parts(&text.text);
    let count = parts.len();
    let Some(body) = part.checked_sub(1).and_then(|i| parts.get(i as usize)) else {
        return Outcome::Bad(format!("Sumi: Give a part number from 1 to {count}."));
    };
    let mut info = format!("Sumi: From {host}. Part {part} of {count}.");
    if part < count as u32 {
        info.push_str(" Use WebFetch with the same URL and the next part number to read more.");
    }
    if text.cut {
        info.push_str(" The service left out the end of the page.");
    }
    Outcome::Good(info + "\n" + &outside(body, code))
}

/// The sentence for the person, from the request and its error. A server's own
/// explanation is never used as instructions or logged.
#[must_use]
pub fn web_error(what: &Ask, error: &Error) -> String {
    let host = match what {
        Ask::Page { address } => fetch_host(address).unwrap_or("The website"),
        Ask::Lookup { .. } => SEARCH_HOST,
    };
    match error {
        Error::Web(why) => reason(host, why),
        Error::NoService => "The web service is unavailable.".into(),
        Error::Gone => "The web service stopped before it could answer.".into(),
        Error::Stopped => "The web request was stopped.".into(),
        Error::Busy => "The web service is busy. Try again in a moment.".into(),
        Error::TooLong => "These words do not fit a web request.".into(),
        _ => "The web service could not answer.".into(),
    }
}

pub(crate) fn reason(host: &str, why: &Why) -> String {
    match why {
        Why::Offline => "There is no network connection.".into(),
        Why::NoSuchHost => format!("Could not find {host}."),
        Why::Inside => format!("{host} is inside this network or uses a reserved address."),
        Why::Address => "Give a public HTTPS address on port 443.".into(),
        Why::Elsewhere(_) => {
            format!(
                "{host} suggested another website. {} did not follow the redirect.",
                crate::assistant_name()
            )
        }
        Why::Certificate(_) => format!("The certificate of {host} was refused."),
        Why::NoDate => "Set the date and time before using HTTPS.".into(),
        Why::Status(status) => format!("{host} replied with HTTP status {status}."),
        Why::NotText(kind) => format!("Cannot read {} as text.", quoted(kind)),
        Why::Charset(name) => format!("Cannot read the character set {}.", quoted(name)),
        Why::Silent => format!("{host} did not answer in time."),
        Why::Broken => format!("Could not read the answer from {host}."),
        Why::Changed => "The search service sent an unfamiliar page.".into(),
    }
}

/// The result for [`crate::Looking::ran`]. For a page this returns the first part.
/// Keep successful page replies in [`Pages`] to provide later parts locally.
/// The user refusing permission is separate. Give [`Outcome::Declined`] directly.
#[must_use]
pub fn web_result(what: &Ask, came: Result<WebText>, code: &Code) -> Outcome {
    match came {
        Ok(text) => match what {
            Ask::Page { address } => match fetch_host(address) {
                Some(host) => page(host, &text, 1, code),
                None => Outcome::Bad("Sumi: Give a public HTTPS address.".into()),
            },
            Ask::Lookup { .. } => {
                let parts = parts(&text.text);
                let mut info = format!("Sumi: Search results from {SEARCH_HOST}.");
                if text.cut || parts.len() > 1 {
                    info.push_str(" Some search results or text were left out.");
                }
                Outcome::Good(info + "\n" + &outside(parts[0], code))
            }
        },
        Err(error) => {
            let mut message = format!("Sumi: {}", web_error(what, &error));
            if let Error::Web(Why::Elsewhere(address)) = &error
                && fetch_host(address).is_some()
            {
                message.push_str(" Here is the address it suggested.\n");
                message.push_str(&outside(address, code));
            }
            Outcome::Silent(message)
        }
    }
}

#[cfg(test)]
mod tests;
