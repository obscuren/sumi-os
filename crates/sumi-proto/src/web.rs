//! The web service protocol for `/svc/web` (Kokoro tools design §9).
//!
//! A connection carries one [`Ask`]. Its reply is a bare [`OK`] header if the
//! request was accepted. The client then sends one [`Next`] at a time until it receives
//! [`Part::End`] or [`Part::Failed`]. Closing the connection cancels the request. A second
//! `Ask` is invalid. If the service is [`BUSY`](crate::BUSY), wait before trying again.
//!
//! No message carries handles. The block `0x1b00` to `0x1b0f` belongs to this protocol.
//! Each kind is one byte. Every string has its length in bytes as a little-endian `u16`
//! followed by that many bytes of UTF-8. Each text part is a complete string on its own.
//! The endpoints enforce order and the total size of an answer. The codec checks the
//! spelling of an address only for visible ASCII. The service must still check where
//! it may connect, and the client decides whether it may send a request at all.
//!
//! The words of requests, replies and failures are private. Their `Debug` forms omit them.

use alloc::string::String;
use core::fmt;

use sumi_abi::MSG_MAX_BYTES;

use crate::header::{Body, HEADER_LEN, Header, Reader, Writer, codec};
use crate::{BAD_MESSAGE, OK, Status};

/// The service path in a client's view.
pub const PATH: &str = "/svc/web";
/// [`Ask`] and its reply without a body.
pub const ASK: u32 = 0x1b00;
/// [`Next`] and its reply [`Part`].
pub const NEXT: u32 = 0x1b01;

/// The search recipient shown before consent. Only the service builds the query string.
pub const SEARCH_HOST: &str = "html.duckduckgo.com";
/// The most bytes in search words.
pub const WORDS_MAX: usize = 256;
/// The most bytes in a page address or a redirect to another host.
pub const ADDRESS_MAX: usize = 2048;
/// The most bytes of text in a single part.
pub const TEXT_MAX: usize = 32 * 1024;
/// The most bytes of text in all parts combined.
pub const ANSWER_MAX: usize = 256 * 1024;
/// The most bytes in a certificate error from the TLS library.
pub const CERTIFICATE_MAX: usize = 1024;
/// The most bytes in a media type or character set name.
pub const NAME_MAX: usize = 64;

/// The longest request, including the header, kind and length.
pub const ASK_MAX: usize = HEADER_LEN + 3 + ADDRESS_MAX;
/// The longest reply, including the header, kind and length.
pub const REPLY_MAX: usize = HEADER_LEN + 3 + TEXT_MAX;
const _: () = assert!(WORDS_MAX <= ADDRESS_MAX);
const _: () = assert!(NAME_MAX <= ADDRESS_MAX && CERTIFICATE_MAX <= ADDRESS_MAX);
// A failure has one more byte for the kind of reason.
const _: () = assert!(ADDRESS_MAX < TEXT_MAX && REPLY_MAX <= MSG_MAX_BYTES);

fn require(valid: bool) -> Result<(), Status> {
    if valid { Ok(()) } else { Err(BAD_MESSAGE) }
}

fn address_ok(address: &str) -> bool {
    !address.is_empty()
        && address.len() <= ADDRESS_MAX
        && address.bytes().all(|b| b.is_ascii_graphic())
}

/// The host of a URL a client can show for approval, exactly as written.
/// A fragment is local to the reader. Remove it before showing or sending the URL.
/// The service also checks the destination and resolved addresses for every hop.
#[must_use]
pub fn fetch_host(address: &str) -> Option<&str> {
    if !address_ok(address) || address.contains(['#', '\\']) {
        return None;
    }
    let (scheme, rest) = address.split_once("://")?;
    let authority = rest.split(['/', '?']).next()?;
    let host = authority.strip_suffix(":443").unwrap_or(authority);
    if !scheme.eq_ignore_ascii_case("https")
        || host.len() > 253
        || !host.contains('.')
        || !host
            .rsplit('.')
            .next()?
            .bytes()
            .any(|b| b.is_ascii_alphabetic())
        || host.split('.').any(|label| {
            label.is_empty()
                || label.len() > 63
                || label.starts_with('-')
                || label.ends_with('-')
                || !label
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b == b'-')
        })
    {
        return None;
    }
    Some(host)
}

