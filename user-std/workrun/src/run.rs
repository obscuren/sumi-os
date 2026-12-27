//! Keep the result only when the whole pipeline completed.

use crate::wire::{ERROR_MAX, ROWS_MAX, Said};

#[derive(Default)]
pub(crate) struct Diagnostic(Vec<u8>);

impl Diagnostic {
    pub fn add(&mut self, data: &[u8]) {
        let n = data.len().min(ERROR_MAX - self.0.len());
        self.0.extend_from_slice(&data[..n]);
    }

    pub fn message(self) -> String {
        let mut text = String::from_utf8_lossy(&self.0).into_owned();
        text.truncate(text.floor_char_boundary(ERROR_MAX));
        text
    }
}

#[derive(Default)]
pub(crate) struct Output {
    data: Vec<u8>,
    cut: bool,
}

impl Output {
    /// Stop the pipeline as soon as the result cannot be kept.
    pub fn add(&mut self, data: &[u8]) -> bool {
        if data.len() > ROWS_MAX as usize - self.data.len() {
            self.cut = true;
        } else {
            self.data.extend_from_slice(data);
        }
        self.cut
    }

    /// Only the Rust tools reserve 141 for a broken pipe. An awk program can
    /// exit with any status. The runner observes its downstream pipe directly.
    pub fn finish(self, stages: Vec<(&str, u8, Diagnostic)>) -> (Said, Vec<u8>) {
        if self.cut {
            return (
                Said::Out {
                    bytes: 0,
                    cut: true,
                },
                Vec::new(),
            );
        }
        let count = stages.len();
        for (i, (program, status, diagnostic)) in stages.into_iter().enumerate() {
            if status == 0
                || (program != "awk" && status == 141 && i + 1 < count)
                || (program == "grep" && status == 1)
            {
                continue;
            }
            return (
                Said::Wrong {
                    program: (i + 1) as u8,
                    status,
                    said: diagnostic.message(),
                },
                Vec::new(),
            );
        }
        (
            Said::Out {
                bytes: self.data.len() as u64,
                cut: false,
            },
            self.data,
        )
    }
}

#[cfg(test)]
mod tests;
