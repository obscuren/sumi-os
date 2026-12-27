//! Launch from the sealed image. One port watches every pipe, every child and the
//! caller. The caller can stop even a pipeline that neither reads nor writes.
use std::os::sumi::{
    handle::{IntoRawHandle, OwnedHandle},
    ns, startup,
};
use sumi_abi::{INTERP_PATH, KILL_BY_MANAGE, STATUS_EXITED, STATUS_KILLED};
use sumi_proto::startup::{FLAG_SECURE, Startup};
use sumi_rt::{
    Error, SIG_EXITED, SIG_PEER_CLOSED, SIG_READABLE, SIG_WRITABLE, WAIT_FOREVER, channel_write,
    deadline_after, file, port_create, port_wait, process_kill, process_status, spawn,
    stream_create_one_way, stream_read, stream_write, wait_async, wait_one,
};

use crate::channel::{object, own, raw, read, receive, send};
use crate::line::{self, Line, STAGES, Stage};
use crate::run::{Diagnostic, Output};
use crate::wire::{Job, Said};

/// Serve just the private channel given to this process. Returning closes it.
/// The desktop owns the enclosing job and kills it on exit or loss of Kokoro.
pub fn serve() -> Result<(), Error> {
    let caller = startup::take("work").ok_or(Error::Invalid)?;
    let parent = startup::take("work-job").ok_or(Error::Invalid)?;
    let (msg, handle) = receive(&caller)?;
    let request = Job::decode(&msg, usize::from(handle.is_some())).ok_or(Error::Invalid)?;
    let rows = read(handle.ok_or(Error::Invalid)?, request.bytes)?;
    let (said, data) = match line::read(&request.line) {
        Ok(line) => pipeline(&caller, &parent, &line, rows)?,
        Err(message) => (Said::Refused(message), Vec::new()),
    };
    let msg = said.encode().ok_or(Error::Invalid)?;
    if matches!(said, Said::Out { .. }) {
        send(&caller, &msg, object(&data)?)
    } else {
        channel_write(raw(&caller), &msg, &[])
    }
}

fn pipe() -> Result<(OwnedHandle, OwnedHandle), Error> {
    let (write, read) = stream_create_one_way()?;
    Ok((own(write), own(read)))
}

fn open(path: &str) -> Result<OwnedHandle, Error> {
    ns::open(path, 0).map_err(|_| Error::AccessDenied)
}

/// A file of the sealed system volume always has an executable slice.
fn program(path: &str) -> Result<OwnedHandle, Error> {
    let file = open(path)?;
    let (image, _) = file::get_slice(raw(&file), deadline_after(2_000_000_000))
        .map_err(|_| Error::AccessDenied)?;
    Ok(own(image.ok_or(Error::Invalid)?))
}

struct Child {
    process: OwnedHandle,
    status: Option<u8>,
    relay: Option<Relay>,
    stopped_for_reader: bool,
    errors: Option<OwnedHandle>,
    diagnostic: Diagnostic,
}

impl Drop for Child {
    fn drop(&mut self) {
        if self.status.is_none() {
            let _ = process_kill(raw(&self.process));
        }
    }
}