fn words_ok(words: &str) -> bool {
    !words.trim().is_empty() && !words.chars().any(char::is_control)
}

/// The only text to send on behalf of this call. Search words must contain
/// something besides whitespace and no control characters.
#[derive(Clone, PartialEq, Eq)]
pub enum Ask {
    /// Kind 2. Kind 1 is reserved. Up to [`ADDRESS_MAX`] bytes, all visible ASCII without spaces.
    Page { address: String },
    /// Kind 3. Up to [`WORDS_MAX`] bytes.
    Lookup { words: String },
}

impl Ask {
    fn check(&self) -> Result<(), Status> {
        require(match self {
            Self::Page { address } => address_ok(address),
            Self::Lookup { words } => words.len() <= WORDS_MAX && words_ok(words),
        })
    }
}

impl fmt::Debug for Ask {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Page { .. } => "Page",
            Self::Lookup { .. } => "Lookup",
        })
    }
}

impl<'a> Body<'a> for Ask {
    const ORDINAL: u32 = ASK;

    fn write(&self, w: &mut Writer<'_>) -> Result<(), Status> {
        self.check()?;
        let (kind, text, max) = match self {
            Self::Page { address } => (2, address, ADDRESS_MAX),
            Self::Lookup { words } => (3, words, WORDS_MAX),
        };
        w.u8(kind)?;
        w.str16(text, max)
    }

    fn read(h: &Header, r: &mut Reader<'a>) -> Result<Self, Status> {
        require(h.status == OK)?;
        let ask = match r.u8()? {
            2 => Self::Page {
                address: r.str16(ADDRESS_MAX)?.into(),
            },
            3 => Self::Lookup {
                words: r.str16(WORDS_MAX)?.into(),
            },
            _ => return Err(BAD_MESSAGE),
        };
        ask.check()?;
        Ok(ask)
    }
}
codec!(Ask);

/// Request one more part. The body is empty.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Next;

impl<'a> Body<'a> for Next {
    const ORDINAL: u32 = NEXT;

    fn write(&self, _: &mut Writer<'_>) -> Result<(), Status> {
        Ok(())
    }

    fn read(h: &Header, _: &mut Reader<'a>) -> Result<Self, Status> {
        require(h.status == OK)?;
        Ok(Self)
    }
}
codec!(Next);

/// The reply to [`Next`]. An empty answer needs only an [`End`](Part::End).
#[derive(Clone, PartialEq, Eq)]
pub enum Part {
    /// Kind 1. From one to [`TEXT_MAX`] bytes.
    Text(String),
    /// Kind 2. One byte, 1 when the service truncated text or results, 0 otherwise.
    /// This includes limits below [`ANSWER_MAX`], such as a shortened search excerpt.
    End { cut: bool },
    /// Kind 3. A reason code and any fields it carries.
    Failed(Why),
}

impl fmt::Debug for Part {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Text(text) => f.debug_struct("Text").field("bytes", &text.len()).finish(),
            Self::End { cut } => f.debug_struct("End").field("cut", cut).finish(),
            Self::Failed(why) => f.debug_tuple("Failed").field(why).finish(),
        }
    }
}

impl<'a> Body<'a> for Part {
    const ORDINAL: u32 = NEXT;

    fn write(&self, w: &mut Writer<'_>) -> Result<(), Status> {
        match self {
            Self::Text(text) => {
                require(!text.is_empty())?;
                w.u8(1)?;
                w.str16(text, TEXT_MAX)
            }
            Self::End { cut } => {
                w.u8(2)?;
                w.bool(*cut)
            }
            Self::Failed(why) => {
                w.u8(3)?;
                why.write(w)
            }
        }
    }

    fn read(h: &Header, r: &mut Reader<'a>) -> Result<Self, Status> {
        require(h.status == OK)?;
        match r.u8()? {
            1 => {
                let text = r.str16(TEXT_MAX)?;
                require(!text.is_empty())?;
                Ok(Self::Text(text.into()))
            }
            2 => Ok(Self::End { cut: r.bool()? }),
            3 => Ok(Self::Failed(Why::read(r)?)),
            _ => Err(BAD_MESSAGE),
        }
    }
}
codec!(Part);

