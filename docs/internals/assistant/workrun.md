---
title: How Kokoro runs a pipeline over kept rows
description: Trace a calculation from a named set of orders to a new table, including launch authority, data limits and cancellation.
audience: internals
subsystem: assistant
topic: workrun
status: current
verified_at: "1a5a6b54c2eab709deeef0e94c734614f92fb128"
order: 30
sources:
  - user-std/workrun/
  - user-std/appd/src/system.rs
  - user-std/appd/src/guest.rs
  - user-std/appd/src/driver.rs
  - user-std/appd/src/driver/commands.rs
  - frameworks/ai/src/kept.rs
  - frameworks/ai/src/kept/work.rs
  - frameworks/ai/src/kept/work/
  - frameworks/ai/src/tools.rs
  - frameworks/ai/src/tools/tests.rs
  - user-std/kokoro/src/
  - user-std/llmfake/
  - user-std/sumi-posix/src/calls.rs
  - user-std/tools/src/bin/sort.rs
  - xtask/src/user.rs
  - xtask/src/sdk/shop/kokoro.rs
  - xtask/src/sdk/shop/kokoro/commands.rs
---

# How Kokoro runs a pipeline over kept rows

An order book has 5,000 orders. A model asks to add them up by customer and
sort the totals. How can we run its calculation without giving it a way to read
a file? How does Escape work if the calculation never prints anything?

This chapter assumes you know what a process and a pipe are. By the end you
can trace each handle across the launch, explain why a child cannot open the
person's files, and tell when Kokoro can use a result.

## A pipeline has two kinds of input

A pipe carries bytes. A process also receives authority through *handles*,
references that let it operate on particular objects. A namespace handle, for
example, can let a program open files by name. Even a program meant to work on
a stream may know how to open a file named in an argument. Quoting that argument
correctly still leaves the program free to try.

Sumi chooses the programs and gives each a narrow set of handles. The runner
needs to open the programs and connect the pipes. Each program needs only its
streams, plus a library source for a dynamically linked executable. The
desktop owns a *job*, which groups the runner and programs so they can be
limited and stopped together. This split keeps Kokoro's own job at one process.

## Follow two orders

Suppose the first two rows have order numbers 41 and 42, customer West Print
and amounts of 1250 and 900 cents. `find` has already kept the rows in
Kokoro's `Kept`. The model knows the set's name and the order of its columns.
It asks `work` for the following pipeline and two titles, Customer and Total.

```text
awk -F'\t' '{s[$2]+=$3} END {for (c in s) printf "%s\t%.2f\n", c, s[c]}' | sort -t '\t' -k 2 -n -r
```

`KeptRows::lines` writes `41\tWest Print\t12.50\n42\tWest Print\t9.00\n`
where `\t` stands for a single tab and `\n` a single line feed. These two
lines take 39 bytes. There is no header. The amounts use the declared scale
and omit the currency. A tab, carriage return or line feed inside a cell
becomes a space. Two names can therefore become equal. The calculation
receives this representation even if the person saw different spacing.

```mermaid
sequenceDiagram
    participant K as Kokoro
    participant D as appd
    participant R as workrun
    participant A as awk
    participant S as sort
    K->>D: SW01 and a fresh channel end
    K->>R: Line and read-only input on the private channel
    D->>R: Launch with the other end and a job handle
    R->>A: Start with streams and system libraries
    R->>S: Start with streams
    R->>A: Order rows
    A->>R: Totals by customer
    R->>S: Forward a block at a time
    S->>R: Largest total first
    R->>K: Status and read-only output
    R-->>D: Process exits
```

**Figure 1. One calculation with two stages.** A channel can queue the input
before the runner starts. The desktop passes the channel end on to the runner.
The data messages go directly between Kokoro and the runner.

1. `client::execute` runs on Kokoro's background thread. It transfers one
   end of a new channel on `commands`. Only the sealed Kokoro gets that
   launch channel. `Channel::offer` checks the instance, its readiness,
   the caller's stamp, the request and the transferred object. A second
   pipeline cannot start while the first runner is active.
2. `launch` in [the desktop driver](../../../user-std/appd/src/driver/commands.rs)
   starts `/boot/bin/workrun` as the user. It derives a view of `/bin` and
   `/sys`, leaves out the session and passes a job handle with `SPAWN` and
   `TRANSFER`. The desktop keeps the handle that can end the job. See D7j in
   [the invariants](../../invariants.md).
3. [The parser](../../../user-std/workrun/src/line.rs) reads the entire line
   before any stage starts. Quotes and backslashes protect literal characters.
   An unquoted pipe separates stages. There is no shell to expand variables
   or perform redirection. Only `awk`, `cut`, `grep`, `head`, `sort`, `tail`,
   `tr`, `uniq` and `wc` are program names. A path in place of a name fails.
4. [The runner](../../../user-std/workrun/src/guest.rs) opens executable
   slices from `/bin`. Each stage gets `fd:0`, `fd:1` and `fd:2`. Only
   `awk` gets `sys` for the secure loader. The marked C runtime also uses
   that handle for reads under `/sys` and `/bin` on the read-only system
   image. See [the path rules](../../../user-std/sumi-posix/src/calls.rs).
   No child gets a namespace, a
   session, a network service, the job or the launch channel. Its environment
   is `LC_ALL=C`. Arguments go into startup data. Passing no command line to
   `spawn` keeps arguments out of process listings.
5. The second field is the whole name, including the space. With these two
   orders alone, `awk` writes `West Print\t21.50\n`. Sorting on field two
   with a tab separator lets the name contain spaces. A name with embedded
   tabs has already lost that distinction during conversion.

## The private messages