/// The ordinary Command builder gives a child a namespace and publishes argv
/// as its command line. Here only the executable name belongs in process info.
fn launch(
    parent: &OwnedHandle,
    stage: &Stage,
    input: OwnedHandle,
    output: OwnedHandle,
) -> Result<Child, Error> {
    let path = format!("/bin/{}", stage.program);
    let executable = program(&path)?;
    let (writer, errors) = pipe()?;
    let mut handles = vec![input, output, writer];
    let mut names = b"fd:0\0fd:1\0fd:2\0".to_vec();
    let interp = if stage.program == "awk" {
        // A marked musl launch consults sys only for the run-time libraries.
        // No child gets ns, a session, or the right to start another program.
        handles.push(open("/sys")?);
        names.extend_from_slice(b"sys\0");
        Some(program(INTERP_PATH)?)
    } else {
        None
    };
    let args = std::iter::once(path.as_bytes())
        .chain(stage.arguments.iter().map(|s| s.as_bytes()))
        .collect();
    let start = Startup {
        args,
        env: vec![(b"LC_ALL", b"C")],
        cwd: b"/",
        terminal: 0,
        flags: FLAG_SECURE,
    };
    let mut bytes = vec![0; start.encoded_len()];
    start.encode(&mut bytes).map_err(|_| Error::Invalid)?;
    let given: Vec<_> = handles.iter().map(raw).collect();
    let (_, process) = spawn(
        raw(parent),
        raw(&executable),
        interp.as_ref().map(raw),
        &given,
        &names,
        stage.program,
        None,
        &bytes,
    )?;
    for h in handles {
        let _ = h.into_raw_handle();
    }
    Ok(Child {
        process: own(process),
        status: None,
        relay: None,
        stopped_for_reader: false,
        errors: Some(errors),
        diagnostic: Diagnostic::default(),
    })
}

const STOP: u64 = 0;
const INPUT: u64 = 1;
const OUTPUT: u64 = 2;
const EXIT: u64 = 3;
const ERROR: u64 = EXIT + STAGES as u64;
const FORWARD: u64 = ERROR + STAGES as u64;

// awk treats a broken stdout as a fatal write error, and its program can
// choose any exit code. For a nonfinal awk only, keep its reader open and
// forward one block at a time. This lets us observe the actual early close
// without having to trust the command's status or the text it prints.
struct Relay {
    from: OwnedHandle,
    to: OwnedHandle,
    buf: Vec<u8>,
    pending: std::ops::Range<usize>,
}

enum Forward {
    More,
    End,
    ReaderGone,
}

impl Relay {
    fn arm(&self, port: &OwnedHandle, key: u64) -> Result<(), Error> {
        let (handle, signal) = if self.pending.is_empty() {
            (&self.from, SIG_READABLE)
        } else {
            (&self.to, SIG_WRITABLE)
        };
        wait_async(raw(handle), signal | SIG_PEER_CLOSED, raw(port), key)
    }

    fn step(&mut self) -> Result<Forward, Error> {
        if self.pending.is_empty() {
            match stream_read(raw(&self.from), &mut self.buf) {
                Ok(0) | Err(Error::PeerClosed) => return Ok(Forward::End),
                Ok(n) => self.pending = 0..n,
                Err(Error::ShouldWait) => {}
                Err(e) => return Err(e),
            }
        } else {
            match stream_write(raw(&self.to), &self.buf[self.pending.clone()]) {
                Ok(n) => self.pending.start += n,
                Err(Error::PeerClosed) => return Ok(Forward::ReaderGone),
                Err(Error::ShouldWait) => {}
                Err(e) => return Err(e),
            }
        }
        Ok(Forward::More)
    }
}

