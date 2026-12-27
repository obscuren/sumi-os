//! Rows for an isolated command, and its output as a new set of kept rows.

use sumi_exchange::find::{CELL, CELLS, COLUMNS, NAME};
use sumi_exchange::semantics::Worth;

use super::*;
use crate::context::{BEGIN, END};
use crate::found::show_rows;
use crate::looking::{RESULT, cut};
use crate::seen::said;
use crate::tools::FIRST;

/// Tell the model which separators were used even if none of its first rows had one.
const INPUT: &str =
    "In input cells, tabs and line breaks count as spaces. Output numbers have no unit.";
const TOO_LARGE: &str =
    "Sumi: At most 20,000 rows, 100,000 cells and 1 MiB can be kept. No rows were kept.";

impl KeptRows {
    /// All input rows in order, without titles. Each ends in a newline and a tab
    /// separates adjacent cells. Known amounts are written without the unit.
    ///
    /// # Errors
    ///
    /// The sentence for the model if writing out the amounts would take over 1 MiB.
    pub fn lines(&self) -> Result<Vec<u8>, String> {
        // A packed amount takes at least 10 bytes and needs at most 22 here.
        let mut out = Vec::with_capacity((3 * self.bytes).min(BYTES));
        for at in 0..self.rows.len() {
            for (index, column) in self.columns.iter().enumerate() {
                let cell = self.rows.cell(at, index);
                let text = match (&column.worth, cell.amount) {
                    (Some(worth), Some(value)) => crate::csv::decimal(worth, value),
                    _ => cell.text,
                };
                if text.len() + 1 > BYTES - out.len() {
                    return Err("Sumi: The input exceeds 1 MiB. Keep fewer rows first.".into());
                }
                out.extend(text.bytes().map(|b| match b {
                    b'\t' | b'\n' | b'\r' => b' ',
                    _ => b,
                }));
                out.push(if index + 1 == self.columns.len() {
                    b'\n'
                } else {
                    b'\t'
                });
            }
        }
        Ok(out)
    }
}

/// A refusal from the runner or a diagnostic from a command. Both can contain
/// untrusted text such as a program name or the contents of a row.
#[must_use]
pub fn work_error(message: &str, code: &Code) -> Outcome {
    let mut text = String::from("Sumi: The command failed. No rows were kept.\n");
    text.push_str(&code.write(BEGIN));
    text.push_str(&said(message));
    text.push('\n');
    text.push_str(code.write(END).trim_end());
    Outcome::Bad(cut(&text, RESULT))
}

pub(crate) fn check_titles(titles: &[String]) -> Result<(), String> {
    if !(1..=COLUMNS).contains(&titles.len()) {
        return Err(format!("Sumi: Give 1 to {COLUMNS} column titles."));
    }
    if titles
        .iter()
        .any(|title| title.trim().is_empty() || title.len() > NAME)
    {
        return Err(format!(
            "Sumi: Each column needs a title of 1 to {NAME} bytes."
        ));
    }
    Ok(())
}

impl Kept {
    /// Keep a complete result from a command on these rows. The caller must
    /// associate the returned name with the source window and drop the names in
    /// `Outcome::Kept::gone`. Empty output succeeds without creating a set.
    ///
    /// A cut result, a malformed row or an oversized result gives [`Outcome::Bad`].
    /// In that case the existing sets are untouched.
    #[must_use]
    pub fn worked(&mut self, titles: &[String], out: &[u8], cut: bool, code: &Code) -> Outcome {
        if cut || out.len() > BYTES {
            return Outcome::Bad("Sumi: The output exceeded 1 MiB. No rows were kept.".into());
        }
        if let Err(why) = check_titles(titles) {
            return Outcome::Bad(why);
        }
        if out.is_empty() {
            return Outcome::Good("Sumi: The command produced no rows. Nothing was kept.".into());
        }
        let (columns, rows) = match parse(titles, out) {
            Ok(data) => data,
            Err(why) => return Outcome::Bad(why),
        };
        let size = bytes(&columns, rows.size());
        let Some(gone) = self.make_room(rows.len(), size) else {
            return Outcome::Bad(TOO_LARGE.into());
        };
        let count = rows.len();
        let name = self.add(columns, rows, size);
        let new = New { name, gone };
        let mut text = format!("Sumi: {INPUT}\n{}", code.write(BEGIN));
        text.push_str("Command result.");
        new.describe(&mut text, count as u64);
        let preview = count.min(usize::from(FIRST));
        if preview < count {
            text.push_str(&format!(" Showing the first {preview} rows."));
        }
        text.push('\n');
        if let Some(kept) = self.all.back() {
            let shown = (0..preview).map(|at| kept.rows.row(at));
            show_rows(&mut text, &kept.columns, shown);
        }
        text.push_str(code.write(END).trim_end());
        Outcome::Kept {
            text: crate::looking::cut(&text, RESULT),
            name: new.name,
            gone: new.gone,
        }
    }
}

