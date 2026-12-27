---
title: How Kokoro checks a personal skill
description: Follow one file through the session broker, the review and the checks before each model request.
audience: internals
subsystem: assistant
topic: personal-skills
status: current
verified_at: "280a92be7fdc3301f64c82da685a34de6763c110"
order: 40
sources:
  - apps/Shop/skills/order-note/SKILL.md
  - user-std/appd/src/recipes/bundle.rs
  - user-std/appd/src/driver/access.rs
  - user-std/appd/src/driver/desktop/clients.rs
  - user-std/kokoro/src/app_skills.rs
  - user-std/kokoro/src/tests/app_skills.rs
  - xtask/src/sdk/shop/kokoro/bundle.rs
  - frameworks/ai/src/seen.rs
  - frameworks/ai/src/looking.rs
  - user-std/kokoro/src/tests/panel/personal.rs
  - user-std/kokoro/src/online.rs
  - user-std/appd/src/driver.rs
  - user-std/appd/src/driver/recipes.rs
  - user-std/appd/src/driver/ending.rs
  - user-std/appd/src/recipes.rs
  - user-std/appd/src/recipes/tests.rs
  - user-std/logind/src/program/graphical/broker.rs
  - user-std/appd/src/guest.rs
  - user-std/appd/src/system.rs
  - user-std/sumi-exchange/src/lib.rs
  - user-std/sumi-exchange/src/recipes.rs
  - user-std/sumi-exchange/src/recipes/
  - frameworks/ai/src/skills.rs
  - user-std/kokoro/src/personal.rs
  - user-std/kokoro/src/state.rs
  - user-std/kokoro/src/steps.rs
  - user-std/kokoro/src/window.rs
  - user-std/kokoro/src/window/personal.rs
  - user-std/kokoro/src/view.rs
  - user-std/kokoro/src/trail.rs
  - user-std/kokoro/src/view/skills.rs
  - user-std/kokoro/src/work.rs
  - user-std/kokoro/src/tests/skills.rs
  - xtask/src/sdk/shop/kokoro/personal.rs
---

# How Kokoro checks a personal skill

Suppose someone approves `test-note`, a recipe that asks for a short
heading. Before the next question, an editor adds a line asking the
model to send a search. Which version will the model see?

