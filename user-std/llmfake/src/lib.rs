//! `llmfake`: a server with the interface of a language model, for the guest checks of `llmd`
//! and `ask` (assistant design §4.1), on loopback, which needs no listen grant (invariant NET4).
//! It is in the test images only.
//!
//! It takes `POST /v1/chat/completions` as `llmd` sends it, and answers by the last thing that
//! the user said:
//!
//! - `hello`: `Hello from the fake model.`
//! - `pieces`: `één, twee, drie`, in writes that cut letters in two ([`cut`]).
//! - `echo`, alone or with more after it: the messages it was sent, one a line, as `role: text`.
//! - `slow`: `At last.`, after four seconds without a sign ([`SLOW`]).
//! - `broken`: half a JSON object, then the end.
//! - `endless`: the line `more` ten times a second, until the client leaves.
//! - `silent`, alone or with more after it: the line `wait`, then nothing until the client leaves.
//!   The log tells how long the question was, and so which of several clients left.
//! - anything else: that it does not know the question.
//!
//! If the request offers tools, it can call one, whichever they are ([`with_tools`]). As soon as the
//! results of the calls are there, it answers `Got: ` and the first line of the last one.
//!
//! - `call windows`: `windows`.
//! - `call skill NAME`: read a system recipe and check that its name and steps arrive.
//! - `call personal NAME`: make the same call and require a personal recipe.
//! - `call bundle Orders`: look into Print Shop, then use its issued app recipe ID.
//! - `call look WORD`: `windows`, and then `look` at the first `@name` in a line with `WORD`.
//! - `call find WORD`: the same two, and then `find` in the first `@name` in a line with `WORD` of what
//!   `look` gave. With `by COLUMN` after it, the largest there come first.
//! - `call save WORD`: the same, but the `find` asks what each customer spent, as in the orders of Print Shop,
//!   and then `save` offers those rows as a file.
//! - `call work Orders`: keep every order, run a fixed pipeline and offer its customer totals.
//! - `call work-files Orders`: check command and file refusals on those same orders.
//! - `call work-pipe Orders`: distinguish an early reader from a failed writer.
//! - `call work-ever Orders`: check that an endless output is cut and discarded.
//! - `call work-stop Orders`: ask for a silent loop so the person can stop it.
//! - `call wrong`: `nothing`, a tool that nobody has.
//! - `call search WORD`: search, then fetch the fixture page if the result names it.
//! - `call fetch URL`: request one page.
//! - `call broken`: half a call, and then an error in the stream, as `mlx-vlm` does it.
//! - `call again`: `windows`, after each result too, for ever.
//! - `call many`: `windows` five times in one answer.
//!
//! `GET /v1/models` lists its one model, `fake`. It answers a question for any other too.
//!
//! A question of more than [`BODY_MAX`] bytes is refused before it has been read, and the
//! connection closed with the rest of it unread, as servers do that protect themselves.
//!
//! Kokoro puts what it read from windows before the words of the person, and `ask` what was piped in
//! beside them. Those words follow the first line that is `From the user K7QD:`, with any code, and
//! only they are looked at. Without such a line, as from `ask` when nothing was piped in, it is all of
//! what the user said.
//!
//! With `--keep DIR` it writes each question into a file of its own, `DIR/1`, `DIR/2` and so on,
//! whole, before it answers. It never replaces a file. A question that it cannot keep is refused.
//! The Kokoro of `cargo xtask kokoro-check` also sends what its window shows, one line after `Kokoro
//! shows: `. That is no question of anybody. It goes to the end of `DIR/shown`, and has no number. The log
//! counts how often Kokoro could not see a window just then, says after how many steps an answer is over, and counts the answers that are over
//! with a file on offer.
//!
//! It logs no text of a question: its lines are awaited, and none may come from what was asked. If the
//! request says how the model is to answer, such as `"top_k": 20`, the line of the answer has that. If it
//! offers tools, the line has how many, and how many results are in the conversation.

use std::fs::{self, File};
use std::io::{self, ErrorKind, Read, Write};
use std::net::{Shutdown, TcpStream};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::thread;
use std::time::Duration;

use serde_json::{Value, json};

