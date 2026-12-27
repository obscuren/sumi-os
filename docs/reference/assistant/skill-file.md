---
title: SKILL.md for Kokoro
description: Folder and file names, byte limits, approval lifetime and model access for system and personal skills.
audience: reference
subsystem: assistant
topic: skill-file
status: current
verified_at: "c2ff0f40394ac78debc22aae995473ac20c34f75"
order: 16
sources:
  - user-std/kokoro/src/tests/panel/personal.rs
  - frameworks/ai/src/conversation.rs
  - frameworks/ai/src/input.rs
  - frameworks/ai/src/skills.rs
  - share/skills.txt
  - share/skills/
  - user-std/appd/src/system.rs
  - user-std/appd/src/driver/recipes.rs
  - user-std/appd/src/recipes.rs
  - user-std/sumi-exchange/src/recipes.rs
  - user-std/sumi-exchange/src/recipes/client.rs
  - user-std/kokoro/src/recipes.rs
  - user-std/kokoro/src/personal.rs
  - user-std/kokoro/src/state.rs
  - user-std/kokoro/src/steps.rs
  - user-std/kokoro/src/work.rs
  - user-std/kokoro/src/window.rs
  - user-std/kokoro/src/window/personal.rs
  - user-std/kokoro/src/view/skills.rs
  - user-std/kokoro/src/tests/skills.rs
---

# SKILL.md for Kokoro

A recipe gives the model instructions for tools it already has. It grants
no access to files, windows or the network. The desktop assistant uses
this format for the [skills design](../../superpowers/specs/2026-12-26-kokoro-tools-design.md#10-skills).
The [terminal command](ask-command.md) offers no tools.

| File | Who reads it | Initial state |
| --- | --- | --- |
| `/sys/share/skills/<name>/SKILL.md` | Kokoro reads the sealed catalogue at startup | On with a valid catalogue and a model that supports tools |
| `~/.config/sumi/skills/<name>/SKILL.md` | The session broker (`appd`) reads the signed-in user's file for the sealed assistant | Off until [review and approval](../../users/assistant/asking-a-model.md#use-a-personal-skill) |

## Syntax and limits

Use UTF-8 with LF line endings. The header has exactly four lines in
this order, followed by the instructions.

```text
---
name: test-note
description: Format a handover note.
---
Use a short heading.
```

| Part | Requirement |
| --- | --- |
| Folder name and `name` | Identical, 1–64 bytes. One or more lowercase ASCII letters or digits per word. Separate words with a single hyphen. |
| Header | Starts at byte zero. One space after each colon. Values are literal text. Quotes and backslashes have no special meaning. No extra fields. |
| `description` | A single nonempty line of at most 160 bytes, without surrounding whitespace or tabs. |
| Instructions | At most 8,192 bytes after the second `---` line, including any final newline. Must contain non-whitespace text. |
| Whole file | At most 8,448 bytes, including the header. |

Use ordinary visible text. The parser rejects a file if filtering
controls or hidden characters would change it. Tabs in the body and
LF are allowed. A file containing model control signs such as
`<tool_call>` is invalid. The personal parser also rejects function
and parameter signs such as `<function=skill>` and encoded tool signs
such as `\u{3c}tool_call>`. See the [sign checks](../../../frameworks/ai/src/conversation.rs)
and [file parser](../../../frameworks/ai/src/skills.rs).

## Personal folder lookup

The broker accepts up to 24 different, valid folder names in
`~/.config/sumi/skills`. An absent folder gives an empty list.
A non-directory entry, invalid name, duplicate, 25th entry or incomplete
scan makes the list unavailable. The broker checks ownership of the
home directory on every request. It checks ownership of the skills
directory when listing it and of each file when reading it.
Use regular files and directories.
The broker does not follow links. A file that fails validation stays
off. **Refresh** repeats discovery.

See [the private channel](../../internals/assistant/personal-skills.md#the-private-messages)
for the read and timeout behavior.

## Which text the model receives

The combined catalogue has room for 24 different names. A personal
recipe cannot replace a system recipe. If the system catalogue is
malformed, Kokoro discards that catalogue as a unit. The desktop
assistant can still use its other tools.

With tools enabled, each request includes the names and descriptions
of the enabled recipes. A successful `skill(name)` call returns the
source, name and instructions. The limit of two successful reads per
question includes both sources and all batches of calls. An unknown
name cannot cause a file lookup.

## Approval lifetime

A personal approval belongs to the running assistant and covers the
entire reviewed file, including its description and line endings.
**New conversation** keeps enabled skills. Logging out ends the
approval. A different user starts with every personal recipe off.

The assistant checks the file again before sending a request. Changed
or missing content invalidates approval. Even with the same folder
name, new text needs a fresh review. Turning a skill off cannot recall
anything the server has already received. A personal summary alone
makes [each web request require approval](../../users/assistant/asking-a-model.md#ask-about-the-web).
