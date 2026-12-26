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

## W2. General web access and approval

The owner clarified that weather is an example. Build the two general tools together so
a search can lead directly to a page. Retire the unused weather request and failure
code. Keep their wire numbers reserved. A search covers the web beyond Wikipedia.

21. Give a separate service `webd` HTTPS access. Limit destinations to public addresses,
    check every resolved address on every hop, and connect only to a checked address.
    Follow at most five redirects on the same host. Recheck trust for each call. Support
    cancellation. Limit workers to two per user and four in all. Keep all private strings
    out of logs. Make the service optional for desktop startup.
22. Offer `WebFetch` and `WebSearch` only with the service available. Show the recipient and
    exact outgoing address or search words before the first send. **Owner decision of 26 December 2026.** The first approval
    covers later web calls in this conversation, including model-generated URLs, until
    **Web ×** or the first private read. A window title alone counts. After any private
    read, ask before every web call until **New conversation**, even after removing a window.
    Never give Kokoro direct network access.
23. Use an isolated guest stand-in and made-up requests to check approval, refusal,
    cancellation, missing service and the transition to private data. Check real model
    behavior with synthetic data, including misleading instructions and refusals.

24. Return bounded plain text from a public HTTPS page. Test response limits, encodings,
    redirects and cancellation. Quote outside text as data. Omit scripts and say when
    page content is left out. Test a page containing instructions addressed to the model.
25. `WebFetch` takes a URL and an optional part number, counting from one. Serve later parts
    from the conversation's single cached page without any network request. Test
    model-generated addresses on both sides of the first private read. Report which site
    supplied an answer.
26. `WebSearch` takes a query. Use DuckDuckGo's [HTML search](https://duckduckgo.com/duckduckgo-help-pages/features/non-javascript)
    and return up to five results with titles, HTTPS addresses and snippets. Follow no
    result automatically. Test the search and fetch sequence, including a forecast and
    a second subject, an empty result, and a search provider refusing a request.

Follow these milestones with commands on kept rows, skills and Excel as in section 12.
Commands with access to the person's own files need a separate written proposal.