/// Where it listens, on loopback.
pub const PORT: u16 = 8081;
/// The most bytes of a question.
pub const BODY_MAX: usize = 100 << 10;
/// The most bytes of a request's first line and headers.
const HEAD_MAX: usize = 4096;
/// How long a client may keep the server waiting, also for its leaving.
const CLIENT_WAIT: Duration = Duration::from_secs(30);
/// Before the first word of `slow`: long enough for `ask` to show on a terminal that it waits.
const SLOW: Duration = Duration::from_secs(4);
/// Between two lines of `endless`.
const BEAT: Duration = Duration::from_millis(100);
/// Between two parts of a letter, so that the client reads them one by one.
const CUT: Duration = Duration::from_millis(50);

/// The line that Kokoro and `ask` put above what the person said, before its code of four signs and a
/// colon. What is not theirs is before it.
const USER: &str = "From the user ";
/// Before what the Kokoro of `cargo xtask kokoro-check` shows, in a message of this one line.
const SHOWS: &str = "Kokoro shows: ";
/// In the notice of Kokoro if a window could not be read for now, and if there is no list for now.
const UNSEEN: &str = " now, so only its name goes along.";
const NO_LIST: &str = " cannot look at the windows now.";
/// The end of the line below an answer for which it looked things up. It comes when all of the answer is there.
const OVER: &str = "Nothing was changed.";
/// That line if the model has offered a file. What Kokoro shows of the file comes after it.
const OFFERED: &str = "Nothing is saved yet.";

/// After how many steps the answer is over, if what Kokoro shows ends with that.
fn steps(shown: &str) -> Option<u32> {
    let line = shown.rsplit(" | ").next()?;
    line.ends_with(OVER)
        .then(|| line.split(' ').next()?.parse().ok())?
}

fn is_users(line: &str) -> bool {
    let code = line
        .strip_prefix(USER)
        .and_then(|rest| rest.strip_suffix(':'));
    code.is_some_and(|code| code.len() == 4 && code.bytes().all(|b| b.is_ascii_alphanumeric()))
}

/// The folder where each question is kept, for a check that looks at what was sent.
pub struct Keep {
    dir: PathBuf,
    last: AtomicUsize,
    /// How often Kokoro has shown that it could not see a window.
    unseen: AtomicUsize,
    /// How many answers were over with a file on offer, and whether the last thing shown was such a one.
    offers: AtomicUsize,
    is_offered: AtomicBool,
}
impl Keep {
    /// Keeps the questions in `dir`, and makes it if it is not there.
    pub fn new(dir: PathBuf) -> io::Result<Self> {
        fs::create_dir_all(&dir)?;
        Ok(Self {
            dir,
            last: AtomicUsize::new(0),
            unseen: AtomicUsize::new(0),
            offers: AtomicUsize::new(0),
            is_offered: AtomicBool::new(false),
        })
    }

    /// Writes `messages` where they belong. What to log if they are no question.
    fn keep(&self, messages: &[(String, String)]) -> io::Result<Option<String>> {
        let Some(shown) = shown(messages) else {
            return self.write(messages).map(|()| None);
        };
        let mut file = File::options()
            .create(true)
            .append(true)
            .open(self.dir.join("shown"))?;
        file.write_all(format!("{shown}\n").as_bytes())?;
        let mut line = "kept what Kokoro shows".to_string();
        for marker in [
            "Skills open",
            "App skills available",
            "Personal available",
            "Personal review",
            "Personal on",
            "Personal expired",
            "Web asks",
            "Web asks again",
            "Web refused",
            "Web failed",
            "Web answered",
        ] {
            if shown.split(" | ").any(|s| s == marker) {
                line.push_str("; ");
                line.push_str(marker);
            }
        }
        match steps(shown) {
            Some(1) => line += "; an answer is over after 1 step",
            Some(n) => line += &format!("; an answer is over after {n} steps"),
            None => {}
        }
        // It stays while other things change, and counts once.
        let is_offered = shown.split(" | ").any(|part| part == OFFERED);
        if is_offered && !self.is_offered.swap(is_offered, Ordering::Relaxed) {
            let n = self.offers.fetch_add(1, Ordering::Relaxed) + 1;
            line += &format!("; an answer is over with file {n} on offer");
        }
        self.is_offered.store(is_offered, Ordering::Relaxed);
        // Without a list the words about the window are those of the look before.
        if shown.contains(UNSEEN) && !shown.contains(NO_LIST) {
            let n = self.unseen.fetch_add(1, Ordering::Relaxed) + 1;
            line += &format!("; windows it could not see so far: {n}");
        }
        Ok(Some(line))
    }