The [wire definitions](../../../user-std/workrun/src/wire.rs) belong to
Kokoro and the runner in the same image. They have no public service path.
One channel message contains one frame. Integers wider than one byte are
little-endian. A final string occupies the remaining bytes, in UTF-8.
The largest frame is 4,104 bytes.

| Message | Bytes in order | Transferred handles |
| --- | --- | --- |
| Start, to the desktop | Four ASCII bytes `SW01` | One channel end |
| `Job`, to the runner | Input size as `u64` from 1 through 1,048,576, then the line in 1 through 4,096 bytes | One memory object |
| `Said::Out` | Tag 0, cut flag 0 or 1, output size as `u64` from 0 through 1,048,576 | One memory object even for zero bytes |
| `Said::Wrong` | Tag 1, one-based stage 1 through 8 and nonzero exit status, one byte each, then up to 1,024 bytes of diagnostic | None |
| `Said::Refused` | Tag 2, then up to 1,024 bytes explaining the refusal | None |

`channel::object` fills a memory object and duplicates it with just `READ`
and `TRANSFER`. The sender drops the writable handle. `channel::read`
checks the kind, exact rights and length bound before reading. An empty
reply has a one-byte allocation and zero bytes of content. An invalid
message, missing handle or failed launch can end the call without a reply.
Kokoro cannot infer success from the channel closing.

## Who keeps a blocked pipeline moving?

A pipe has limited space. A runner that writes all input before reading
output could wait forever for a child that has filled its output pipe.
A child can also block on diagnostics even when its regular output is empty.

`pipeline` uses a port, a queue of events from several handles. One thread
registers the caller, the two outside ends of the pipeline, and each child's
process and diagnostic stream. Each stream event does one read of up to
16 KiB or one write of as much input as the pipe can accept. If there is
more to do, the runner registers again. A closed writer may still have bytes in
the pipe. The reader drains them before it drops the handle. Diagnostics
continue to drain after the first 1,024 bytes per stage have been collected.

```mermaid
flowchart TD
    Start[Read and parse one job] -->|valid| Run[Launch and watch streams]
    Start -->|bad line| Refuse[Reply with refusal]
    Run -->|data or exit| Run
    Run -->|all exits and streams drained| Check[Check stage status in order]
    Run -->|output over 1 MiB| Cut[Drop children and reply cut]
    Run -->|caller closed| Stop[Drop children without a reply]
    Check -->|failed| Wrong[Reply with stage and diagnostic]
    Check -->|succeeded| Out[Send complete output]
```

**Figure 2. One runner's lifetime.** Each terminal box ends this runner.
A launch error also drops any children that already started. The desktop
ends the job when the runner exits or the assistant goes away.

`Output::finish` reports the first failing stage in pipeline order. It
accepts status 1 from `grep` for no matches. Sumi's Rust tools reserve
141 for a broken pipe. The runner accepts that status before the last
stage only for those tools.

An `awk` program can choose its own exit code. It can also report a broken
pipe as a fatal write error. For each intermediate `awk`, the runner sits
between two pipes with one 16 KiB buffer. It waits for more bytes from
`awk` only when the previous block has gone to the next program. If a
write to that program encounters a closed reader, the runner stops the
writer before releasing its read end. It accepts a management kill it
requested for this reason. If the program had already exited, its own
status still counts. So `head -n 1` can stop after its first line while
an explicit `exit 141` from `awk` fails the calculation. At most seven
such buffers add 112 KiB plus the extra pipes.

If adding a block to the final result would exceed
1 MiB, the runner discards the whole result and reports a cut. Silent
programs need a different way out. While waiting, Kokoro checks for a stop
at intervals of 16 ms. Dropping its end wakes the runner even when none
of the streams can make progress. This interval bounds the requested wait
between polls. Scheduling and cleanup also take time. The panel's five-minute
budget for a question includes calculation time and excludes time spent
waiting for a person's decision. At expiry Kokoro stops the active command.
A model can still finish a reply with several calls. Before preparing any
more rows, Kokoro checks `Looking::time_is_up` and refuses each later command
in that question. Each call gets a result so the model can answer.

The job allows nine processes, twelve threads, 4,096 frames and 8 MiB of
kernel memory. Eight stages plus the runner use all nine process slots.
At that width the diagnostic payloads together take at most 8 KiB. These
are limits and derived sizes. They say nothing about how long an `awk`
program will compute, and a calculation may run out of memory within them.

## When the result becomes a table

`Kept::worked` checks the cut flag and byte count before parsing. It checks
the width against the 1 to 16 supplied titles and scans all fields before
packing rows. A column of plain decimals can use a common scale of at most
six fractional digits if the scaled values fit in signed 64 bits. Other
columns stay text. A calculated number has no inferred currency. The model can also supply
constants through the command. A link to the source window tells us which
rows went in, without proving that the calculation used them correctly. The
second pass packs the result one row at a time. Both passes are linear in
the output size. The limits include 20,000 rows, 100,000 cells and the
1 MiB allowance for kept data. A bad width or oversized cell rejects the
result before an older set can be evicted. Empty output creates no set.

Kokoro ties a new set to the same window as the input. Removing that
window from the next question also removes its derived rows. Command
output and diagnostics are private and quoted for the model. In particular,
a command cannot renew a previous [web approval](webd.md). These are
parts of [AI6](../../invariants.md#19-models-assistant-round-1).

With all 5,000 orders, the [guest check](../../engineering/assistant/model-checks.md)
expects six customers and `West Print` first at `315058.50`. This checks
both the field boundary and numeric ordering. An offer to write those
rows says they were worked on by a command. The person still reviews the
offer and confirms the file in Sumi's own box. To change the launch or
wire format, follow [the contributor guide](../../contributing/assistant/changing-the-protocol.md).
