# AI (`sumi-ai`)

Asking a language model, for Sumi's own programs. A program sends a conversation and gets the
answer in pieces. The administrator decides which models there are. The program names one, or takes
the default, and never sees the model server's address. A separate service can search the web
and fetch public pages when the user allows it.

Private, Experimental, application layer. The interface can change in any version. See the
[changelog](CHANGELOG.md).

## Getting started

Run the example. It uses a scripted model, so it works on any system:

```sh
cargo run --manifest-path frameworks/Cargo.toml -p sumi-ai --example one_question
```

For a program in `user-std`, add the dependency:

```toml
sumi-ai = { path = "../../frameworks/ai" }
```

(The line `workspace = ".."` in this crate's `Cargo.toml` is what makes that work. Every framework needs
it. `frameworks/Cargo.toml` says why.)

Then ask:

```rust
use sumi_ai::{Conversation, Error, Models, Piece, Stop, To};

fn ask(models: &impl Models, question: &str, stop: &Stop) -> sumi_ai::Result<()> {
    // Say where the question goes, and then send it there or nowhere.
    let list = models.list()?;
    let model = list.models.iter().find(|model| model.default);
    let model = model.ok_or(Error::NoModel)?;
    println!("Asking {} on {}.", model.name, model.place);

    let mut conversation = Conversation::default();
    conversation.user(question);
    for piece in models.ask(To::Announced(model), &conversation, stop)? {
        match piece? {
            Piece::Text(text) => print!("{text}"),
            Piece::End { cut_short } => println!("{}", if cut_short { " [cut short]" } else { "" }),
            // `Thinking`, and kinds that a later version adds.
            _ => {}
        }
    }
    Ok(())
}
```

In the program, `models` is `&sumi_ai::Service`. In its tests it is a `sumi_ai::fake::Fake`:

```rust
use sumi_ai::fake::Fake;
use sumi_ai::{Conversation, Error, Models, Piece, Stop, To};

let models = Fake::new()
    .answers(vec![Ok(Piece::Text("Hello.".into())), Ok(Piece::End { cut_short: false })])
    .answers(vec![Err(Error::Busy)]);
let mut conversation = Conversation::default();
conversation.user("Say hello.");
assert_eq!(models.ask(To::Default, &conversation, &Stop::new()).unwrap().count(), 2);
assert_eq!(models.ask(To::Default, &conversation, &Stop::new()).unwrap_err(), Error::Busy);
assert_eq!(models.asked().len(), 2);
```

Things to know:

- **A question can leave this computer.** `Models::list` says where each model runs. Tell the
  person before you ask, and ask with `To::Announced`. The administrator's list can change in between.
  If the model is at another place by then, or another server stands behind the same words, that is
  `Error::PlaceChanged`, and no model got the question. Give it the `Model` that the person saw, not
  one from a newer list. `To::Default` and `To::Named` go wherever the model is.
- **`list` also says what does not work.** `Listing::unusable` has the entries that cannot be asked, and
  `Listing::trouble` what is wrong with the list or its default. Show the reasons as they are. They
  say what they are about.
- **The text comes from a model.** Treat it as input from outside. A terminal program must take out
  the control characters.
- **Reading waits**, for minutes if the model thinks that long. A program with a window asks and reads
  on another thread. An `Answer` can also be sent to one.
- **`Stop` ends a question from any thread.** Make a new one for each question and keep a clone for
  the button. The connection closes at once, whether a thread waits or not, and that cancels the
  question. The thread that asks or reads gets `Error::Stopped`. A stop after the end does nothing.
  One wait it cannot end: `ask` first opens the program's view, and if `nsd` hangs that takes as long
  as it does.
- **Dropping the `Answer` cancels too.** A command needs nothing else: Ctrl+C ends the program, and
  that closes the connection. It gives `&Stop::new()`.
- **Two answers at a time** for each user, over all programs, and four on the whole computer. More
  is `Error::Busy`. After a stop or a drop the next question can be asked at once, if one of the four
  places is free. After several, one soon after the other, `Busy` can come until the service is done
  with them. `Fake` has no such limit: script an `Error::Busy`.