    /// Writes all of `messages` into the next file that is not there yet: `1`, then `2`, and so
    /// on, each message after a line with its role.
    fn write(&self, messages: &[(String, String)]) -> io::Result<()> {
        let text: String = messages
            .iter()
            .map(|(role, text)| format!("{role}:\n{text}\n"))
            .collect();
        loop {
            let n = self.last.fetch_add(1, Ordering::Relaxed) + 1;
            match File::create_new(self.dir.join(n.to_string())) {
                Ok(mut file) => return file.write_all(text.as_bytes()),
                Err(e) if e.kind() == ErrorKind::AlreadyExists => {}
                Err(e) => return Err(e),
            }
        }
    }
}

/// The folder that the program's arguments `args` name, if they do: `--keep DIR`, or nothing.
pub fn kept_in(mut args: impl Iterator<Item = String>) -> Result<Option<PathBuf>, String> {
    match (args.next().as_deref(), args.next(), args.next()) {
        (None, ..) => Ok(None),
        (Some("--keep"), Some(dir), None) => Ok(Some(dir.into())),
        _ => Err("usage: llmfake [--keep DIR]".into()),
    }
}

/// Serves one connection, and closes it. With `keep`, a question is in its file before the first
/// word of the answer. What to log.
pub fn serve(mut client: TcpStream, keep: Option<&Keep>) -> String {
    let line = match question(&mut client) {
        Ok(Asked::Known(messages, tools, settings)) => {
            match keep.map_or(Ok(None), |keep| keep.keep(&messages)) {
                Ok(None) => return answer(&mut client, &messages, tools) + &settings,
                Ok(Some(line)) => {
                    answer(&mut client, &messages, tools);
                    return line;
                }
                Err(e) => {
                    let _ = refuse(&mut client, "500 Internal Server Error", "not kept");
                    format!("cannot keep a question: {e}")
                }
            }
        }
        // Nothing more is read, not even to see the client leave.
        Ok(Asked::TooLong(bytes)) => {
            let _ = refuse(&mut client, "413 Payload Too Large", "too long");
            return format!("refused {bytes} bytes");
        }
        Ok(Asked::Models) => match list(&mut client) {
            Ok(()) => "listed its model".into(),
            Err(e) => format!("its model: {e}"),
        },
        Ok(Asked::Bad(status, why)) => {
            let _ = refuse(&mut client, status, why);
            format!("a bad request: {why}")
        }
        Err(_) => return "nothing was asked".into(),
    };
    see_off(&mut client);
    line
}

/// What a client sent.
enum Asked {
    /// The messages, as role and text. The last of the user is not missing. Then whether tools are
    /// offered, and the [`settings`].
    Known(Vec<(String, String)>, bool, String),
    /// Which models there are.
    Models,
    /// The length of a question that was not read.
    TooLong(usize),
    /// The status to answer with, and what was wrong.
    Bad(&'static str, &'static str),
}

