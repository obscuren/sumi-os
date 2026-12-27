//! Read a single pipeline over kept rows, without a shell.
//!
//! Each program name comes from a fixed list. Its arguments can still
//! include paths, so the runner must restrict the program's view.

use std::iter::Peekable;
use std::str::Chars;

/// Programs that can run in a pipeline.
pub const PROGRAMS: [&str; 9] = [
    "awk", "cut", "grep", "head", "sort", "tail", "tr", "uniq", "wc",
];
/// The job has room for these programs and the runner.
pub const STAGES: usize = 8;
/// Maximum line length in bytes.
pub const LINE: usize = 4096;

/// A complete pipeline with at least one stage.
pub struct Line(Vec<Stage>);

impl Line {
    pub fn stages(&self) -> &[Stage] {
        &self.0
    }
}

/// A name from [`PROGRAMS`] and the words after it, with quotes removed.
pub struct Stage {
    pub program: &'static str,
    pub arguments: Vec<String>,
}

/// Read the whole line before starting any command. The message on refusal
/// goes back to the model, so it has to fit in the reply.
pub fn read(text: &str) -> Result<Line, String> {
    if text.len() > LINE {
        return Err(format!("A line can have at most {LINE} bytes."));
    }
    if text.contains(['\n', '\r']) {
        return Err("A new line is not allowed. Use one pipeline.".into());
    }
    if text.contains('\0') {
        return Err("A command cannot contain NUL.".into());
    }
    let mut chars = text.chars().peekable();
    let mut stages = Vec::new();
    loop {
        if stages.len() == STAGES {
            return Err(format!("A pipeline can have at most {STAGES} programs."));
        }
        let name = word(&mut chars)?.unwrap_or_default();
        if name.is_empty() {
            return Err("Each part of the pipeline needs a program name.".into());
        }
        let Some(program) = PROGRAMS.into_iter().find(|&p| p == name) else {
            let list = PROGRAMS.join(", ");
            let reason = format!("There is no {name} here. There are {list}.");
            if reason.len() > crate::wire::ERROR_MAX {
                return Err(format!("That program is not here. There are {list}."));
            }
            return Err(reason);
        };
        let mut arguments = Vec::new();
        while let Some(argument) = word(&mut chars)? {
            arguments.push(argument);
        }
        stages.push(Stage { program, arguments });
        // Only a pipe or the end of the line can follow the last word.
        if chars.next().is_none() {
            return Ok(Line(stages));
        }
    }
}

/// An empty quoted word is an argument. Only a pipe or end of input gives None.
fn word(chars: &mut Peekable<Chars<'_>>) -> Result<Option<String>, String> {
    while chars.next_if(|&c| matches!(c, ' ' | '\t')).is_some() {}
    if matches!(chars.peek(), None | Some('|')) {
        return Ok(None);
    }
    let mut out = String::new();
    let mut quote = None;
    while let Some(&c) = chars.peek() {
        if quote.is_none() && matches!(c, ' ' | '\t' | '|') {
            break;
        }
        chars.next();
        match (quote, c) {
            (Some(q), _) if q == c => quote = None,
            (Some('\''), _) => out.push(c),
            (None, '\'' | '"') => quote = Some(c),
            (_, '$' | '`') => {
                return Err(format!(
                    "No {c} here. Put the awk program in single quotes."
                ));
            }
            (None, '\\') => out.push(
                chars
                    .next()
                    .ok_or("The last backslash needs a character after it.")?,
            ),
            (Some('"'), '\\') => {
                // In double quotes \t stays two characters, as in Fude.
                out.push(
                    chars
                        .next_if(|&next| matches!(next, '"' | '\\'))
                        .unwrap_or('\\'),
                );
            }
            (None, '>' | '<' | ';' | '&' | '*' | '?' | '[' | '~' | '(' | ')' | '#' | '{' | '}') => {
                return Err(format!("No {c} here outside quotes."));
            }
            _ => out.push(c),
        }
    }
    if let Some(q) = quote {
        return Err(format!("A closing {q} is missing."));
    }
    Ok(Some(out))
}

#[cfg(test)]
mod tests;
