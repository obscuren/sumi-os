---
title: Change the protocol of /svc/llm
description: Change model and web messages without breaking a client or sending text to the wrong place.
audience: contributing
subsystem: assistant
topic: changing-the-protocol
status: current
verified_at: "c2ff0f40394ac78debc22aae995473ac20c34f75"
order: 10
sources:
  - user-std/appd/src/recipes/bundle.rs
  - user-std/appd/src/driver/access.rs
  - xtask/src/sdk/shop/kokoro/bundle.rs
  - user-std/sumi-exchange/src/recipes.rs
  - user-std/appd/src/driver/recipes.rs
  - user-std/appd/src/recipes.rs
  - xtask/src/sdk/shop/kokoro/personal.rs
  - user-std/assistant-settings/
  - user-std/sumi-exchange/src/assistant.rs
  - user-std/appd/src/driver/desktop.rs
  - user-std/tools/tests/ask_name.rs
  - xtask/src/sdk/shop/kokoro/name.rs
  - crates/sumi-proto/src/llm.rs
  - crates/sumi-proto/src/web.rs
  - crates/sumi-proto/src/web/tests.rs
  - crates/sumi-proto/src/tests.rs
  - user-std/llmd/src/
  - frameworks/ai/
  - share/skills.txt
  - share/skills/
  - xtask/src/image/skills.rs
  - xtask/src/sdk/shop/kokoro/skills.rs
  - user-std/tools/src/ask.rs
  - user-std/tools/tests/ask.rs
  - user-std/llmfake/
  - user-std/kokoro/src/
  - user-std/webd/
  - user-std/workrun/
  - user-std/appd/src/driver/commands.rs
  - xtask/src/sdk/shop/kokoro/commands.rs
  - xtask/src/user.rs
  - user-std/webfake/
  - crates/sumi-config/src/session_view.rs
  - crates/sumi-config/src/tests.rs
  - user-std/appd/src/system.rs
  - user/conf/services-system.conf
  - user/testconf/models.toml
  - xtask/src/net_tools.rs
  - xtask/src/kura.rs
  - xtask/src/image.rs
  - xtask/src/sdk/shop/kokoro.rs
  - xtask/src/sdk/shop/kokoro/web.rs
---

# Change the protocol of /svc/llm