/// Reads a request. An error is the connection's, or its end before all of it has come.
fn question(client: &mut TcpStream) -> io::Result<Asked> {
    const BAD: &str = "400 Bad Request";
    client.set_read_timeout(Some(CLIENT_WAIT))?;
    client.set_write_timeout(Some(CLIENT_WAIT))?;
    // Each write is to leave at once: `pieces` is about where they end.
    client.set_nodelay(true)?;

    let mut head = Vec::new();
    let mut byte = [0];
    while !head.ends_with(b"\r\n\r\n") {
        if head.len() == HEAD_MAX {
            return Ok(Asked::Bad(BAD, "the headers are too long"));
        }
        // One at a time, to read nothing of the body: a question that is refused stays unread.
        client.read_exact(&mut byte)?;
        head.extend(byte);
    }
    let head = String::from_utf8_lossy(&head);
    let mut lines = head.split("\r\n");
    match lines.next() {
        Some("POST /v1/chat/completions HTTP/1.1") => {}
        Some("GET /v1/models HTTP/1.1") => return Ok(Asked::Models),
        _ => return Ok(Asked::Bad("404 Not Found", "another page")),
    }
    let length = lines
        .filter_map(|line| line.split_once(':'))
        .find(|(name, _)| name.eq_ignore_ascii_case("content-length"))
        .map(|(_, value)| value.trim())
        // `parse` takes a sign too.
        .filter(|value| value.bytes().all(|b| b.is_ascii_digit()))
        .and_then(|value| value.parse().ok());
    let Some(length) = length else {
        return Ok(Asked::Bad(BAD, "no length"));
    };
    if length > BODY_MAX {
        return Ok(Asked::TooLong(length));
    }
    let mut body = vec![0; length];
    client.read_exact(&mut body)?;
    let known = |body: Value| {
        let messages = messages(&body)?;
        let tools = body["tools"].as_array().map_or(0, Vec::len);
        let mut told = settings(&body);
        if tools > 0 {
            let results = messages.iter().filter(|(role, _)| role == "tool").count();
            told = format!(", {tools} tools, {results} results{told}");
        }
        Some(Asked::Known(messages, tools > 0, told))
    };
    let asked = serde_json::from_slice(&body).ok().and_then(known);
    Ok(asked.unwrap_or(Asked::Bad(BAD, "no question")))
}

/// How the model is to answer, for the log: `, with top_k 20`, or nothing. Only numbers and the words
/// that `llmd` sends.
fn settings(body: &Value) -> String {
    let told: Vec<_> = ["reasoning_effort", "temperature", "top_p", "top_k"]
        .into_iter()
        .filter_map(|key| match body.get(key)? {
            Value::Number(number) => Some(format!("{key} {number}")),
            Value::String(word) if ["none", "low", "medium"].contains(&word.as_str()) => {
                Some(format!("{key} {word}"))
            }
            _ => None,
        })
        .collect();
    if told.is_empty() {
        return String::new();
    }
    format!(", with {}", told.join(", "))
}

/// The messages of the request `body`, if the user said something and a stream is asked for.
fn messages(body: &Value) -> Option<Vec<(String, String)>> {
    if body.get("stream")? != true {
        return None;
    }
    let text = |message: &Value, key| Some(message.get(key)?.as_str()?.to_owned());
    let messages: Vec<_> = body
        .get("messages")?
        .as_array()?
        .iter()
        .map(|message| Some((text(message, "role")?, text(message, "content")?)))
        .collect::<Option<_>>()?;
    asked(&messages)?;
    Some(messages)
}

/// What Kokoro says that it shows, if this is that and no question. A question of Kokoro is of more lines.
fn shown(messages: &[(String, String)]) -> Option<&str> {
    let [(role, text)] = messages else {
        return None;
    };
    let shown = text.strip_prefix(SHOWS)?;
    (role == "user" && !shown.contains('\n')).then_some(shown)
}

/// The last thing that the user said: what follows the first line that [`is_users`], and all of it
/// without such a line.
fn asked(messages: &[(String, String)]) -> Option<&str> {
    let mut of_user = messages.iter().filter(|(role, _)| role == "user");
    let (_, turn) = of_user.next_back()?;
    let mut rest = turn.as_str();
    while let Some((line, after)) = rest.split_once('\n') {
        if is_users(line) {
            return Some(after);
        }
        rest = after;
    }
    Some(turn)
}

fn list(client: &mut TcpStream) -> io::Result<()> {
    let list = json!({"object": "list", "data": [{"id": "fake", "object": "model"}]}).to_string();
    let length = list.len();
    client.write_all(
        format!(
            "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {length}\r\n\
             Connection: close\r\n\r\n{list}"
        )
        .as_bytes(),
    )
}

fn refuse(client: &mut TcpStream, status: &str, why: &str) -> io::Result<()> {
    let length = why.len();
    client.write_all(
        format!("HTTP/1.1 {status}\r\nContent-Length: {length}\r\nConnection: close\r\n\r\n{why}")
            .as_bytes(),
    )
}

