//! One job on a private channel. The channel frames the message, so the final
//! UTF-8 string needs no length. The rows travel as a read-only memory object.
//! Neither endpoint logs the line, rows or diagnostics.

use crate::line::{LINE, STAGES};

/// Only these bytes and a single channel endpoint go to the desktop.
pub const START: [u8; 4] = *b"SW01";
/// Match the total allowance for kept rows.
pub const ROWS_MAX: u64 = 1024 * 1024;
/// Enough context to report a command error without collecting a stream.
pub const ERROR_MAX: usize = 1024;
/// Largest message in either direction.
pub const MAX: usize = 8 + LINE;
const _: () = assert!(MAX <= sumi_abi::MSG_MAX_BYTES && MAX >= 3 + ERROR_MAX);

#[derive(PartialEq, Eq)]
pub struct Job {
    pub line: String,
    pub bytes: u64,
}

#[derive(PartialEq, Eq)]
pub enum Said {
    /// One object even for an empty result. Never keep a cut result.
    Out {
        bytes: u64,
        cut: bool,
    },
    /// One-based position in the pipeline.
    Wrong {
        program: u8,
        status: u8,
        said: String,
    },
    Refused(String),
}

impl Job {
    pub fn encode(&self) -> Option<Vec<u8>> {
        if !(1..=ROWS_MAX).contains(&self.bytes) || !(1..=LINE).contains(&self.line.len()) {
            return None;
        }
        let mut out = self.bytes.to_le_bytes().to_vec();
        out.extend_from_slice(self.line.as_bytes());
        Some(out)
    }

    pub fn decode(msg: &[u8], handles: usize) -> Option<Self> {
        if handles != 1 || !(9..=MAX).contains(&msg.len()) {
            return None;
        }
        let (size, text) = msg.split_at(8);
        let bytes = u64::from_le_bytes(size.try_into().ok()?);
        if !(1..=ROWS_MAX).contains(&bytes) {
            return None;
        }
        Some(Self {
            bytes,
            line: std::str::from_utf8(text).ok()?.into(),
        })
    }
}

impl Said {
    pub fn encode(&self) -> Option<Vec<u8>> {
        let (mut out, text) = match self {
            Self::Out { bytes, cut } if *bytes <= ROWS_MAX => {
                let mut out = vec![0, u8::from(*cut)];
                out.extend_from_slice(&bytes.to_le_bytes());
                return Some(out);
            }
            Self::Wrong {
                program,
                status,
                said,
            } if valid_error(*program, *status) => (vec![1, *program, *status], said),
            Self::Refused(text) => (vec![2], text),
            _ => return None,
        };
        if text.len() > ERROR_MAX {
            return None;
        }
        out.extend_from_slice(text.as_bytes());
        Some(out)
    }

    pub fn decode(msg: &[u8], handles: usize) -> Option<Self> {
        let text = |b: &[u8]| {
            if b.len() > ERROR_MAX {
                return None;
            }
            Some(std::str::from_utf8(b).ok()?.to_owned())
        };
        match (msg, handles) {
            ([0, cut @ 0..=1, size @ ..], 1) => {
                let bytes = u64::from_le_bytes(size.try_into().ok()?);
                (bytes <= ROWS_MAX).then_some(Self::Out {
                    bytes,
                    cut: *cut != 0,
                })
            }
            ([1, program, status, rest @ ..], 0) if valid_error(*program, *status) => {
                Some(Self::Wrong {
                    program: *program,
                    status: *status,
                    said: text(rest)?,
                })
            }
            ([2, rest @ ..], 0) => Some(Self::Refused(text(rest)?)),
            _ => None,
        }
    }
}

fn valid_error(program: u8, status: u8) -> bool {
    (1..=STAGES).contains(&usize::from(program)) && status != 0
}

#[cfg(test)]
mod tests;