fn pipeline(
    caller: &OwnedHandle,
    parent: &OwnedHandle,
    line: &Line,
    rows: Vec<u8>,
) -> Result<(Said, Vec<u8>), Error> {
    let port = own(port_create()?);
    let watch = |h: &OwnedHandle, signals, key| wait_async(raw(h), signals, raw(&port), key);
    watch(caller, SIG_PEER_CLOSED, STOP)?;
    let (input, mut next) = pipe()?;
    let mut children = Vec::new();
    for (i, stage) in line.stages().iter().enumerate() {
        if !matches!(
            wait_one(raw(caller), SIG_PEER_CLOSED, 0),
            Err(Error::TimedOut)
        ) {
            return Err(Error::PeerClosed);
        }
        let (writer, reader) = pipe()?;
        let mut child = launch(parent, stage, next, writer)?;
        watch(&child.process, SIG_EXITED, EXIT + i as u64)?;
        watch(
            child.errors.as_ref().ok_or(Error::Invalid)?,
            SIG_READABLE | SIG_PEER_CLOSED,
            ERROR + i as u64,
        )?;
        if stage.program == "awk" && i + 1 < line.stages().len() {
            let (to, read) = pipe()?;
            let relay = Relay {
                from: reader,
                to,
                buf: vec![0; 16 * 1024],
                pending: 0..0,
            };
            relay.arm(&port, FORWARD + i as u64)?;
            child.relay = Some(relay);
            next = read;
        } else {
            next = reader;
        }
        children.push(child);
    }
    watch(&input, SIG_WRITABLE | SIG_PEER_CLOSED, INPUT)?;
    watch(&next, SIG_READABLE | SIG_PEER_CLOSED, OUTPUT)?;
    let mut input = Some(input);
    let mut output = Some(next);
    let mut sent = 0;
    let mut done = 0;
    let mut out = Output::default();
    let mut buf = vec![0; 16 * 1024];

    // Read one piece per wakeup so a writer cannot starve the other pipes
    // or a cancellation. A closed pipe can still have unread bytes.
    while output.is_some()
        || done != children.len()
        || children
            .iter()
            .any(|c| c.errors.is_some() || c.relay.is_some())
    {
        let key = port_wait(raw(&port), WAIT_FOREVER)?.key;
        match key {
            STOP => return Err(Error::PeerClosed),
            INPUT => {
                let writer = input.as_ref().ok_or(Error::Invalid)?;
                match stream_write(raw(writer), &rows[sent..]) {
                    Ok(n) => sent += n,
                    Err(Error::PeerClosed) => sent = rows.len(),
                    Err(Error::ShouldWait) => {}
                    Err(e) => return Err(e),
                }
                if sent == rows.len() {
                    input = None;
                } else {
                    watch(writer, SIG_WRITABLE | SIG_PEER_CLOSED, INPUT)?;
                }
            }
            EXIT..ERROR => {
                let child = &mut children[(key - EXIT) as usize];
                let status = process_status(raw(&child.process))?;
                child.status = Some(if status.state == STATUS_EXITED {
                    u8::try_from(status.code).unwrap_or(255)
                } else if child.stopped_for_reader
                    && status.state == STATUS_KILLED
                    && status.vector == KILL_BY_MANAGE
                {
                    0
                } else {
                    255
                });
                done += 1;
            }
            FORWARD.. => {
                let child = &mut children[(key - FORWARD) as usize];
                let relay = child.relay.as_mut().ok_or(Error::Invalid)?;
                match relay.step()? {
                    Forward::More => relay.arm(&port, key)?,
                    Forward::End => child.relay = None,
                    Forward::ReaderGone => {
                        // Keep the read end until kill so the writer cannot
                        // observe EPIPE. If it already exited, keep that status.
                        if child.status.is_none() {
                            child.stopped_for_reader = process_kill(raw(&child.process)).is_ok();
                        }
                        child.relay = None;
                    }
                }
            }
            OUTPUT | ERROR..FORWARD => {
                let (stream, diagnostic) = if key == OUTPUT {
                    (&mut output, None)
                } else {
                    let child = &mut children[(key - ERROR) as usize];
                    (&mut child.errors, Some(&mut child.diagnostic))
                };
                let reader = stream.as_ref().ok_or(Error::Invalid)?;
                match stream_read(raw(reader), &mut buf) {
                    Err(Error::PeerClosed) | Ok(0) => {
                        *stream = None;
                        continue;
                    }
                    Err(Error::ShouldWait) => {}
                    Err(e) => return Err(e),
                    Ok(n) => {
                        if let Some(d) = diagnostic {
                            d.add(&buf[..n]);
                        } else if out.add(&buf[..n]) {
                            return Ok(out.finish(Vec::new()));
                        }
                    }
                }
                watch(reader, SIG_READABLE | SIG_PEER_CLOSED, key)?;
            }
        }
    }
    let stages = line
        .stages()
        .iter()
        .zip(&mut children)
        .map(|(stage, child)| {
            (
                stage.program,
                child.status.unwrap_or(255),
                std::mem::take(&mut child.diagnostic),
            )
        })
        .collect();
    Ok(out.finish(stages))
}