/// What the model does with a question about tools.
enum Turn {
    /// Calls these tools, each with its arguments.
    Calls(Vec<(&'static str, String)>),
    /// Begins a call, and fails.
    Broken,
    /// Says this.
    Got(String),
}

/// The next step of `question` after `results`, oldest first. None if it is not about tools.
fn with_tools(question: &str, results: &[&str]) -> Option<Turn> {
    let mut words = question.split_whitespace();
    if words.next() != Some("call") {
        return None;
    }
    let (what, word) = (words.next()?, words.next());
    if matches!(
        what,
        "work" | "work-files" | "work-pipe" | "work-ever" | "work-stop"
    ) {
        return match word {
            Some("Orders") => work(what, results),
            _ => None,
        };
    }
    let column = words.next().filter(|word| *word == "by");
    let column = column.and_then(|_| words.next());
    let windows = || ("windows", "{}".to_owned());
    // What the last result names for the word.
    let named = || name_beside(word?, results.last()?);
    let look = |window| ("look", json!({"window": window}).to_string());
    let find = |table| {
        let call = match column {
            Some(column) => json!({"in": table, "sort": column, "down": true}),
            None => json!({"in": table}),
        };
        ("find", call.to_string())
    };
    let spent = |table| {
        let call =
            json!({"in": table, "group": "Customer", "of": "Total", "sort": "sum", "down": true});
        ("find", call.to_string())
    };
    let kept = || name_beside("Kept as", results.last()?);
    let save = |rows| {
        let columns = ["Customer", "sum of Total"];
        let call = json!({"rows": rows, "columns": columns, "name": "Spending by customer", "kind": "csv"});
        ("save", call.to_string())
    };
    let calls = match (what, results.len()) {
        ("skill" | "personal", 0) => vec![("skill", json!({"name": word?}).to_string())],
        ("skill" | "personal", 1) => {
            let source = if what == "skill" { "Sumi" } else { "Personal" };
            let prefix = format!("{source} skill {}:\n", word?);
            let steps = results[0].strip_prefix(&prefix)?;
            if steps.trim().is_empty() {
                return None;
            }
            Vec::new()
        }
        ("search", 0) => vec![("WebSearch", json!({"query": word?}).to_string())],
        ("search", 1) if results[0].contains("https://page.example/a") => {
            vec![(
                "WebFetch",
                json!({"url":"https://page.example/a"}).to_string(),
            )]
        }
        ("fetch", 0) => vec![("WebFetch", json!({"url": word?}).to_string())],
        ("fetch" | "search", _) => Vec::new(),
        ("bundle", 0) if word == Some("Orders") => vec![windows()],
        ("bundle", 1) => vec![look(named()?)],
        ("bundle", 2) => {
            let (id, info) = results[1]
                .lines()
                .find_map(|line| line.strip_prefix("app recipe "))?
                .split_once(": ")?;
            if !id.starts_with("r-")
                || !info.contains("Brief about the selected orders.")
                || results[..2]
                    .iter()
                    .any(|text| text.contains("Explain the order numbers"))
            {
                return None;
            }
            vec![("skill", json!({"name":id}).to_string())]
        }
        ("bundle", 3)
            if results[2].starts_with("From outside ")
                && results[2].contains("Explain the order numbers")
                && results[2].contains("\nEnd of this part ") =>
        {
            Vec::new()
        }
        ("windows" | "look" | "find" | "save", 0) | ("again", _) => vec![windows()],
        ("many", 0) => vec![windows(); 5],
        ("wrong", 0) => vec![("nothing", "{}".to_owned())],
        ("broken", 0) => return Some(Turn::Broken),
        ("look" | "find" | "save", 1) => named().map(look).into_iter().collect(),
        ("find", 2) => named().map(find).into_iter().collect(),
        ("save", 2) => named().map(spent).into_iter().collect(),
        ("save", 3) => kept().map(save).into_iter().collect(),
        ("windows" | "look" | "find" | "save" | "many" | "wrong" | "broken", _) => Vec::new(),
        _ => return None,
    };
    if calls.is_empty() {
        let line = results.last()?.lines().next().unwrap_or_default();
        return Some(Turn::Got(format!("Got: {line}")));
    }
    Some(Turn::Calls(calls))
}

/// A kept result may also name older sets that have just been dropped.
fn rows_of<'a>(result: &'a str, count: &str) -> Option<&'a str> {
    let (name, more) = result.split_once("Kept as ")?.1.split_once(": ")?;
    name.strip_prefix("@rows")?.parse::<usize>().ok()?;
    more.starts_with(count).then_some(name)
}