/// A failure carries only its kind and, for five kinds, a bounded detail.
#[derive(Clone, PartialEq, Eq)]
pub enum Why {
    Offline,
    NoSuchHost,
    Inside,
    Address,
    /// An address on another host, with the same limits as [`Ask::Page`].
    Elsewhere(String),
    /// The TLS library's explanation in printable ASCII, at most [`CERTIFICATE_MAX`] bytes.
    Certificate(String),
    NoDate,
    /// The three-digit HTTP status, encoded as a little-endian `u16`.
    Status(u16),
    /// A media type of at most [`NAME_MAX`] bytes in `[a-z0-9.+/-]`.
    NotText(String),
    /// A character set name of at most [`NAME_MAX`] bytes in `[a-zA-Z0-9._+-]`.
    Charset(String),
    Silent,
    Broken,
    /// The search provider returned an unsupported page. Reason 13 is reserved.
    Changed,
}

impl Why {
    fn kind(&self) -> u8 {
        match self {
            Self::Offline => 1,
            Self::NoSuchHost => 2,
            Self::Inside => 3,
            Self::Address => 4,
            Self::Elsewhere(_) => 5,
            Self::Certificate(_) => 6,
            Self::NoDate => 7,
            Self::Status(_) => 8,
            Self::NotText(_) => 9,
            Self::Charset(_) => 10,
            Self::Silent => 11,
            Self::Broken => 12,
            Self::Changed => 14,
        }
    }

    fn check(&self) -> Result<(), Status> {
        require(match self {
            Self::Elsewhere(url) => address_ok(url),
            Self::Certificate(why) => {
                why.len() <= CERTIFICATE_MAX
                    && !why.trim().is_empty()
                    && why.bytes().all(|b| b.is_ascii_graphic() || b == b' ')
            }
            Self::Status(code) => (100..=999).contains(code),
            Self::NotText(name) => {
                !name.is_empty()
                    && name.len() <= NAME_MAX
                    && name.bytes().all(|b| {
                        b.is_ascii_lowercase() || b.is_ascii_digit() || b".+/-".contains(&b)
                    })
            }
            Self::Charset(name) => {
                !name.is_empty()
                    && name.len() <= NAME_MAX
                    && name
                        .bytes()
                        .all(|b| b.is_ascii_alphanumeric() || b"._+-".contains(&b))
            }
            _ => true,
        })
    }

    fn write(&self, w: &mut Writer<'_>) -> Result<(), Status> {
        self.check()?;
        w.u8(self.kind())?;
        match self {
            Self::Elsewhere(address) => w.str16(address, ADDRESS_MAX),
            Self::Certificate(why) => w.str16(why, CERTIFICATE_MAX),
            Self::Status(code) => w.u16(*code),
            Self::NotText(name) | Self::Charset(name) => w.str16(name, NAME_MAX),
            _ => Ok(()),
        }
    }

    fn read(r: &mut Reader<'_>) -> Result<Self, Status> {
        let why = match r.u8()? {
            1 => Self::Offline,
            2 => Self::NoSuchHost,
            3 => Self::Inside,
            4 => Self::Address,
            5 => Self::Elsewhere(r.str16(ADDRESS_MAX)?.into()),
            6 => Self::Certificate(r.str16(CERTIFICATE_MAX)?.into()),
            7 => Self::NoDate,
            8 => Self::Status(r.u16()?),
            9 => Self::NotText(r.str16(NAME_MAX)?.into()),
            10 => Self::Charset(r.str16(NAME_MAX)?.into()),
            11 => Self::Silent,
            12 => Self::Broken,
            14 => Self::Changed,
            _ => return Err(BAD_MESSAGE),
        };
        why.check()?;
        Ok(why)
    }
}

impl fmt::Debug for Why {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_tuple("Why").field(&self.kind()).finish()
    }
}

#[cfg(test)]
mod tests;