- **Set the assistant name before first use.** The first read of `assistant_name()`
  fixes the default `NAME` if `set_assistant_name` has not succeeded. The caller
  checks the setting and app names. Use `Rules::display` and `Tools::display_rules`
  for previews. See [the name example](../../docs/developers/assistant/using-sumi-ai.md#use-the-same-assistant-name-in-prompts-and-previews).
- **Windows go along as a `Context`.** It makes them into text that is marked as from outside, with every
  text of an app in quotes, and it has at most 64 KiB. Show `text()` to the person before it goes, and give
  the model `RULES`, which say how to read it. The lines around it have a `Code` that is in no text. Draw it
  with `Code::draw` before each question, and take it out of the answer with a `Hiding`. That helps against
  orders to the model in a file name or a mail. It is no protection: what an answer says is still not to be
  trusted.
- **A text from a pipe or a file goes along with `with_input`**, and `RULES_FOR_INPUT` says how to read it.
  What the person typed goes in the same message, after the line `From the user` with the code.
- **`Conversation` takes signs apart**, such as `<|im_end|>`, in all that you give to `user` and `assistant`. A
  model's server could read them as its own. The system text goes as it is, so put nothing from
  outside into it.
- **An answer can point at things.** `Context::named` gives each thing in the windows a short name, for
  this question only, and a `Reader` finds the names in the answer. A mark is only to be shown: it says
  what the model wrote, and the model may be wrong or fooled.
- **Offer `Tools::WORK` only with an isolated executor.** The framework can parse a request,
  prepare the rows and check a complete result. Only the sealed Kokoro has the desktop's
  [private command launcher](../../docs/internals/assistant/workrun.md). Never pass a
  model's commands to a normal shell.
- **A web request can leave this computer even with a local model.** Offer `Tools::WEB_FETCH` and
  `Tools::WEB_SEARCH` only with a way to ask permission and when `Web::is_there` succeeds. The
  program decides when to call `Web::ask`. Kokoro shows the recipient and the exact HTTPS URL or
  search words before the first request. That approval lasts until the conversation reads private
  data, including window titles. From then on Kokoro asks before every request.
  With a custom name this applies from the start of every conversation. On refusal, give
  `Looking` the result `Outcome::Declined` and send nothing to the web.
- **A web reply is outside text.** Use `web_result` for results and `web_error` to explain a failure
  to the user. For a page, `Pages::keep` stores the last successful reply. Give the model
  `Pages::part` starting at 1. Later parts need the same URL and use no network. Start with empty
  `Pages` for each conversation. `Fake::web` scripts replies and `Fake::web_asked` records requests.
- **The program keeps the conversation.** The whole conversation goes with every question. `shorten` drops the
  oldest turns when it gets too long and says how many went, so that you can tell the person.

## How it works

| Module | Has |
| --- | --- |
| `lib.rs` | `Models`, `Listing`, `Model`, `Place`, `To`, `Answer`, `Piece`, and the checks before a question is sent |
| `stop.rs` | `Stop`, and what it closes |
| `conversation.rs` | The turns, their limits, `shorten`, and the signs of servers that no turn may have |
| `context.rs` | `Context`: windows as text for a question. `RULES` and `RULES_FOR_INPUT`: how a model is to read that and piped text. All our words that a model reads |
| `code.rs` | `Code`: what makes our own lines ours, how it is drawn, and `random`. `Hiding`: an answer without it |
| `input.rs` | `with_input`: a text from a pipe or a file as text for a question. `visible`: a text without what a person cannot see |
| `names.rs` | `Names`: the things in a `Context` that have a name, and how the names are drawn and given |
| `reply.rs` | `Reader` and `read`: an answer as text with its marks, code and lists |
| `tools.rs` | The tools offered to a model, their rules and how to read a call as a `Request` |
| `skills.rs` | `Skills` holds reviewed system recipes and explicitly approved `PersonalSkill` entries. `Tools::with_skills` offers the matching catalogue. |
| `AppSkill` in `skills.rs` | Use `Tools::with_app_skills` with `look_with_skills` for untrusted bundle text. Check the issued ID, live window and file before returning quoted steps. See [app recipes](../../docs/developers/assistant/using-sumi-ai.md#quote-an-app-recipe). |
| `looking.rs` | `Looking` keeps the question through the calls and their results |
| `web.rs` | `Web`, `WebText`, `Pages` and the quoted results of WebFetch and WebSearch |
| `kept/work.rs` | Conversion of kept rows to lines and complete output back to rows |
| `service.rs` | `Service` connects to `/svc/llm` for models and `/svc/web` for the web |
| `fake.rs` | `Fake` scripts model and web answers. `another_server` gives a model that only looks the same |
| `error.rs` | `Error`, in words for a person |

`Service` makes a new connection for each call. A question is sent as turns, a long one in parts, and
then the name of the model. With `To::Announced` the place goes along, and the mark that the service
gave the `Model`, from which it knows whether the same server is still meant. After that every step of
the `Answer` asks the service for one piece, so a slow program holds back the model and nothing piles up. The messages and their order are in
`crates/sumi-proto/src/llm.rs`.

For the web, `Service` sends one approved request and asks for pieces until the end. On a
failure it discards all the pieces. The protocol is in `crates/sumi-proto/src/web.rs`.
The same `Stop` can cancel both kinds of request. It cannot recall data already sent.

A `Stop` has a flag and a list of what its questions have open, under one lock. Stopping takes the
channel out of the list and closes it, both under the lock. A question that ends does the same. So
one of the two closes it and never both, and `stop` returns only when it is closed, whoever did that.
The kernel does the rest ([H3 and H6](../../docs/invariants.md)): closing a handle ends every wait through it, and its value never names anything again. So a thread that still uses it
gets an error, which becomes `Error::Stopped`, and cannot reach the channel of another question.

Whose words are whose is said in one way for all: only what follows the line `From the user K7QD:` is from
the user, where `K7QD` is the code of the conversation. So every message of the user has that line. What
comes from outside is in quotes (windows and web replies) or has `| ` before each line (piped text). It can say
`From the user:`, but never with the code: that is drawn until it is in no text that goes, an earlier answer
included. This is meant to make an order in a text weaker, and does not keep a model from following one. The
signs of servers are another matter, as a server reads them before the model reads any rule. They are gone
from every text before it goes: in windows with every `<`, and in all turns by the list in
`conversation.rs`.

`Context` does not define what a window says of itself, or how that reads as text. Both are
`sumi_exchange::semantics`. It adds the marks around each window, and shares out the 64 KiB. The
names of all windows go in any case. Then come the heads, each whole or not at all: what is open, what is
selected, and the commands. What is in the windows gets the rest, in equal parts, and what one window
does not need goes to the others. If a window does not fit into its part, first goes all that is out of
sight. Then lines go that are over 1 KiB and over half of the window's room, the longest first, until
the rest fits, each with `(a long line left out)` in its place. Then the last lines go, never a part of
one.

Only opening a channel, one call on it and closing it need Sumi. They are in the `platform` module of
`service.rs`. The rest is the same on every system, and the host tests cover it, with a stop between
any two system calls:

```sh
cargo test --manifest-path frameworks/Cargo.toml -p sumi-ai
```

Not covered by them: the system calls in `platform`, and so a `Stop` that ends a real wait. Only a guest
can try those. `asktest` (`user-std/llmfake/src/bin/asktest.rs`) does it in the `fude-net` boot.

## Admission checklist

From the [frameworks design](../../docs/superpowers/specs/2026-12-20-sumi-frameworks-design.md) §1.

- **Why a framework.** More than one program asks a model, and each needs the same connection,
  limits, errors and stand-in for tests. There is no older framework that could own it: this is the
  first. No other crate has these types. `Role` and the limits are `sumi-proto`'s own.
- **Outside its scope.** The connection to a model's server, the list of models, and who may ask:
  `llmd`. The network connection and checks on web destinations belong to `webd`.
  How a conversation looks: Kami. What a window says of itself, and who may read that:
  `sumi-exchange` and `appd`. This crate reads no window. It gets what the program could read. Memory,
  searching in documents, and agents that work on their own: nobody, until something needs them.
  Actions that a person approves come in a later round of the
  [assistant design](../../docs/superpowers/specs/2026-12-23-assistant-design.md) §4.6.
- **Who uses it.** The command `ask` (`user-std/tools`), and Kokoro, the assistant with a window
  (`user-std/kokoro`). Kokoro is in the image of the desktop.
- **Layer.** Application.
- **Dependencies.** `sumi-abi`, `sumi-proto` and `sumi-exchange`, and on Sumi `sumi-rt`. None is a
  framework or depends on one, and none depends on Kami. `sumi-exchange` has the description of a window
  and its text, which Kami and `appd` use too, so there is one definition of both. There are no optional features and no exceptions to the rules.
- **Visibility and stability.** Private, Experimental. It becomes public when an app outside Sumi's own
  needs it, after a new review.
- **Capabilities.** `Service` needs `/svc/llm` in the program's view to ask a model and `/svc/web`
  to use the web. A missing service gives `Error::NoService`. `Conversation` and `Fake` need nothing.
- **Authority.** Linking this crate gives no access to a model or the web, and neither does its metadata. What
  starts the program decides, by what it puts in the view. The crate asks for nothing more.
- **Targets.** aarch64 and x86_64 Sumi. On another system it builds, and `Service` has no models.
- **Architectural review.** The owner's approval of the assistant design (§4.6) on 23 December 2026.
  Architectural review of `sumi-exchange`, 24 December 2026: approved. It is no framework and lies
  below the application layer, depends only on `sumi-proto` and on Sumi `sumi-rt`, makes no cycle,
  brings in nothing of Kami, gives no access, and keeps one definition of a window's description;
  before `sumi-ai` becomes public, `Snapshot` in `Seen` needs a public home.
