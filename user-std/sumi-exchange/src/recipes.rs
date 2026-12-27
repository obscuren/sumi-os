//! Private channel between the sealed assistant and its session broker.
//! Each request transfers a fresh reply channel. Success is one message
//! with no handles. Closing without a reply means the request failed.

#[cfg(target_os = "sumi")]
pub mod client;

pub const MAX: usize = 24;
pub const FILE_MAX: usize = 8192 + 256;
const NAME_MAX: usize = 64;
pub const REQUEST_MAX: usize = 4 + 16 + 1 + NAME_MAX;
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
    /// Window generation and launch number, both from a checked window row.
    AppList(u64, u64),
    AppRead(u64, u64, &'a str),
}

impl<'a> Request<'a> {
    pub fn target(self) -> Option<(u64, u64)> {
        match self {
            Self::List | Self::Read(_) => None,
            Self::AppList(g, w) | Self::AppRead(g, w, _) => Some((g, w)),
        }
    }

    pub fn encode(self) -> Option<Vec<u8>> {
        let tag = match self {
            Self::List => b"SKL1",
            Self::Read(_) => b"SKR1",
            Self::AppList(..) => b"SAL1",
            Self::AppRead(..) => b"SAR1",
        };
        let mut b = tag.to_vec();
        if let Some((g, w)) = self.target() {
            if g == 0 || w == 0 {
                return None;
            }
            b.extend_from_slice(&g.to_le_bytes());
            b.extend_from_slice(&w.to_le_bytes());
        }
        if let Self::Read(name) | Self::AppRead(_, _, name) = self {
            put_name(&mut b, name)?;
        }
        Some(b)
    }

    pub fn decode(b: &'a [u8]) -> Option<Self> {
        let (tag, mut rest) = b.split_first_chunk::<4>()?;
        let request = match tag {
            b"SKL1" => Self::List,
            b"SKR1" => Self::Read(take_name(&mut rest)?),
            b"SAL1" | b"SAR1" => {
                let (g, after) = rest.split_first_chunk::<8>()?;
                let (w, after) = after.split_first_chunk::<8>()?;
                let (g, w) = (u64::from_le_bytes(*g), u64::from_le_bytes(*w));
                if g == 0 || w == 0 {
                    return None;
                }
                rest = after;
                if tag == b"SAL1" {
                    Self::AppList(g, w)
                } else {
                    Self::AppRead(g, w, take_name(&mut rest)?)
                }
            }
            _ => return None,
        };
        rest.is_empty().then_some(request)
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
