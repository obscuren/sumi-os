---
title: How Kokoro reads a public page
description: Follow a search from the approval in Kokoro through webd to the website and back, including cancellation and the limits on memory.
audience: internals
subsystem: assistant
topic: webd
status: current
verified_at: "c2ff0f40394ac78debc22aae995473ac20c34f75"
order: 20
sources:
  - frameworks/ai/src/itself.rs
  - user-std/assistant-settings/
  - user-std/webd/
  - user-std/kokoro/src/online.rs
  - user-std/kokoro/src/steps.rs
  - user-std/kokoro/src/work.rs
  - user-std/kokoro/src/tests/online.rs
  - user-std/kokoro/src/tests/slip.rs
  - user-std/appd/src/system.rs
  - user-std/sumi-http/src/
  - user-std/sumi-tls/src/
  - user/conf/services-system.conf
  - crates/sumi-config/src/session_view.rs
  - crates/sumi-config/src/tests.rs
  - crates/sumi-proto/src/web.rs
  - crates/sumi-proto/src/web/tests.rs
  - frameworks/ai/src/web.rs
  - frameworks/ai/src/web/tests.rs
  - xtask/src/sdk/shop/kokoro/web.rs
---

# How Kokoro reads a public page

Someone asks for a forecast. A model suggests a search and then a page. Between
the two it might also ask which windows are open. Should a single press still let
the second address out? And if the person presses Escape while a server is silent,
who can stop the read?

This chapter assumes you know how a thread waits for a reply and what a URL
contains. By the end you can trace the two decisions that authorize a connection,
account for the bytes kept while it runs, and explain when a cancelled call gives
up its place. [The model service](llmd.md) introduces Sumi's port loop, the
thread that waits for messages from several connections at once.

## Two decisions with different owners

Permission to disclose words depends on the conversation. Permission to connect
depends on the destination at the time of the request. A model can supply words
for a tool. It cannot settle either decision. A URL may even name a different
machine by the time it is used, because DNS maps names to addresses anew.