A change here can do harm in two ways that a compiler does not see. An older client can
misread a new message. And text that a person asked can end up on a computer that nobody
told them about, or in a log. Start from the test that pins today's rule. Then follow
the change through every part that carries it. For `WebFetch` and `WebSearch`, also
follow the [separate web request](#web-messages).

## Reproduce the current rule

From the repository root, with the pinned toolchain and cached dependencies:

```sh
cargo test --locked --offline -p sumi-proto llm
cargo test --locked --offline --manifest-path user-std/Cargo.toml -p llmd \
    a_question_and_its_answer
```

The first runs the tests of the codec. `the_numbers_are_pinned` has the number and the bytes of
each message that tools need, and `model_fixed_bytes` those of the others. The numbers `0x1a00` to
`0x1a0f` are in no other file of the crate: `cargo test --locked --offline -p sumi-proto
model_ordinals_are_unique` checks that. The second sends `Turn`, `Ask` and `Next` through `Questions`, the part of
`llmd` that decides.

## Find the owner

| Part | Owns |
| --- | --- |
| [`llm.rs`](../../../crates/sumi-proto/src/llm.rs) in `sumi-proto` | The messages, the limits that a client may know, and the text that says in which order they come. **It is the contract.** |
| [`questions.rs`](../../../user-std/llmd/src/questions.rs) in `llmd` | The order, the limits, the times, and the line in the log |
| [`models.rs`](../../../user-std/llmd/src/models.rs) | `/etc/models.toml`, and which addresses may be `http` |
| [`chat.rs`](../../../user-std/llmd/src/chat.rs) | The request to a server, and reading its stream |
| [`worker.rs`](../../../user-std/llmd/src/worker.rs), [`pipe.rs`](../../../user-std/llmd/src/pipe.rs) | One connection to a server, and its pieces |
| [`service.rs`](../../../frameworks/ai/src/service.rs) in `sumi-ai` | The client |
| [`fake.rs`](../../../frameworks/ai/src/fake.rs) | The stand-in. It refuses what can be known without a service, such as a question that is too long. While it has a script it also answers for a model that it does not list: `UnknownModel` and `NoModel` come only when none is left. `Busy`, and `PlaceChanged` for a model that has moved, come only from a script. |
| [`ask.rs`](../../../user-std/tools/src/ask.rs) | What a person is told, and when |
| [`llmfake`](../../../user-std/llmfake/src/lib.rs) | The server of the guest checks |

[How `llmd` works](../../internals/assistant/llmd.md) explains the threads.

## Rules to keep

- **AI1 to AI5** in [the invariants](../../invariants.md#19-models-assistant-round-1).
  Above all: no new way to reach a server that is not in the file, no `http` to another
  address, and no word of a question, an answer or a server in a log.
- **A server's words are made fit to read.** They go through `why` in
  [`lib.rs`](../../../user-std/llmd/src/lib.rs) before they go to a client. A server can
  repeat what it was sent. So if `llmd` ever sends a key, cut the key out there.
- **A status is for a program, and `Failed` is for a person.** Do not add a status for
  something that only a person can act on.
- **The loop never waits.** What can take long belongs to a worker or the helper.
- **The person is told where a question goes before it goes, and it goes there or nowhere.** A
  new client shows the place and sends it along in `Ask` with the model's mark, as `ask` does.
  `llmd` compares both before anything leaves (`CHANGED`).
- **No client learns a model server's address.** The mark is a hash with a key. If `Entry` in `models.rs` gets a
  field that decides where a question goes, `Marks::of` has to take it in. It does not build until
  you have decided.
- **A stopped answer never keeps its user waiting,** but it keeps its place among the four
  until its worker has ended. The memory limit in `services-system.conf` counts on that.
- **No `Debug` shows words** of a call or a result. The derived one would, so `Tool`, `Call` and
  `CallResult` have their own, which gives lengths (`debug_shows_no_words_of_a_call`).
- **Every size has a limit** before memory is used for it, and a limit of the protocol
  is in `llm.rs`.

## Add a message or a kind of piece

1. **A new request** gets the next free number of the block `0x1a00` to `0x1a0f`. An
   older `llmd` answers it with `UNSUPPORTED`, and the question goes on. So a client
   can try it and do without.
2. **A new kind of `Piece`** gets the next number of the first byte. An older client
   refuses the whole piece. So `llmd` sends it only to a client that has shown, with a new
   request, that it knows it. The kinds 4 and 5, `Call` and `BrokenCall`, are the example:
   they go only to a client that sent a `Tool` in the same question. Every other client gets
   the first four kinds, with the bytes that they always had
   (`older_pieces_keep_their_bytes`).
3. **Do not change a message that is there.** A new field at its end is refused by the
   old codec. Make a new request, as `ListDetails` is one for what `Models` has no room for.
   `Models` and `Ask` did change in place, twice on 24 December
   2026. Nothing outside this repository uses them.
4. Write the codec and its tests in `sumi-proto`: a message at its limit, one past it,
   and one cut at every byte.
5. Write the order and the refusals in the text at the top of `llm.rs`. Then add a
   test in `questions.rs` that fails, and the code.
6. Give `sumi-ai` a function, and `Fake` the same answer. `Piece` and `Error` of `sumi-ai` are
   `#[non_exhaustive]`, so a new kind does not break a program. `Piece` of `sumi-proto` is not:
   `sumi-ai` does not build until `read_piece` in `service.rs` handles the new kind.
7. Update the [protocol's
   reference](../../reference/assistant/model-service-protocol.md) and, if a person sees
   a difference, the pages for users and administrators.

## Change the assistant name

The setting is local to the user. No new message goes to `llmd`.
Trace [the reader](../../../user-std/assistant-settings/src/reader.rs)
from `appd` and `ask`. Keep identity checks on the opened file and
the sealed launch. The window needs only the validated name. Keep the
application ID, capability checks and the model's `called` value separate.
When updating Rust's Unicode version, recheck the letter and decimal
digit boundaries in [the validator](../../../user-std/sumi-exchange/src/assistant.rs).

Run the [assistant name checks](../../engineering/assistant/model-checks.md#check-the-assistant-name).
They must fail if an app name gets through, a marker changes the name,
a terminal sends the name without its notice or a second web request
starts without its own approval.

## Add a setting or a kind of server

A new key in `/etc/models.toml` belongs in `read_entry` in `models.rs`. Unknown keys are
refused, so an older `llmd` refuses an entry that has the new one. The reasons for a
refusal go to everyone who asks: name the key, and never quote its value. If the key goes to the
server, an entry without it must have the same request as before, byte for byte
(`a_request_has_only_the_settings_that_are_there`).

**A key for a paid service is not such a setting.** Everyone can read the file. The
[design, §4.1](../../superpowers/specs/2026-12-23-assistant-design.md) plans a store of
`llmd`'s own for keys, as a step by itself.

A new `kind` of server is a part of `llmd` beside `chat.rs`. The clients see no
difference but the place.

## Run the checks

```sh
cargo test --locked --offline -p sumi-proto
cargo test --locked --offline -p sumi-config
cargo test --locked --offline --manifest-path user-std/Cargo.toml -p llmd
cargo test --locked --offline --manifest-path user-std/Cargo.toml -p llmfake
cargo test --locked --offline --manifest-path user-std/Cargo.toml -p tools --test ask
cargo test --locked --offline --manifest-path frameworks/Cargo.toml -p sumi-ai
cargo test --locked --offline -p xtask net_tools
```

What a failure tells:

| Failing test | What went wrong |
| --- | --- |
| `plain_http_is_for_this_machine_and_the_qemu_host` | A question could leave the computer without encryption |
| `a_changed_place_is_refused_before_anything_is_sent` | A question can go to another computer than the one that the person was told |
| `another_server_behind_the_same_words_is_refused` | The same, if `place` reads as before |
| `the_mark_says_nothing_of_the_address` | A client can find out a server's address, or that two models share a server |
| `two_answers_a_user_and_four_in_all`, `one_place_stays_for_others` | One user can keep the service from others |
| `the_log_tells_how_an_answer_ended` | The line in the log changed. Check that it has no words. |
| `llmd_logs_no_words` (xtask) | The `fude-net` boot no longer watches the log for words |
| `a_failure_names_the_place` | A person is not told which computer failed, or a redirect was followed |
| `llmd_is_configured` (sumi-config) | The service's view, limits or place in the order changed, or another service got `/svc/llm` |
| `llmd_can_reach_no_window` (sumi-config) | The program that talks to the models got a way to the desktop |
| `only_a_terminal_and_kokoro_get_the_model` (appd) | Another application got `/svc/llm` |
| `the_longest_messages_fit` | A new limit makes a message longer than its buffer |

All of `llmd` but `program.rs` is a library, which these tests use. `program.rs` builds
only for Sumi, so what you change there has no host test. Keep decisions out of it.

Then run the guest checks for `ask`: [the boots and what they must
show](../../engineering/assistant/model-checks.md). They need the owner's go and the
shared QEMU lock. If you change what `ask` or `llmfake` prints, change the steps in
`net_tools.rs` too. For the steps up to `n53.out` no host test compares the two: one with an old
text fails only in the boot. For the later ones `ask_steps_say_what_the_programs_say` (xtask)
compares the list of `ask -l`, the messages for `Busy`, `Stopped` and `PlaceChanged`, and
`llmfake`'s lines with their sources.

## Add a system recipe without changing the protocol

The `skill` call uses the existing tool and result messages. The private
framework checks the catalogue and arguments. Only Kokoro decides
whether to supply a recipe. Treat each recipe as code that can influence
the model. Keep personal or app text out of these files.

1. Reproduce the problem with fixed synthetic inputs and seeds. Keep
   the original answers, calls, refusals, unnecessary reads and timings.
2. Create `share/skills/<name>/SKILL.md`. Add the same name on its own
   line in [the image list](../../../share/skills.txt), in ascending
   order. Use lowercase ASCII letters or digits separated by single
   hyphens, at most 64 bytes. Avoid links and other files. Only listed
   recipes enter the [sealed image](../../../xtask/src/image/skills.rs).
3. Use the exact header in [this example](../../../share/skills/tidy-a-folder/SKILL.md).
   Write UTF-8 with LF line endings. Between the two `---` lines put
   `name: ` and the folder name, then `description: ` and one summary
   of at most 160 bytes on the next line. The instructions after the
   header get 8 KiB including line endings. The catalogue takes up
   to 24 different names. A malformed entry can disable the whole list.
4. Run the [framework example](../../developers/assistant/using-sumi-ai.md#offer-a-system-recipe)
   and `cargo test --manifest-path user-std/Cargo.toml -p kokoro --lib skills`.
   Check for a name and a summary in the initial request, a body only
   after a valid call, and no third read. Repeat the trial and the
   [two guest checks](../../engineering/assistant/model-checks.md#kokoro-check).
   Keep a recipe only if it helps. An action, file or web request must
   meet the same conditions with and without it.

## Check a change to personal skills

Follow the [file format](../../reference/assistant/skill-file.md)
from `appd` through **Skills** to the model. The desktop channel and the
model's `skill` call have different callers. Only the sealed assistant
can ask the desktop for a file. A model can supply a name to look up in
the enabled list. Never build a path from model arguments.

1. Use a disposable user and run the [personal skill checks](../../engineering/assistant/model-checks.md#check-a-personal-skill).
   Compare the list, review and first model request. The first request
   can include an enabled summary. The body needs a successful call.
2. Before changing the parser, add a failing test that replaces a single
   byte after review. Cover a description change as well as a body
   change. Check the second request of a question and a busy retry too.
   Neither version should be sent after a failed comparison.
3. Keep the evidence for D7j and AI6 in the Full review. Check rejection
   of a copy of the assistant and a request from another user. Recheck
   disclosure, cancellation and revocation when changing the window.

## Check an app recipe change

The [private channel](../../internals/assistant/personal-skills.md#the-private-messages)
uses a generation and window number for app requests. A change to either
selector requires checking both endpoints. Keep the model protocol
independent. Only a completed `look` result can introduce an app recipe
ID. The model never chooses a path or installation.

1. Run the [bundle, broker, assistant and guest checks](../../engineering/assistant/model-checks.md#check-an-app-recipe).
   Include a stale lease, changed file and lock while reading.
2. Check the first request, tool definitions and window list for any
   app recipe text. In later requests check the summary and steps
   separately, including a hostile example and a clipped result.
3. Compare the user's **Show** view with what was sent. Check that
   app rows and recipe details stay out of Kami descriptions.
   Refuse a web request and check that the model cannot reverse it.

## Web messages

The [web protocol](../../reference/assistant/web-service-protocol.md) has its own ordinals
and limits in [`web.rs`](../../../crates/sumi-proto/src/web.rs). A model's call reaches Kokoro
through `/svc/llm`. Only Kokoro decides whether to send that request to `/svc/web`.
`webd` receives no proof of approval. Preserve [AI3 through AI6](../../invariants.md#19-models-assistant-round-1)
even if a model follows an instruction hidden in a page.

### Trace a search and a page

1. Reproduce the current behavior with `the_first_call_asks` in
   [Kokoro's tests](../../../user-std/kokoro/src/tests/online.rs). Script a reply with
   `Fake::web`. Before approval, check that `web_asked()` is empty. After approval, compare
   the one recorded `Ask` with the exact query or address on the slip. Add a failing case
   for the behavior you want to change.
2. Follow the tool's arguments from [`tools.rs`](../../../frameworks/ai/src/tools.rs)
   through `Looking` to [`steps.rs`](../../../user-std/kokoro/src/steps.rs).
   `WebSearch` becomes `Ask::Lookup`. Part 1 of `WebFetch` becomes `Ask::Page`.
   Later parts must use the single page in memory without another request. A missing
   part must never cause a fetch.
3. Check [`Online::review`](../../../user-std/kokoro/src/online.rs) before any
   [`Wants::Web`](../../../user-std/kokoro/src/state.rs) is sent. The first approval
   covers model-chosen URLs until **Web ×** or a private read. After **Web ×** the next
   request needs approval again. After any private read, even a window title, every send
   needs its own press until **New conversation**. A custom assistant
   name or an enabled personal recipe keeps that rule in force across
   **New conversation** too.
   Exercise two calls in the same model reply and a change of model. A stale ticket,
   a refusal or a second click must never start another send. `Outcome::Declined` ends
   the calls for that question.
4. [`Job::run`](../../../user-std/kokoro/src/work.rs) calls
   [`Web::ask`](../../../frameworks/ai/src/web.rs) in the background. The
   [client](../../../frameworks/ai/src/service.rs) sends one `Ask` per connection and
   reads one `Next` at a time. Change both ends, including
   [`Questions`](../../../user-std/webd/src/questions.rs), and script the same outcome
   in `Fake`. Discard partial text on failure. Closing the channel cancels the request.
5. [`webd`](../../internals/assistant/webd.md) owns the network connection.
   Keep the destination checks in [`hop.rs`](../../../user-std/webd/src/hop.rs) on
   every hop. A search sends the query to the fixed search host. It opens no result.
   A redirect to a different host stops with `Why::Elsewhere`. A further fetch must
   go through Kokoro again. Keep query words, URLs, replies and failure details out of logs.

For a wire change, start with an exact byte sequence in the
[codec tests](../../../crates/sumi-proto/src/web/tests.rs). Keep request tag 1 and
failure tag 13 reserved. Check both directions, every truncation, the largest valid
message and an overlong field. Count the header against the channel limit. Check
that debug output of a request, part or failure contains none of its text.

### Check a web change

Run these focused host checks from the repository root. The two cancellation tests
in `webd` need permission to open sockets on the host's loopback interface.

```sh
cargo test --locked --offline -p sumi-proto web
cargo test --locked --offline -p sumi-config web
cargo test --locked --offline --manifest-path user-std/Cargo.toml -p appd --lib only_kokoro_gets_the_web_service
cargo test --locked --offline --manifest-path user-std/Cargo.toml -p webd -p webfake
cargo test --locked --offline --manifest-path user-std/Cargo.toml -p kokoro --lib online
cargo test --locked --offline --manifest-path frameworks/Cargo.toml -p sumi-ai --lib web
```

| Failing test | Check first |
| --- | --- |
| `webd_can_reach_no_window`, `only_kokoro_gets_the_web_service` | Which service or app gained access |
| `titles_cancel_permission_even_between_two_calls_of_one_answer` | Whether the second request can go out without fresh approval |
| `partial_broken_or_overlong_web_replies_are_discarded` | The order, header checks and total byte count in `read_web` |
| `it_connects_to_the_address_that_was_checked`, `each_hop_is_looked_at_again` | Whether every resolved address was checked before connecting |
| `web_search_finds_sources_and_never_visits_a_result` | Whether extracting a result has begun to make requests |
| `the_log_has_no_word` | Whether private text reached the service log |

If you change a tool's schema or prompt, inspect the JSON from the
[`tools` example](../../developers/assistant/using-sumi-ai.md#let-the-model-call-tools).
Try it with a real model on synthetic questions. Include a search followed by a fetch,
a page that tells the model to send private text, and a refusal. Compare the model's
calls with the requests that actually went out. A prompt alone cannot enforce approval.

For the guest check, follow the [test setup](../../engineering/assistant/model-checks.md).
Run `cargo xtask kokoro-check --arch x86_64` and `cargo xtask kokoro-check --arch aarch64`
on disposable disks. The [web steps](../../../xtask/src/sdk/shop/kokoro/web.rs)
use a loopback-only build of `webd` and a synthetic HTTPS server, `webfake`. Expect one
search and one fetch after the first press, a third request interrupted by Stop, and
no fourth request after a private read and a refusal. Keep that test build, server
and test certificate out of the normal image.

## Change the calculation on kept rows

A `work` call arrives over the model protocol. The dedicated channel to
[the runner](../../internals/assistant/workrun.md) stays private to this
boot image. There is no new message on `/svc/llm`. Preserve D7j and AI6.

1. Reproduce the change with a fixed input in
   [the command tests](../../../user-std/kokoro/src/tests/commands.rs).
   Start with `work_rows_go_with_their_window` for the source window,
   `work_makes_it_private` for web approval, or `a_worked_file_says_so`
   for the file offer. Add a failing case before changing the implementation.
2. Follow `Tools::WORK` through `KeptRows::lines`, `Wants::Commands` and
   `client::execute`. To change the channel, update both halves of
   [the codec](../../../user-std/workrun/src/wire.rs) and its tests for
   invalid frames and wrong handle counts. Keep `SystemApp::permits_command`
   in step with the start message. The desktop sees no row data.
3. For a change to the programs, check `line::read`, `guest::launch` and
   `pipeline`. Look at every handle that reaches a child. Quoting arguments
   alone cannot prevent a program from opening a file. Keep model arguments,
   output and diagnostics out of process listings and logs.
4. Trace `command_answer` through `Kept::worked`. A partial result, a bad
   width or a failed stage must leave the previous sets intact. Check a
   complete result in a follow-up `find` and in the save preview.

```sh
cargo test --locked --offline --manifest-path user-std/Cargo.toml -p workrun -p appd -p kokoro -p llmfake
cargo test --locked --offline --manifest-path user-std/Cargo.toml -p tools --test sort
cargo test --locked --offline --manifest-path frameworks/Cargo.toml -p sumi-ai
cargo test --locked --offline -p xtask sdk::shop::kokoro
cargo xtask --arch aarch64 kokoro-check
cargo xtask --arch x86_64 kokoro-check
```

Use disposable images for [the guest checks](../../engineering/assistant/model-checks.md).
Keep the five `llmfake` cases in step with
[the script](../../../xtask/src/sdk/shop/kokoro/commands.rs).
`call work Orders` checks the leading amount and the two presses.
`call work-pipe Orders` checks an early reader and an explicit failure.
`call work-files Orders` checks refusal, `call work-ever Orders` checks
excess output and `call work-stop Orders` checks a silent program.
A new file from a command, a surviving worker or an incomplete result
offered for saving is a regression. Repeat the synthetic model trial if
the tool description, instructions or result text changes.

## Review

A change of the protocol, the configuration, the addresses or what is logged is **Full**
tier in [AGENTS.md](../../../AGENTS.md): a verifier, a review against the design and a
review of quality. Tell the reviewers which text can now leave the computer that could
not before, even if the answer is none.
