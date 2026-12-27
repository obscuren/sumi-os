//! Fixed synthetic pipelines on the host. The guest checks exercise the Sumi job and views.

#![cfg(all(unix, not(target_os = "sumi")))]

use super::*;
use std::io::{self, Read, Write};
use std::os::unix::process::ExitStatusExt;
use std::process::{Command, Stdio};
use std::sync::mpsc;
use std::thread;
use std::time::Duration;

fn pipeline(text: &'static str, rows: &[u8]) -> (Said, Vec<u8>) {
    let line = crate::line::read(text).unwrap();
    thread::scope(|scope| {
        let (mut input, mut writer) = io::pipe().unwrap();
        let mut children = Vec::new();
        let mut errors = Vec::new();
        for stage in line.stages() {
            let (next, output) = io::pipe().unwrap();
            let mut child = Command::new(format!("/usr/bin/{}", stage.program))
                .args(&stage.arguments)
                .env_clear()
                .env("LC_ALL", "C")
                .current_dir("/")
                .stdin(input)
                .stdout(output)
                .stderr(Stdio::piped())
                .spawn()
                .unwrap();
            input = next;
            let mut stderr = child.stderr.take().unwrap();
            children.push(child);
            errors.push(scope.spawn(move || {
                let mut diagnostic = Diagnostic::default();
                let mut buf = [0; 4096];
                loop {
                    let n = stderr.read(&mut buf).unwrap();
                    if n == 0 {
                        return diagnostic;
                    }
                    diagnostic.add(&buf[..n]);
                }
            }));
        }

        // The watchdog also reaps the children if a regression stalls the reader.
        let (done, signal) = mpsc::channel();
        let wait = scope.spawn(move || {
            let result = signal.recv_timeout(Duration::from_secs(10));
            if result != Ok(false) {
                for child in &mut children {
                    let _ = child.kill();
                }
            }
            let count = children.len();
            let statuses: Vec<_> = children
                .into_iter()
                .enumerate()
                .map(|(i, mut child)| {
                    let status = child.wait().unwrap();
                    // Unix wait distinguishes SIGPIPE from an explicit exit(141).
                    if status.signal() == Some(13) && i + 1 < count {
                        return 0;
                    }
                    status
                        .code()
                        .unwrap_or_else(|| 128 + status.signal().unwrap()) as u8
                })
                .collect();
            assert_ne!(result, Err(mpsc::RecvTimeoutError::Timeout));
            statuses
        });
        scope.spawn(move || {
            if let Err(e) = writer.write_all(rows) {
                assert_eq!(e.kind(), io::ErrorKind::BrokenPipe);
            }
        });

        let mut output = Output::default();
        let mut buf = [0; 4096];
        let cut = loop {
            let n = input.read(&mut buf).unwrap();
            if n == 0 {
                break false;
            }
            if output.add(&buf[..n]) {
                break true;
            }
        };
        let _ = done.send(cut);
        drop(input);
        let stages = line
            .stages()
            .iter()
            .zip(wait.join().unwrap())
            .zip(errors)
            .map(|((stage, status), error)| (stage.program, status, error.join().unwrap()))
            .collect();
        output.finish(stages)
    })
}

fn success(text: &'static str, rows: &[u8]) -> Vec<u8> {
    let (said, data) = pipeline(text, rows);
    assert!(matches!(said, Said::Out { bytes, cut: false } if bytes == data.len() as u64));
    data
}

#[test]
fn a_line_runs() {
    let out = success("sort | uniq -c", b"pear\napple\npear\n");
    // BSD and GNU uniq use different padding.
    let words: Vec<_> = std::str::from_utf8(&out)
        .unwrap()
        .split_whitespace()
        .collect();
    assert_eq!(words, ["1", "apple", "2", "pear"]);
}

#[test]
fn a_command_that_reads_nothing_ends_well() {
    let mut rows = vec![b'x'; ROWS_MAX as usize];
    rows[..3].copy_from_slice(b"ok\n");
    assert_eq!(success("head -n 1", &rows), b"ok\n");
}

#[test]
fn output_for_ever_is_cut() {
    let (said, data) = pipeline("awk 'BEGIN { while (1) print 1 }'", b"x\n");
    assert!(matches!(
        said,
        Said::Out {
            bytes: 0,
            cut: true
        }
    ));
    assert!(data.is_empty());
}

#[test]
fn the_first_wrong_one_is_told() {
    let (said, data) = pipeline(
        r#"grep absent | awk 'BEGIN {print "first" > "/dev/stderr"; exit 7}' | awk 'BEGIN {print 1; exit 9}'"#,
        b"x\n",
    );
    assert!(matches!(
        said,
        Said::Wrong {
            program: 2,
            status: 7,
            said
        } if said.trim() == "first"
    ));
    assert!(data.is_empty());
}

#[test]
fn grep_without_a_line_is_no_mistake() {
    assert!(success("grep absent", b"pear\n").is_empty());
}

#[test]
fn errors_never_mix_with_the_output() {
    let line =
        r#"awk 'BEGIN { for (i=0;i<20000;i++) print "notice" > "/dev/stderr"; print "ok" }'"#;
    assert_eq!(success(line, b"x\n"), b"ok\n");
}

#[test]
fn awk_may_finish_writing_early_but_its_exit_code_is_its_own() {
    let rows = b"first\nsecond\n";
    let (said, data) = pipeline("awk 'BEGIN {print 7; exit 141}' | sort", rows);
    assert!(matches!(
        said,
        Said::Wrong {
            program: 1,
            status: 141,
            ..
        }
    ));
    assert!(data.is_empty());
    let long = "awk 'BEGIN {for (i=1;i<=200000;i++) print i}' | head -n 1";
    assert_eq!(success(long, rows), b"1\n");
}

#[test]
fn only_a_pipe_with_a_reader_after_it_can_close_early() {
    let stages = vec![
        ("sort", 141, Diagnostic::default()),
        ("head", 0, Diagnostic::default()),
    ];
    assert!(matches!(
        Output::default().finish(stages).0,
        Said::Out { cut: false, .. }
    ));
    let stages = vec![("sort", 141, Diagnostic::default())];
    assert!(matches!(
        Output::default().finish(stages).0,
        Said::Wrong { status: 141, .. }
    ));
}

#[test]
fn a_full_result_is_allowed_but_one_byte_more_discards_it() {
    let rows = vec![b'a'; ROWS_MAX as usize];
    let mut full = Output::default();
    assert!(!full.add(&rows));
    let (said, data) = full.finish(vec![("awk", 0, Diagnostic::default())]);
    assert!(matches!(
        said,
        Said::Out {
            bytes: ROWS_MAX,
            cut: false
        }
    ));
    assert_eq!(data, rows);

    let mut output = Output::default();
    assert!(!output.add(&rows));
    assert!(output.add(b"x"));
    let (said, data) = output.finish(vec![("awk", 9, Diagnostic::default())]);
    assert!(matches!(
        said,
        Said::Out {
            bytes: 0,
            cut: true
        }
    ));
    assert!(data.is_empty());
}

#[test]
fn replacing_invalid_utf8_still_leaves_a_bounded_diagnostic() {
    let mut diagnostic = Diagnostic::default();
    diagnostic.add(b"first ");
    diagnostic.add(&[0xff; ERROR_MAX * 2]);
    let message = diagnostic.message();
    assert!(message.starts_with("first �"));
    assert!(message.len() <= ERROR_MAX);
}