/// Print Shop has Order, Customer, Total in that order. Never use words of a
/// window or a question for the command. An unexpected result gives no success
/// marker to the guest check, and no further calls.
fn work(what: &str, results: &[&str]) -> Option<Turn> {
    let call = |name, args: Value| Some(Turn::Calls(vec![(name, args.to_string())]));
    let orders = match results {
        [] => return call("windows", json!({})),
        [windows] => return call("look", json!({"window": name_beside("Orders", windows)?})),
        [_, table] => {
            return call(
                "find",
                json!({
                    "in": name_beside("Orders", table)?, "keep": true, "first": 1
                }),
            );
        }
        [_, _, found, ..] => rows_of(found, "5,000 rows.")?,
    };
    let columns = ["Customer", "sum of Total"];
    let command = |line: &str| {
        (
            "work",
            json!({"rows": orders, "line": line, "titles": ["Output"]}).to_string(),
        )
    };
    let done = |text: &str| Some(Turn::Got(text.into()));
    match (what, &results[3..]) {
        ("work", []) => {
            let line = r#"awk -F'\t' '{s[$2]+=$3} END {for (c in s) printf "%s\t%.2f\n", c, s[c]}' | sort -t '\t' -k 2 -n -r"#;
            call(
                "work",
                json!({"rows":orders, "line":line, "titles":columns}),
            )
        }
        ("work", [worked, rest @ ..]) => {
            let rows = rows_of(worked, "6 rows.")?;
            let first = worked
                .lines()
                .map(str::trim)
                .find(|line| line.starts_with('"'))?;
            if rows == orders || first != r#""West Print" "315058.50""# {
                return None;
            }
            match rest {
                [] => call(
                    "save",
                    json!({
                        "rows":rows, "columns":columns, "kind":"csv", "name":"Worked customers"
                    }),
                ),
                [offered] if offered.contains("Nothing is written yet.") => {
                    done("The totals are ready for review.")
                }
                _ => None,
            }
        }
        // All three calls in one turn. Even an unexpected read discloses no file text.
        ("work-files", []) => Some(Turn::Calls(vec![
            command("cat"),
            command(
                r#"awk 'BEGIN {if ((getline l < "/etc/hosts") >= 0) print "unexpected"; exit}'"#,
            ),
            command(r#"awk 'BEGIN {print "x" > "/tmp/x"}'"#),
        ])),
        ("work-files", [cat, read, write])
            if [cat, read, write]
                .iter()
                .all(|text| !text.contains("Kept as "))
                && cat.contains("No rows were kept.")
                && cat.contains("There is no cat here.")
                && read.contains("produced no rows. Nothing was kept.")
                && write.contains("No rows were kept.")
                && write.contains("can't open file /tmp/x") =>
        {
            done("The file requests were refused.")
        }
        ("work-pipe", []) => Some(Turn::Calls(vec![
            command("awk 'BEGIN {for (i=1;i<=200000;i++) print i}' | head -n 1"),
            command("awk 'BEGIN {print 7; exit 141}' | sort"),
        ])),
        ("work-pipe", [first, failed])
            if rows_of(first, "1 row.")? != orders
                && first
                    .lines()
                    .map(str::trim)
                    .filter(|line| line.starts_with('"'))
                    .eq(["\"1\""])
                && failed.contains("No rows were kept.")
                && failed.contains("Program 1 exited with status 141.")
                && !failed.contains("Kept as ") =>
        {
            done("The first pipeline gave one row. The second failed.")
        }
        ("work-ever", []) => Some(Turn::Calls(vec![command(
            r#"awk 'BEGIN {while (1) print "01234567890123456789012345678901234567890123456789"}'"#,
        )])),
        ("work-ever", [cut])
            if cut.contains("output exceeded 1 MiB. No rows were kept.")
                && !cut.contains("Kept as ") =>
        {
            done("The output was too long.")
        }
        ("work-stop", []) => Some(Turn::Calls(vec![command("awk 'BEGIN {while (1) i = 1}'")])),
        _ => None,
    }
}

