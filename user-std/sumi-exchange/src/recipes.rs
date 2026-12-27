//! Private channel between the sealed assistant and its session broker.
//! Each request transfers a fresh reply channel. Success is one message
//! with no handles. Closing without a reply means the request failed.

#[cfg(target_os = "sumi")]
pub mod client;

pub const MAX: usize = 24;
pub const FILE_MAX: usize = 8192 + 256;
const NAME_MAX: usize = 64;
pub const REQUEST_MAX: usize = 5 + NAME_MAX;
pub const REPLY_MAX: usize = 6 + FILE_MAX;
const _: () = assert!(5 + MAX * (1 + NAME_MAX) <= REPLY_MAX);

/// A single folder name, also used in the sealed catalogue.
#[must_use]
pub fn valid_name(name: &str) -> bool {
    name.len() <= NAME_MAX
        && name.split('-').all(|word| {
            !word.is_empty()
                && word
                    .bytes()
                    .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit())
        })
}

fn put_name(b: &mut Vec<u8>, name: &str) -> Option<()> {
    if !valid_name(name) {
        return None;
    }
    b.push(name.len() as u8);
    b.extend_from_slice(name.as_bytes());
    Some(())
}

fn take_name<'a>(b: &mut &'a [u8]) -> Option<&'a str> {
    let (&n, rest) = b.split_first()?;
    let (word, rest) = rest.split_at_checked(usize::from(n))?;
    let name = str::from_utf8(word).ok()?;
    *b = rest;
    valid_name(name).then_some(name)
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Request<'a> {
    List,
    Read(&'a str),
}

impl<'a> Request<'a> {
    pub fn encode(self) -> Option<Vec<u8>> {
        match self {
            Self::List => Some(b"SKL1".to_vec()),
            Self::Read(name) => {
                let mut b = b"SKR1".to_vec();
                put_name(&mut b, name)?;
                Some(b)
            }
        }
    }

    pub fn decode(b: &'a [u8]) -> Option<Self> {
        if b == b"SKL1" {
            return Some(Self::List);
        }
        let mut rest = b.strip_prefix(b"SKR1")?;
        let name = take_name(&mut rest)?;
        rest.is_empty().then_some(Self::Read(name))
    }
}

#[derive(PartialEq, Eq)]
pub enum Reply {
    /// Strictly increasing, with no duplicates.
    Names(Vec<String>),
    /// The exact file, to be checked by the assistant before use.
    File(Vec<u8>),
}

impl Reply {
    pub fn encode(&self) -> Option<Vec<u8>> {
        match self {
            Self::Names(names) if names.len() <= MAX && names.is_sorted_by(|a, b| a < b) => {
                let mut b = b"SKN1".to_vec();
                b.push(names.len() as u8);
                for name in names {
                    put_name(&mut b, name)?;
                }
                Some(b)
            }
            Self::File(file) if file.len() <= FILE_MAX => {
                let mut b = b"SKF1".to_vec();
                b.extend_from_slice(&(file.len() as u16).to_le_bytes());
                b.extend_from_slice(file);
                Some(b)
            }
            _ => None,
        }
    }

    pub fn decode(b: &[u8]) -> Option<Self> {
        if let Some(data) = b.strip_prefix(b"SKF1") {
            let (size, bytes) = data.split_first_chunk::<2>()?;
            if bytes.len() > FILE_MAX || bytes.len() != usize::from(u16::from_le_bytes(*size)) {
                return None;
            }
            return Some(Self::File(bytes.to_vec()));
        }
        let (&count, mut rest) = b.strip_prefix(b"SKN1")?.split_first()?;
        if usize::from(count) > MAX {
            return None;
        }
        let mut names = Vec::new();
        for _ in 0..count {
            let name = take_name(&mut rest)?;
            if names
                .last()
                .is_some_and(|last: &String| last.as_str() >= name)
            {
                return None;
            }
            names.push(name.to_owned());
        }
        rest.is_empty().then_some(Self::Names(names))
    }
}

#[cfg(test)]
mod tests;