The desktop gives the sealed assistant the available service nodes (D7j, AI3 and
AI5 in the [invariants](../../invariants.md#19-models-assistant-round-1)).
`appd` leaves sockets out of Kokoro's view. `llmd` knows how to contact a
configured model. Its tool replies go back to Kokoro. A second service, `webd`,
has network access and no way to ask for a window. This division makes it possible
to leave out web access at startup and still ask a model a question.

```mermaid
sequenceDiagram
    participant M as Model via llmd
    participant K as Kokoro
    participant P as Person
    participant W as webd
    participant S as Search site
    M->>K: WebSearch Amsterdam
    K->>P: Show host and search words
    P->>K: Send
    K->>W: Ask Lookup
    W->>K: OK
    K->>W: Next
    W->>S: Checked HTTPS GET
    S->>W: HTML
    W->>K: Text
    K->>W: Next
    W->>K: End
    K->>M: Quoted results with source
    M->>K: WebFetch for a result
```

**Figure 1. One search with a short reply.** The first acknowledgement says
a worker slot is reserved. The first `Next` may wait for that worker. The last
arrow begins a new decision. Extracting a link never opens it.

## Follow the search

1. Suppose the model chooses the nine letters `Amsterdam`. `Online::review`
   keeps the exact request with a ticket, the identifier of this step. The card
   shows `html.duckduckgo.com` and the words. It must be visible in full for half
   a second before it accepts a press. A long request takes several such pages.
   `Online::take` consumes the matching ticket once. A late press for a previous
   step cannot approve a replacement.
2. With approval, `Wants::Web` reaches the worker in Kokoro. The framework opens
   a fresh connection. A [Lookup](../../reference/assistant/web-service-protocol.md#ask)
   takes 28 bytes here. There are 16 bytes of header, one byte for kind 3, two
   for the length and nine for the text. No part of the window list is an argument.
   The words themselves could disclose something. Even a question typed by the
   person can contain a secret.
3. In `webd`, `Questions::request` reserves a worker under the user ID of the
   connection. The loop replies, checks the peer is still there, then starts the
   worker. The worker asks the network service for the interface addresses and
   prefix lengths. A failure to get that snapshot stops the request.
4. `search::url` builds the path `/html/?q=Amsterdam`. It encodes any spaces as
   `%20`. The client supplies neither a search server nor extra query parameters.
   `worker::run` builds fresh TLS trust from the system stores (NET12–14).
   A missing date or unreadable trust store can end the request here.
5. For each connection `hop::get` checks the host and the addresses returned by
   DNS. Imagine a name resolving to two addresses, one public and one on the
   local network. `House::outside` must succeed for both. The client connects by
   checked IPv4 address, retaining the hostname for TLS and HTTP. This avoids
   a second lookup between the check and the connection. A same-host redirect
   repeats the checks, up to five times. A different host gets no connection.
   The client can report the suggested URL for a separate decision.
6. The HTTP client requests identity encoding. `page::Reader` checks the response
   type and decodes bytes incrementally. For a search, `Results` takes up to five
   HTTPS links with their titles and excerpts. It reads a destination out of a
   search redirect link locally. A page challenge or unfamiliar layout can cause
   `Changed`. An explicit empty result is a successful answer. A search site
   can change this HTML without warning.
7. The worker sends its answer to the loop and wakes it. The loop can answer a
   waiting `Next` now. `sumi-ai` quotes the returned lines as outside text before
   sending them to the model. The step summary gets the host from the request.
   The summary distinguishes an attempt that failed from a completed read. An attempted
   site also counts for the warning on a later file offer. Even a redirect the service
   refused to follow can supply an address that the model sees. Declining before dispatch
   gives the site no such role. The warning also names the host of the last page read
   if it differs from the last request's host. For example, Kokoro can fetch a page,
   search and then read part 2 of that page from memory. The file offer names both
   sites even though reading part 2 made no request.
   A page author can still put a misleading instruction in the text (AI6).
   The approval checks work even when the model obeys it.

## The second address

If no private data has been read, the approval covers a follow-up fetch, including
an address invented by the model. **Web ×** withdraws it. If the model first
learns a window title, `Online::private` clears the approval and records that
this conversation has read private data. Every further outgoing address or
query then needs a press. Removing a window cannot take its name back from
the model. **New conversation** clears this window history.

Suppose the person has [named the assistant](../../reference/assistant/assistant-file.md)
`Kiko`. The model receives `Kiko` in the first system message. Even if
no window has been read, the model could include this name in a query.
`Online::is_private` checks the process name as well as window history.
`Online::take` consumes the approval without retaining it. A search and
a fetch of its first result therefore need two separate presses, even
immediately after **New conversation**. These transitions are
checked in [Kokoro's tests](../../../user-std/kokoro/src/tests/online.rs).

The same risk exists when a person turns on a
[personal skill](../../reference/assistant/skill-file.md).
The first request includes its name and description. Even if the model
never requests the steps, the search string could disclose the summary.
Kokoro therefore requires a press for **each** outgoing request from
that first question onwards. Starting a new conversation keeps the
enabled skills.

For a page the reader extracts text, including table cells. It skips scripts and
reports omissions. It does not execute scripts, lay out the page or understand
all ways of hiding text. A site built by JavaScript may give little useful text.
The 16 MiB input cap and the limit of 256 KiB of extracted UTF-8 apply at
different points. A body over the input limit fails. The text collector can stop
early and mark a result as cut.

There are two ways to divide a page. The service sends at most 32 KiB of text
per reply, stopping at a character boundary. For example, 40,960 ASCII letters
take 32,768 and 8,192 bytes of text in two replies followed by `End`. The
framework divides the collected page again, allowing 12 KiB for quoted text in
each part for the model. Quoting can expand the text. A later `WebFetch` for the
same URL and part 2 reads from `Pages`, without a new connection. There is only
one cached page. A different URL cannot borrow that page by asking for part 2.

## Stop and reclaim

```mermaid
stateDiagram-v2
    [*] --> New
    New --> Waiting: Ask accepted
    Waiting --> Ready: Worker returns text
    Waiting --> Failed: Error or deadline
    Ready --> Ready: Next takes text
    Ready --> Done: Next takes End
    Ready --> Failed: Answer expires
    Failed --> Done: Next takes failure
    Done --> [*]: Close
```

**Figure 2. States owned by the port loop in `Questions`.** A close can also
discard any earlier state. Only one `Next` can wait at a time. The worker's
lifetime can extend beyond the connection.

With a slow server, closing the connection sets a cancellation flag and sends
the socket to a helper for interruption through `Cancel`. The loop can then
serve other connections. A lookup or connect already in progress may still
have to finish. A late answer cannot be delivered to a closed connection.
`Questions::ended` releases the worker slot even then. The timeout for a
connect or a silent socket is 10 seconds, with a 60 second overall deadline.
Uncollected text expires 60 seconds after completion. Stopping cannot recall a
request the site has already received.

The limits are separate because opening a connection, doing work and keeping
an answer have different costs. Eight connections and two workers per user
fit within sixteen connections and four workers in all. At most 16 × 256 KiB,
or 4 MiB, of completed text can wait in those connections. This is a derived
bound on that text alone. It excludes stacks, TLS, temporary buffers and the
loop's messages. The service configuration limits the process to 8,192 frames.

In the forecast example, the model can read the page from the search without
another click until it learns a window title. Escape can interrupt a pending
page even then. See the [service tests](../../../user-std/webd/src/questions/tests.rs)
for the accounting, the [hop tests](../../../user-std/webd/src/hop/tests.rs) for
destination checks, and [the guest procedure](../../engineering/assistant/model-checks.md#kokoro-check)
for the path through the desktop.