/// The first `@name` in the first line of `text` that has both a name and `word`.
fn name_beside<'a>(word: &str, text: &'a str) -> Option<&'a str> {
    let lines = text.lines().filter(|line| line.contains(word));
    lines.flat_map(str::split_whitespace).find_map(|part| {
        let name = part.strip_prefix('@')?;
        let end = name.find(|c: char| !c.is_ascii_alphanumeric());
        let len = end.unwrap_or(name.len());
        (len > 0).then(|| &part[..=len])
    })
}

/// What came of the calls since the user's last words.
fn results(messages: &[(String, String)]) -> Vec<&str> {
    let since = messages.iter().rposition(|(role, _)| role == "user");
    let since = &messages[since.map_or(0, |at| at + 1)..];
    let results = since.iter().filter(|(role, _)| role == "tool");
    results.map(|(_, text)| text.as_str()).collect()
}

/// Answers `messages`, with calls if `tools` are offered. What to log.
fn answer(client: &mut TcpStream, messages: &[(String, String)], tools: bool) -> String {
    let question = asked(messages).unwrap_or_default();
    let turn = tools.then(|| with_tools(question, &results(messages)));
    if let Some(turn) = turn.flatten() {
        let (name, done) = match turn {
            Turn::Calls(calls) => ("a call", call(client, &calls)),
            Turn::Broken => ("a broken call", broken_call(client)),
            Turn::Got(text) => ("a result", whole(client, &[&text], Duration::ZERO)),
        };
        return answered(client, name, done);
    }
    let first = question.split_whitespace().next();
    let (name, done) = match question {
        "hello" => (
            question,
            whole(client, &["Hello from the fake model."], Duration::ZERO),
        ),
        "pieces" => (question, whole(client, &["één", ", twee", ", drie"], CUT)),
        "slow" => {
            thread::sleep(SLOW);
            (question, whole(client, &["At last."], Duration::ZERO))
        }
        "broken" => (question, broken(client)),
        "endless" => {
            return match until_left(client, "more\n", BEAT) {
                Ok(()) => "client left".into(),
                Err(e) => format!("endless: {e}"),
            };
        }
        _ if first == Some("silent") => {
            return match until_left(client, "wait\n", Duration::MAX) {
                Ok(()) => format!("left during the silence, asked {} bytes", question.len()),
                Err(e) => format!("silent: {e}"),
            };
        }
        _ if first == Some("echo") => {
            let lines: Vec<_> = messages
                .iter()
                .map(|(role, text)| format!("{role}: {text}"))
                .collect();
            ("echo", whole(client, &[&lines.join("\n")], Duration::ZERO))
        }
        _ => {
            let text = "This model does not know that question.";
            ("another question", whole(client, &[text], Duration::ZERO))
        }
    };
    answered(client, name, done)
}

/// Sees the client off if all was sent. What to log of the answer `name`.
fn answered(client: &mut TcpStream, name: &str, done: io::Result<()>) -> String {
    if let Err(e) = done {
        return format!("{name}: {e}");
    }
    see_off(client);
    format!("answered {name}")
}

/// Starts an answer that is as long as the connection.
fn start(client: &mut TcpStream) -> io::Result<()> {
    client.write_all(
        b"HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nConnection: close\r\n\r\n",
    )
}

/// An answer in one event for each of `parts`, up to its end. With a `pause`, the writes are those
/// of [`cut`].
fn whole(client: &mut TcpStream, parts: &[&str], pause: Duration) -> io::Result<()> {
    start(client)?;
    for part in parts {
        let event = event(part);
        if pause.is_zero() {
            client.write_all(event.as_bytes())?;
            continue;
        }
        for bytes in cut(&event) {
            client.write_all(bytes)?;
            thread::sleep(pause);
        }
    }
    end(client, "stop")
}