/// Check the shape and infer the scale of each column first. A non-number at
/// the end can make a whole column text. Only then pack one row at a time.
fn parse(titles: &[String], out: &[u8]) -> Result<(Vec<FoundColumn>, Packed), String> {
    let lines = || {
        out.split_inclusive(|&b| b == b'\n').map(|line| {
            let line = match line.strip_suffix(b"\n") {
                Some(body) => body.strip_suffix(b"\r").unwrap_or(body),
                None => line,
            };
            line.split(|&b| b == b'\t')
        })
    };
    let width = titles.len();
    let mut scales = vec![Some(Decimal::default()); width];
    for (index, fields) in lines().enumerate() {
        let n = index + 1;
        if n > ROWS || n * width > CELLS {
            return Err(TOO_LARGE.into());
        }
        let cells = fields.clone().count();
        if cells != width {
            let cell = if cells == 1 { "cell" } else { "cells" };
            let title = if width == 1 { "title" } else { "titles" };
            return Err(format!(
                "Sumi: Line {n} has {cells} {cell} and you gave {width} {title}. No rows were kept."
            ));
        }
        for (scale, field) in scales.iter_mut().zip(fields) {
            *scale = scale.and_then(|so_far| so_far.include(Decimal::read(field)?));
        }
    }
    let columns: Vec<_> = titles
        .iter()
        .zip(scales)
        .map(|(name, scale)| FoundColumn {
            name: name.clone(),
            worth: scale.map(|d| Worth {
                digits: d.digits,
                unit: String::new(),
            }),
        })
        .collect();
    let mut rows = Packed::new(width);
    let mut row = Vec::with_capacity(width);
    for (index, fields) in lines().enumerate() {
        row.clear();
        for (field, column) in fields.zip(&columns) {
            // Packed itself shortens oversized cells. A command result must fit whole.
            let text = (field.len() <= CELL)
                .then(|| String::from_utf8_lossy(field))
                .filter(|text| text.len() <= CELL)
                .ok_or_else(|| {
                    format!(
                        "Sumi: A cell on line {} exceeds {CELL} bytes. No rows were kept.",
                        index + 1
                    )
                })?;
            let amount = column
                .worth
                .as_ref()
                .and_then(|w| Decimal::read(field)?.at(w.digits));
            row.push(Cell {
                text: text.into_owned(),
                amount,
            });
        }
        rows.push(&row);
    }
    rows.shrink();
    Ok((columns, rows))
}

/// A plain decimal with a signed integer in its smallest unit. No floating
/// point, grouping signs or guessing about the decimal separator.
#[derive(Clone, Copy, Default)]
struct Decimal {
    value: i64,
    digits: u8,
}

impl Decimal {
    fn read(text: &[u8]) -> Option<Self> {
        let (negative, text) = match text {
            [b'-', rest @ ..] => (true, rest),
            [b'+', rest @ ..] => (false, rest),
            _ => (false, text),
        };
        if !text.first()?.is_ascii_digit() || !text.last()?.is_ascii_digit() {
            return None;
        }
        let mut value = 0i64;
        let mut point = false;
        let mut digits = 0;
        for &b in text {
            if b == b'.' && !point {
                point = true;
                continue;
            }
            if !b.is_ascii_digit() || digits == 6 {
                return None;
            }
            digits += u8::from(point);
            let digit = i64::from(b - b'0');
            value = value
                .checked_mul(10)?
                .checked_add(if negative { -digit } else { digit })?;
        }
        Some(Self { value, digits })
    }

    fn at(self, digits: u8) -> Option<i64> {
        self.value
            .checked_mul(10i64.pow(u32::from(digits - self.digits)))
    }

    /// Keep the largest magnitude at the most precise scale seen so far.
    /// If rescaling overflows, the column stays text with all its original digits.
    fn include(self, next: Self) -> Option<Self> {
        let digits = self.digits.max(next.digits);
        let left = self.at(digits)?;
        let right = next.at(digits)?;
        let value = if left.unsigned_abs() > right.unsigned_abs() {
            left
        } else {
            right
        };
        Some(Self { value, digits })
    }
}

#[cfg(test)]
mod tests;
