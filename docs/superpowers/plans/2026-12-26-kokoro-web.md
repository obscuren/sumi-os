# Kokoro's web tools

This continues [the first four milestones](2026-12-26-kokoro-tools-first.md) under
[the tools design](../specs/2026-12-26-kokoro-tools-design.md), sections 3, 9, 11 and 12.
Review each milestone at the Full tier. Start with a failing test or a recorded baseline.
Run focused host tests and exercise the changed guest behavior on x86_64 and aarch64 with
disposable disks. Keep real questions, names, addresses and returned text out of logs.

## W1. Time and the shared interfaces

### Task 19. Tell the model the local time

Pass the session's `TZ` rule to the sealed assistant through `appd`. Use `sumi-tz` to get the
calendar and the abbreviation in effect at the instant of the question. Use UTC for a missing
or invalid rule. With a clock earlier than 1 January 2026 UTC, omit the line.

Capture one reading when the person asks. Use `sumi_ai::now` to put a line such as
`Sumi: It is Saturday 26 December 2026, 22:16, CET.` just before `From the user CODE:`
in Kokoro's current question. Reuse it for tool calls in that question. Keep it out of the
fixed instructions, previous turns, and the terminal command `ask`. Send no zone rule or
city. Give the app no additional files or services.

Test winter and summer dates, an unset clock, zone fallback, ordinary and tool questions,
and a clock change while a question is in progress. Check the launch environment. In
`kokoro-check`, compare the reading in the first two requests of `call windows` and check
that the request from `ask hello` has none. Keep the existing checks on window names.

### Task 20. Define the web protocol and inspect a response before taking its body

Reserve `0x1b00` and `0x1b01` for `Ask` and `Next` in `sumi-proto`. Pin the
[web message layouts and limits](../../reference/assistant/web-service-protocol.md).
Test all kinds of request and reply, invalid and truncated input, upper bounds, and
the absence of private text from debug output. A codec by itself installs no service.

In `sumi-http`, expose `Url::join` and add a single-request `get_with`. Request identity
encoding and let the caller inspect the status, location, content type and encoding before
accepting a body. Allow a 64 KiB header budget for web pages. Preserve the existing requests,
8 KiB limit and redirect behavior of the current callers. Test refusal, streaming, header
limits and relative URLs. Run the HTTP, client and protocol suites, including the guest
network checks that exercise `fetch` and `llmd`.

## W2. Weather and approval

21. Give a separate service `webd` HTTPS access. Limit destinations to public addresses,
    check every resolved address on every hop, and connect only to a checked address.
    Follow at most five redirects on the same host. Start with Open-Meteo's place search
    and forecast. Respect its [usage conditions](https://open-meteo.com/en/terms) and
    [attribution requirements](https://open-meteo.com/en/licence).
22. Offer `weather` only with the service available. Show the recipient and exact outgoing
    words before the first send. **Owner decision of 26 December 2026.** The first approval
    covers later web calls in this conversation, including model-generated URLs, until
    **Web ×** or the first private read. A window title alone counts. After any private
    read, ask before every web call until **New conversation**, even after removing a window.
    Never give Kokoro direct network access.
23. Use an isolated guest stand-in and made-up requests to check approval, refusal,
    cancellation, missing service and the transition to private data. Check real model
    behavior with synthetic data, including misleading instructions and refusals.

## W3 and W4. Pages and lookup

24. Return bounded plain text from a public HTTPS page. Test response limits, encodings,
    redirects and cancellation. Quote outside text as data.
25. Show the complete address when approval is required. Serve further parts from the
    conversation's copy of that page. Test model-generated addresses on both sides of
    the first private read. Report which site supplied an answer.
26. Add English Wikipedia lookup with titles and sources. Identify the client with the
    public project URL. Apply the same approval rule to searches and page requests.

Follow these milestones with commands on kept rows, skills and Excel as in section 12.
Commands with access to the person's own files need a separate written proposal.