This chapter assumes you know how a channel transfers a handle.
Follow the [example file](../../reference/assistant/skill-file.md#syntax-and-limits)
to see how the desktop limits file access, what approval covers and
where a change can interrupt a question.

## Separate reading from sharing

A directory handle can grant access to more files than one operation
needs. A broker can expose a smaller operation by keeping that handle
and accepting only a constrained request. Here the session broker
`appd` already knows the signed-in user and the applications it started.
It gives the verified assistant a private `skills` channel. The assistant
receives neither the home directory nor a general file opener.
See [D7j and N2](../../invariants.md).

A successful read establishes which bytes the desktop returned. A second
decision belongs to the person. The file's description can steer the
model before any tool call, so permission covers the header as well as
the body. A folder name alone would survive the edit in our example.

```mermaid
sequenceDiagram
    participant U as Person
    participant K as Kokoro
    participant D as appd
    participant M as Model service
    U->>K: Open Skills
    K->>D: List names and read test-note
    D-->>K: Original file
    K-->>U: Show the whole file
    U->>K: Turn on
    K->>D: Read test-note again
    D-->>K: Same bytes
    U->>K: Ask a question
    K->>D: Recheck the approved file
    alt Same bytes
        K->>M: Name and summary with the question
    else Changed or unavailable
        K-->>U: Skill turned off, send stopped
    end
```

**Figure 1. The check for a question with tools.** Each read uses its
own reply channel. The same comparison also protects later requests
in the question. The model service gets no file channel.

The [launch code](../../../user-std/logind/src/program/graphical/broker.rs)
gives the broker `USER` and `HOME`. The [session](../../../user-std/appd/src/recipes.rs)
checks the kernel's sender stamp against the live, ready application
instance and its signed-in owner. The [driver](../../../user-std/appd/src/driver/recipes.rs)
checks that the child and reply channel are live and that no control
message is waiting before and after the read. The broker allows 250 ms
for this work on its event loop.

For `test-note` the broker first checks the real directory at
`/home/<user>` against the session user. The regular file must belong
to that user and have a real identity on the same service. An open
file handle can still refer to the old file after a rename. The broker
therefore reopens the path and compares its attributes and identity
with the first observation. An interrupted or short read fails too.
This catches replacement during a read. Comparing the bytes with the
approved copy in Kokoro also catches changes between reads.

## The private messages

The [wire definitions](../../../user-std/sumi-exchange/src/recipes.rs)
belong to the desktop and assistant built together. Each request carries
one fresh channel end. A successful response is a single message on
that channel without handles. The first four bytes identify the message.
A name is a one-byte byte count followed by that many ASCII bytes.

| Direction | Tag | Remaining bytes |
| --- | --- | --- |
| Assistant to broker | `SKL1` | None |
| Broker to assistant | `SKN1` | One-byte count and up to 24 names in strictly increasing order |
| Assistant to broker | `SKR1` | One personal folder name |
| Assistant to broker | `SAL1` | Window generation and launch number |
| Assistant to broker | `SAR1` | Window generation, launch number and one app recipe folder name |
| Broker to assistant | `SKF1` | Unsigned 16-bit little-endian length and that many file bytes, at most 8,448 |

For example, `SKR1` followed by byte 9 and `test-note` fits in 14
bytes. The request contains no account name or path. In app requests,
the generation and launch number are nonzero unsigned 64-bit integers,
little-endian. A maximum length `SAR1` takes 85 bytes. Both list calls
return `SKN1` and both reads return `SKF1`. The decoder rejects invalid
names, truncation and trailing bytes. For personal requests the desktop
constructs the path under the session's own `~/.config/sumi/skills`.
A missing skills folder yields an empty list. A malformed entry,
duplicate or incomplete enumeration prevents a successful list.

The [client](../../../user-std/sumi-exchange/src/recipes/client.rs)
keeps the startup handle for the process. It waits on the fresh channel
for at most one second per operation, checking for cancellation between
waits of at most 16 ms. Failure can close the channel without a reply.
When the caller stops waiting it drops its end. A late reply cannot be
mistaken for the answer to another read.

## How an app recipe differs

The same private channel can ask about one window. A model's arguments
never reach the file opener. The [broker](../../../user-std/appd/src/driver/recipes.rs)
requires both the skill and window reader rights. It checks which
running copy holds that window's lease, its generation and installation,
owner, session and description support. The window list from `windowd`
requires the reader in front and must include the target on this
desktop, unminimised. A covered window qualifies. The broker repeats
these checks after the file operation and checks for cancellation,
lock or logout after the last window query.

At launch [the bundle reader](../../../user-std/appd/src/recipes/bundle.rs)
uses the installed copy's application directory. For a nonempty
catalogue it rechecks the manifest and code. It records directory and
file identities, metadata and BLAKE3 digests, with a 250 ms budget.
The expected owner is the signed-in user for a home installation and
root for a system installation. A list rechecks all recorded files.
A read rechecks the requested one. The broker can decline either
operation. Only reopening the app can pick up a new recipe.

Opening **Skills** starts local discovery after the personal listing.
The window checks at most 24 eligible windows. It stops starting reads
after one second, and the final window has its own one-second limit.
Closing or refreshing the dialog cancels old work. The display keeps
only names and sources. It issues no IDs and sends no model question.

During a question [Kokoro](../../../user-std/kokoro/src/app_skills.rs)
builds a separate list after a successful `look`. It assigns fresh
IDs, avoiding enabled names and the conversation code. It fits the
window in the result first, then appends descriptions in the space
left. Only a complete entry in the final result makes its ID usable by a
later model response. On `skill` the worker asks about the original
window again. The entire returned file must still match. Both the
summary and the steps are quoted outside text. Losing focus during
the lookup cancels it, even if focus returns before delivery. A closed
window prevents a new lookup. Closing it cannot retract text already
sent to the model.

If a worker cannot start or ends without a reply, [`Window::done`](../../../user-std/kokoro/src/window.rs)
finishes the pending lookup with an empty result. A successful `look`
still returns the window description. A request for the steps gets a
refusal. A late reply for that ticket has no effect. After two reads,
an issued ID gets the same limit notice as any other available recipe,
without starting a worker.

## At the model boundary

[`PersonalSkill`](../../../frameworks/ai/src/skills.rs) keeps the entire
validated file in an immutable reference-counted allocation. Copies
share those bytes. The approved catalogue has a separate section for
personal names and summaries. `skill` looks up a name in that catalogue.
A request for `test-note` can return its steps only while it is enabled.
It counts against the same two reads per question as a system recipe.

The [Skills dialog](../../../user-std/kokoro/src/view/skills.rs) marks
personal rows and the entire review private in Kami, even before approval.
When a short list of valid personal rows fits below the header and
there is no notice, the rows stay above the scrolling list. This keeps
Tab from **Back** to **Review** stable if the app entries arrive later
and add a scroll bar. Longer lists and notices scroll with the recipes.
When the catalogue contains a personal summary, the [rules preview](../../../user-std/kokoro/src/view.rs)
is private too. `Step.private_recipe` marks calls that read a personal
or app recipe and lookups that include app summaries.
The [step display](../../../user-std/kokoro/src/trail.rs) still hides
the name and result from window descriptions if the approval expires.
This protection covers the controls and step details. Ordinary answer
text can repeat details and remains readable.

Before a model with tools sees a personal summary, `Online::personal_skills`
clears any general web approval. Each search or page fetch needs a press
even if the model never asks for the recipe's instructions.

The [worker](../../../user-std/kokoro/src/work.rs) checks the approved
copies before asking the model, including an attempt after a busy
response. This trades more reads for an exact comparison. With 24
personal recipes at the size limit, a full pass compares at most
202,752 file bytes. This is a derived upper bound on the payload.
It says nothing about filesystem latency or allocation overhead.

A comparison cannot freeze a file while a server is answering. An
edit after the comparison cannot substitute new bytes into the request
because the request uses the approved copy. If the edit remains, the
next comparison detects it. The check cannot detect an edit undone
before the next read, or withdraw text already sent.

In our example, the new line changes the bytes. A check that sees it
turns the recipe off and sends neither version. Reviewing the edited
recipe can enable it again. Even then, a request to search still needs
its own [web approval](webd.md). Follow [AI6](../../invariants.md#19-models-assistant-round-1)
and the [guest check](../../engineering/assistant/model-checks.md#check-a-personal-skill)
to reproduce the decision.