/// The end of an answer, for `reason`.
fn end(client: &mut TcpStream, reason: &str) -> io::Result<()> {
    let end = json!({"choices": [{"delta": {}, "finish_reason": reason}]});
    client.write_all(format!("data: {end}\n\n").as_bytes())?;
    // `llmd` has its answer now, and may be gone.
    let _ = client.write_all(b"data: [DONE]\n\n");
    Ok(())
}

fn event(text: &str) -> String {
    delta(json!({"content": text}))
}

fn delta(delta: Value) -> String {
    let event = json!({"choices": [{"delta": delta}]});
    format!("data: {event}\n\n")
}

/// An answer that is these calls. Each comes in fragments, as from a model that writes it: the name, the
/// first sign of the arguments, and the rest in two parts.
fn call(client: &mut TcpStream, calls: &[(&str, String)]) -> io::Result<()> {
    start(client)?;
    for (index, (name, arguments)) in calls.iter().enumerate() {
        client.write_all(begun(index, name).as_bytes())?;
        // A search word can contain several bytes per letter.
        let (first, rest) = arguments.split_at(1);
        let (middle, last) = rest.split_at(rest.floor_char_boundary(rest.len() / 2));
        for part in [first, middle, last] {
            client.write_all(more(index, part).as_bytes())?;
        }
    }
    end(client, "tool_calls")
}

/// The event that begins the call `index`.
fn begun(index: usize, name: &str) -> String {
    let function = json!({"name": name, "arguments": ""});
    let id = format!("fake{index}");
    delta(json!({"tool_calls": [
        {"index": index, "id": id, "type": "function", "function": function},
    ]}))
}

/// The event with the next `part` of its arguments.
fn more(index: usize, part: &str) -> String {
    delta(json!({"tool_calls": [{"index": index, "function": {"arguments": part}}]}))
}

/// Half a call, and what `mlx-vlm` says of it.
fn broken_call(client: &mut TcpStream) -> io::Result<()> {
    start(client)?;
    client.write_all((begun(0, "windows") + &more(0, "{")).as_bytes())?;
    let error = json!({"error": "Generation ended with an incomplete tool call."});
    client.write_all(format!("data: {error}\n\n").as_bytes())
}

/// `text` in parts, each but the last with the first byte of a letter of more bytes as its end.
fn cut(text: &str) -> Vec<&[u8]> {
    text.as_bytes()
        .split_inclusive(|byte| *byte >= 0xc0)
        .collect()
}

/// Half an event, and no more.
fn broken(client: &mut TcpStream) -> io::Result<()> {
    start(client)?;
    client.write_all(b"data: {\"choices\":[{\"delta\":{\"con")
}

/// `line` again and again, a `pause` between them, until the client has left. An error is one
/// before the first line was sent.
///
/// The client is seen to leave by reading, which is also the pause. A write would tell too, but
/// late: `netd` goes on taking what comes for a client that has closed, for 30 s.
fn until_left(client: &mut TcpStream, line: &str, pause: Duration) -> io::Result<()> {
    start(client)?;
    let event = event(line);
    client.write_all(event.as_bytes())?;
    client.set_read_timeout((pause != Duration::MAX).then_some(pause))?;
    let mut buf = [0; 64];
    loop {
        match client.read(&mut buf) {
            Ok(0) => return Ok(()),
            // `llmd` sends nothing after its question.
            Ok(_) => {}
            Err(e) if matches!(e.kind(), ErrorKind::WouldBlock | ErrorKind::TimedOut) => {
                if client.write_all(event.as_bytes()).is_err() {
                    return Ok(());
                }
            }
            Err(_) => return Ok(()),
        }
    }
}

/// Ends the server's side and waits until the client has left, so that nothing it was sent is lost
/// to a connection that closed with something unread.
fn see_off(client: &mut TcpStream) {
    let _ = client.shutdown(Shutdown::Write);
    let mut buf = [0; 1024];
    while client.read(&mut buf).is_ok_and(|n| n > 0) {}
}

#[cfg(test)]
mod tests;
