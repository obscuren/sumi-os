---
title: The /svc/web protocol
description: Request and reply layouts, limits, and failure codes for the web service.
audience: reference
subsystem: assistant
topic: web-service-protocol
status: current
verified_at: "ee52c4ff657887f1c1a7f9086a7f01fdf1297cbf"
order: 40
sources:
  - crates/sumi-proto/src/web.rs
  - crates/sumi-proto/src/web/tests.rs
  - crates/sumi-proto/src/header.rs
  - crates/sumi-proto/src/lib.rs
---

# The /svc/web protocol

`sumi_proto::web` defines the messages for `/svc/web` (`PATH`). This revision includes
the codec only. No service is bound to the path yet. These messages carry no handles.

## Order and header

The contract allows one `Ask` per connection. After a successful reply, send one
`Next` at a time until `End` or `Failed`. Closing the connection cancels the request.
The contract specifies `INVALID` for a second `Ask` on one connection. If the service
returns `BUSY`, wait before trying again. The endpoints enforce order and total byte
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
| 1 `Weather` | `place` | 1–256 bytes (`PLACE_MAX`), at most 64 Unicode scalar values |
| 2 `Page` | `address` | 1–2,048 bytes (`ADDRESS_MAX`), each in `0x21..=0x7e` |
| 3 `Lookup` | `words` | 1–256 bytes (`WORDS_MAX`) |

A place or search must contain a character other than whitespace and have no control
characters. Spelling is preserved. A well-formed address field still needs URL and
destination checks before use. Decoding the request confers no network permission.

For example, the body for a search for `a b` is `03 03 00 61 20 62` in hexadecimal.

## Part

A `u8` tag selects the rest of the body. The maximum reply length including the header
is 32,787 bytes (`REPLY_MAX`).

| Tag | Payload | Meaning |
| --- | --- | --- |
| 1 `Text` | String of 1–32,768 bytes (`TEXT_MAX`) | Append the text in order and ask for the next part |
| 2 `End` | One byte, `cut` | 0 means complete, 1 means more text was available |
| 3 `Failed` | `Why` | The request failed. Discard any partial answer |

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
| 13 `NoSuchPlace` | No matching place | None |
| 14 `Changed` | The provider's reply lacks the expected shape | None |

Request and reply strings may be private. Keep them out of logs. See the
[contributor checks](../../contributing/assistant/changing-the-protocol.md#web-messages).
