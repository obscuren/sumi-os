---
title: The /svc/web protocol
description: Request and reply layouts, limits, and failure codes for the web service.
audience: reference
subsystem: assistant
topic: web-service-protocol
status: current
verified_at: "3fd31a480d54587e52626c28f16f4aba9916512a"
order: 40
sources:
  - crates/sumi-proto/src/web.rs
  - crates/sumi-proto/src/web/tests.rs
  - crates/sumi-proto/src/header.rs
  - crates/sumi-proto/src/lib.rs
  - crates/sumi-abi/src/
  - user-std/webd/src/
  - crates/sumi-config/src/session_view.rs
  - user-std/appd/src/system.rs
---

# The /svc/web protocol

This is the W2 contract for `sumi_proto::web` under the [Kokoro web plan](../../superpowers/plans/2026-12-26-kokoro-web.md).
Open `""` on `/svc/web` (`PATH`) without `NODE`. The desktop can give this optional
service to sealed Kokoro. Its server is `webd`. These messages carry no handles.
The caller must obtain approval before `Ask`. The service receives no approval token.

## Order and header

The contract allows one `Ask` per connection. After a successful reply, send one
`Next` at a time until `End` or `Failed`. Closing the connection cancels the request.
A second accepted request is forbidden. Expect `INVALID` (−3) for another `Ask`,
for `Next` before acceptance or after completion, or for overlapping `Next` requests.
If the service returns `BUSY` (−107), wait before trying again. There are up to 16
connections (8 per user) and four workers (two per user). A cancelled worker counts
until it exits. The endpoints enforce order and total byte
count. The codec checks individual messages.

All integers are little-endian. The 16-byte header contains `txid: u32`, `ordinal: u32`,
`status: i32` and `flags: u32` in that order. The caller sets a nonzero transaction ID.
The reply copies that ID and ordinal. Flags are zero. Requests and successful replies
have status `OK` (0). An error status has no body.

| Ordinal | Request | Successful reply |
| --- | --- | --- |
| `0x1b00` (`ASK`) | `Ask` | Header only |
| `0x1b01` (`NEXT`) | `Next`, header only | `Part` |

A string starts with a `u16` byte count followed by that many UTF-8 bytes. There is no
terminator or padding. Unknown tags, malformed text, invalid lengths or values, short
messages, extra bytes, nonzero flags and the wrong ordinal fail decoding with `BAD_MESSAGE`.
Check the reply status before decoding a successful body.

## Ask

The body is a `u8` kind followed by one string. The maximum message length including
the header is 2,067 bytes (`ASK_MAX`).

| Kind | Field | Limits |
| --- | --- | --- |
| 1 | Reserved | Rejected |
| 2 `Page` | `address` | 1–2,048 bytes (`ADDRESS_MAX`), each in `0x21..=0x7e` |
| 3 `Lookup` | `words` | 1–256 bytes (`WORDS_MAX`) |

Search words must contain a character other than whitespace and have no control
characters. Spelling is preserved. `Lookup` sends a percent-encoded query to
`https://html.duckduckgo.com/html/?q=` and returns up to five titles, HTTPS links
and excerpts. It never follows a result. An explicit empty result gives `No results.`

`Page` requests public HTTPS text. A well-formed wire string can still fail.
Use a DNS name with at least two labels, no credentials, port 443 (default), no
fragment and no backslash. Each connection uses an IPv4 address from a lookup whose
answers all passed the public destination checks. Up to five redirects on the same
host may be followed. No cookies are sent. The input body limit is 16 MiB. Only
identity encoding is accepted. Supported types are `text/html`, `application/xhtml+xml`,
`text/plain`, `text/markdown`, `text/csv` and `application/json`. HTML is reduced to text.
The service can time out after 10 seconds connecting or waiting for data, 60 seconds
overall or 60 seconds after the answer became ready.

For example, the body for a search for `a b` is `03 03 00 61 20 62` in hexadecimal.

## Part

A `u8` tag selects the rest of the body. The maximum reply length including the header
is 32,787 bytes (`REPLY_MAX`).

| Tag | Payload | Meaning |
| --- | --- | --- |
| 1 `Text` | String of 1–32,768 bytes (`TEXT_MAX`) | Append the text in order and ask for the next part |
| 2 `End` | One byte, `cut` | 0 means no truncation reported, 1 means text or results were cut |
| 3 `Failed` | `Why` | The request failed. Discard any partial answer |

A search can set `cut` for more than five results or for a shortened title or excerpt.
The current reader retains up to 256 bytes of title and 640 of excerpt before adding
an ellipsis. Page extraction can also stop at a parsing limit. A zero flag refers to
the extracted text only. Scripts never run.

The concatenated text is limited to 262,144 bytes (`ANSWER_MAX`). Each part ends on a
UTF-8 character boundary. A successful answer can end without a text part.

## Why

The first byte is the reason. Only the rows with a payload have more bytes.

| Value | Meaning | Payload |
| --- | --- | --- |
| 1 `Offline` | No network connection | None |
| 2 `NoSuchHost` | The host could not be found | None |
| 3 `Inside` | The destination is inside the network or reserved | None |
| 4 `Address` | Invalid or disallowed URL | None |
| 5 `Elsewhere` | Redirect to another host | String with the limits of `address` |
| 6 `Certificate` | The certificate was refused | Nonblank printable ASCII string, at most 1,024 bytes |
| 7 `NoDate` | No date for certificate checks | None |
| 8 `Status` | HTTP response status | `u16`, 100–999 |
| 9 `NotText` | Unsupported content type | String of 1–64 bytes from `[a-z0-9.+/-]` |
| 10 `Charset` | Unsupported character set | String of 1–64 bytes from `[A-Za-z0-9._+-]` |
| 11 `Silent` | Request timed out | None |
| 12 `Broken` | The response could not be read | None |
| 13 | Reserved and rejected | None |
| 14 `Changed` | The search page lacks a recognized result or explicit empty result | None |

Request and reply strings may be private. Keep them out of logs. See the
[contributor checks](../../contributing/assistant/changing-the-protocol.md#web-messages).
