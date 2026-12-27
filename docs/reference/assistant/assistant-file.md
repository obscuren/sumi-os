---
title: ~/.config/sumi/assistant.toml
description: The per-user assistant name, which names are reserved, when Kokoro and ask read the setting and what reaches the model.
audience: reference
subsystem: assistant
topic: assistant-file
status: current
verified_at: "c2ff0f40394ac78debc22aae995473ac20c34f75"
order: 15
sources:
  - user-std/assistant-settings/
  - user-std/sumi-exchange/src/assistant.rs
  - user-std/sumi-bundle/src/catalogue.rs
  - user-std/appd/src/system.rs
  - user-std/appd/src/driver/desktop.rs
  - user-std/appd/src/guest.rs
  - user-std/kokoro/src/main.rs
  - user-std/kokoro/src/online.rs
  - user-std/kokoro/src/tests/online.rs
  - user-std/tools/src/bin/ask.rs
  - user-std/tools/src/ask.rs
  - user-std/tools/tests/ask_name.rs
  - frameworks/ai/src/itself.rs
  - frameworks/ai/src/code.rs
  - frameworks/ai/src/context.rs
  - frameworks/ai/tests/assistant_name.rs
  - xtask/src/sdk/shop/kokoro/name.rs
---

# ~/.config/sumi/assistant.toml

**The model receives the assistant name with every question.** A model
can run on another computer. See [Choose a name for the assistant](../../users/assistant/asking-a-model.md#choose-a-name-for-the-assistant).

## Format

The optional file is UTF-8 TOML, at most 1,024 bytes including comments
and line endings. Its only key is `name`, a string at the top level.

```toml
name = "Kiko"
```

The default is `Kokoro`. A replacement has 1 to 24 Unicode characters
after TOML decoding. Letters, decimal digits, ASCII spaces and the hyphen
`-` are allowed. Invisible characters and names made entirely of spaces
are excluded. The limit counts Unicode scalar values, including spaces.

`Sumi` and app names are reserved. Comparisons ignore surrounding spaces
and case. They cover `Kokoro`, `Suzuri`, and both the display name and
the folder name without `.app` of applications in `/applications` and
`~/applications`. For example, a `Shop.app` with the display name
`Print Shop` reserves both `Shop` and `Print Shop`. The desktop also
checks entries it has kept for running apps whose files have changed.

## When the setting takes effect

| Reader | When | Effect |
| --- | --- | --- |
| Desktop broker (`appd`) | At the start of the sealed assistant | Passes the checked name to the process. The panel and window keep it across **New conversation**. |
| [`ask`](ask-command.md) | Once per invocation that can ask a question, including `-c` | Uses the current name in the first message. `-l` and `--help` skip the file. |

Each reader uses its own view of the user's home. The setting must be a
regular file owned by the user. The reader does not follow links. It
allows up to 250 ms for the lookup and app checks. The reader silently keeps
the default if the file is absent, unreadable, oversized or malformed,
if it detects a change during the read or finds an unknown key, if the
app list is incomplete or ambiguous, or if the deadline expires. A home without an
applications folder can still be used if the reader verifies the home.

The name changes no app identity or permission. With a custom name,
[every web request needs approval](../../users/assistant/asking-a-model.md#ask-about-the-web).
The administrator's [`called` setting](models-file.md#what-the-model-is)
describes the model independently.
