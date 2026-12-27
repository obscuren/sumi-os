# Kokoro, Kami and the Sumi frameworks

**Integrated phase plan · 27 December 2026 · Proposed order for review**

A person should be able to ask which orders need attention, see exactly which
rows the answer refers to, and approve a change to those rows. Carry the
same interaction into Files and then Edit. **Kami supplies the meaning
of what is on screen.** Kokoro needs no screenshot, image recognition or
guess at where to click. The app must work normally with no assistant.

This plan joins the [assistant rounds](../specs/2026-12-23-assistant-design.md),
[Kami steps](../specs/2026-12-23-kami-elements-design.md),
[tools](../specs/2026-12-26-kokoro-tools-design.md) and
[framework adoption](../specs/2026-12-20-sumi-frameworks-design.md).
Use the linked task plans for details. Keep their identifiers. Some status
lines predate the code and some tasks were split. The baseline below is the
code at `4c46af8597d52ff25c2b6bd7838562b94c9488e0`. The proposals below do
not grant permissions or settle the open design decisions.

## What to build next

| Order | What the person can do | What can progress together |
| --- | --- | --- |
| [1. Establish the baseline](#1-establish-the-baseline) | Ask about a selection or an order out of sight and inspect what went to the model. | Check Kami descriptions, the model trial and ownership of work in progress. |
| [2. Skills](#2-skills) | See which recipes help, where each came from and which are enabled. | S1 then S2 are next for Kokoro. Kami can start the element work in 3. App manager can resume saving back in 4. |
| [3. Point at the answer](#3-point-at-the-answer) | Match a number in an answer to a live row, or ask from that row. | Finish the Kami elements before handing Kami to Files. Join the model and panel work after the overlapping skills changes. |
| [4. Prepare real apps](#4-prepare-real-apps) | Browse in Files, inspect a selection and open a document. | Saving back and the controls for Files have different starting points. Browsing can precede changes. |
| [5. Approve an action](#5-approve-an-action) | Preview a change in Print Shop, refuse it or apply it once and undo it. | Share command handling and undo with Files. Test the broker separately from the model. |
| [6. Use Files and Edit](#6-use-files-and-edit) | Distinguish sorting Pictures from moving files. Verify and undo the move. Carry the pattern into Edit. | Finish ordinary Files operations while Print Shop proves approval. Join them for K8 and K9. |
| [Framework adoption](#framework-adoption) | Build against a coherent Sumi library and test the same scene in a window and in Kami. | Separate pilot and SDK work. Do not schedule a framework migration ahead of the pilot. |

The order preserves the owner's Kokoro sequence through skills. Pointing can
land as its pieces become ready. The later cross-app work describes the rest
of the phase. The entire phase remains open after skills.

## Where the information goes

| Step | Responsibility | Boundary to test |
| --- | --- | --- |
| App → Kami | The same controls that draw the app describe roles, labels, states, selection, rows and supported commands. Custom controls supply equivalent meaning. | Compare what people can see and operate with the description. Never substitute pixels for absent semantics. |
| Kami → `appd` | `sumi-ui` produces the description. Kami answers on demand over `sumi-exchange`. The session broker validates the reply and checks the reader with `windowd`. | Keep the app instance, desktop, window generation and revision distinct. A title alone cannot identify a window. |
| Kokoro → `sumi-ai` → `llmd` | Kokoro controls the question and its tools. The private library builds bounded text, quotes outside data and interprets replies. The service carries model requests. | No direct network in Kokoro, no desktop read right in `llmd`, no tools for terminal `ask`. The library grants no rights and has no Kami dependency. |
| Answer → Kokoro → Kami, proposed | Resolve references issued for this question. Display numbers in the answer and request matching frames through the broker. The target's own Kami locates and draws them. | A reference can point. It cannot authorize a command. An app could draw a misleading frame. |
| Proposal → app → person → app, proposed | Prepare a typed offer, show the target and effect, validate approval and report the app's actual result. | Keep the authority to read, to point and to act separate. A model's sentence can never report a successful change on Sumi's behalf. |

Keep [the desktop and model invariants](../../invariants.md) in view,
especially D7h, D7j, D7m, D7u, D7x and AI1–AI7. The
[original vision](../specs/2026-12-16-sumi-local-intelligence-vision.md)
also discusses local inference and optional visual input. The approved
assistant design excludes both here. Screenshots in guest checks are
evidence for people reviewing the UI.

## 1. Establish the baseline

**Already present at the baseline**

R numbers identify assistant rounds. K numbers identify Kokoro tools.
F numbers refer to tasks in the Files plan. S1 and S2 cover skills.

| Stream | Evidence and limits |
| --- | --- |
| [R1 connection](2026-12-23-assistant-round1-connection.md) | `frameworks/ai` is the sole member of the frameworks workspace. `sumi-ai` serves Kokoro and `ask` with model listing, streaming, cancellation, conversation state and a fake for tests. Keep `ask -c` scoped to its terminal. |
| [R2 seeing](2026-12-23-assistant-round2-elements.md) and Kami steps 1–2 | [Describing a window](../../developers/kami/describing-your-window.md) and [reading it](../../internals/desktop/reading-a-window.md) work. Print Shop exercises tables, fields, a custom drawing and descriptions. Suzuri shares the folder and only selected output in view. |
| [R3 interface](2026-12-25-assistant-round3-interface.md) and Kami step 3, partial | The panel, dragging, window mode, labels, history and launcher exist (`b5f11071`, `572a03fa`, `c084fa9c`). Inspect the actual steps with **Show**. The unsupported-number warning is separate from the numbered references still to build. |
| [K1–K4](2026-12-26-kokoro-tools-first.md) | `windows` and `look` (`53101706`, `9efd6d44`), table search and totals with `find` (`6c585233`), kept results and a new CSV with `save` (`72c06d98`). Retain the preview, both confirmations and refusal to overwrite. |
| [K6/K7 and time](2026-12-26-kokoro-web.md) | `ee52c4ff` and `0cc3b224` provide question time and general `WebSearch` and `WebFetch` through optional `webd`. A forecast is an example. No weather service is needed. |
| [C1 calculations](2026-12-26-kokoro-commands.md) | `4c46af85` runs restricted `work` pipelines over kept rows in a separate job. No personal files, network or general shell. The C runtime for `awk` can read the sealed system image. See [the runner](../../internals/assistant/workrun.md). |
| [R4 actions](2026-12-25-assistant-round4-actions.md) and [Files](2026-12-25-files-app.md), partial | Outside text is separated from instructions. The Files and icon libraries cover F1–5, including watching a folder, copy, move, Trash and undo (`8b0fbac6` through `8b4bc3f1`). The graphical Files app and an assistant command path are still missing. |

**Before changing prompts, descriptions or messages**

- [ ] Reproduce the [model checks](../../engineering/assistant/model-checks.md)
  and [element checks](../../engineering/kami/element-checks.md) relevant to
  the change. Locate or reconstruct R2 Task 27's twenty questions from its
  published categories before testing. Keep separate scores for scripted
  correctness, model answers, and what the app actually did.
- [ ] With tools enabled, check the first request has no window data. Test
  removing windows before Enter, stopping an in-flight turn and changing
  focus, desktop, lock state and session. A covered window on this desktop
  can be read. Minimized windows and windows on other desktops can supply
  names only. Check the existing preview path for models without tools too.
- [ ] Compare the visible controls and selection to the emitted roles,
  states, units, keys, privacy flags and truncation. Exercise password and
  private fields, hostile titles, duplicate labels, a virtual table of 5,000
  rows and a drawing. Secrets displayed as ordinary text can still be sent.
  See [what is shared](../../users/assistant/asking-a-model.md).
- [ ] Test `look` with 20 visible and 64 selected rows at the limits. Use
  `find` for the largest order out of sight, returning at most 50 rows or
  groups. Check partial results, missing units and stale data. Searching
  must leave sort, selection and scroll position unchanged.
- [ ] Keep the first web approval for later calls, including a URL invented
  by the model, until web access is switched off or private data is read.
  From the first private read, even a window title, ask on **every** web
  request until **New conversation**. Check refusal, absence of `webd`,
  the offline launcher and operation without `llmd`.
- [ ] Carry forward the C1 trial where the CSV was correct and the model
  misstated order counts. Check the explanation against the rows as well
  as checking the file. Track back-to-back job refusals under load,
  documentation of invalid UTF-8 output and the C loader's actual access
  separately from adding tools.

## 2. Skills

A skill is a recipe for existing tools. It has no authority of its own.
Use [tools §§2, 3 and 9–12](../specs/2026-12-26-kokoro-tools-design.md).
The split below is proposed. Keep the tool list stable for a conversation.

- [ ] **S1, system recipes.** Load reviewed `SKILL.md` folders from
  `/sys/share/skills/`. Offer a bounded catalogue and `skill(name)`.
  Show source, enabled state and use in Kokoro. Check missing, duplicate,
  malformed and oversized entries, a 160-byte summary, 8 KiB text, up to 24
  names and two skills per question. An unavailable tool stays unavailable.
  Keep the existing step, time, cancellation and disclosure limits.
- [ ] **S1 trial.** Compare identical synthetic questions and seeds with and
  without `totals-from-a-list` and `tidy-a-folder`. Record correctness,
  needless reads, calls, refusals and time. Keep only recipes that help.
  Until Files actions exist, a recipe can clarify intent or describe steps.
  It must never claim a file moved. Repeat the folder trial after K8/K9.
- [ ] **S2, personal recipes and name.** Have `appd` read
  `~/.config/sumi/skills/`. Show the exact text before **Turn on**.
  Changed text turns off. Test replacement between review and use, removal,
  revocation and isolation between users. Show the source and on/off state
  in **Skills**. Validate the name from `~/.config/sumi/assistant.toml`
  against the 1–24 character rule, letters, digits, spaces and hyphens.
  Exclude Sumi and app names. Check the default and consistent wording
  in Kokoro and `ask`.
- [ ] **App recipes, separate part of S2.** Reconcile §10's catalogue with
  §2's ban on app words in trusted instructions before adding the bundle
  reader. Proposed approach — use system-generated identifiers and quote
  app text as outside data, only for a window included in this question.
  Test a hostile summary, a closed window, and a recipe asking to save,
  act or go online. No recipe can bypass a refusal or a required press.

**Separate decision for commands with file access.** Write out a proposal
for the owner before implementation. Show exactly what would run, which
files it could access, what could change and how to cancel. Require **Run**
before any such access. C1 stays restricted to kept rows. This extension
does not block skills. **K5 workbook export is deferred.** The customer
totals example uses CSV.

## 3. Point at the answer

Use [R3 Tasks 4, 9a, 9b, 10a, 11, 14 and 15](2026-12-25-assistant-round3-interface.md)
and [mockup 23](../specs/2026-12-06-desktop-mockups/23-kokoro-points.html)
as the visual target. The mockup is scripted. Today's `sumi-ai` already
has `Target`, `Reply.marks` and `What::Mark`. In the tool path
[`seen.rs`](../../../frameworks/ai/src/seen.rs) names tables and
[`found.rs`](../../../frameworks/ai/src/found.rs) formats results.
[`steps.rs`](../../../user-std/kokoro/src/steps.rs) reduces the reply to
plain text in `as_text`. Painting numbers alone would leave Kokoro unable
to identify the actual row returned by a search.

- [ ] **Identity first.** Trace a visible row, an offscreen result and a
  duplicate customer name from app to model and back. Specify how `look`
  and `find` preserve a durable row key and which result types can carry
  one. Bind the short name to this question, window instance, element and
  key. Issue it only for information actually included. Reject invented,
  clipped, previous-turn and ambiguous names. Use plain text for totals,
  grouped rows and transformed data without a unique live target.
- [ ] **Shared messages and drawing, R4 Task 0 then R3 9a.** Reconcile
  any unfinished patches with the current tree. Check the proposed
  exchange tags 53–58 and 59–69, the search tags already at 70–74,
  press purposes and compatibility before changing a shared format.
  Leave the proposed screen-reader record 128 out of this overlay.
  Draw a red frame and readable number without covering letters, moving
  layout, changing data or changing the command revision. Keep a maximum
  of 64 marks per window. Test sorting, virtual scrolling and key reuse.
- [ ] **Text and broker, R3 9b and 10a after 9a.** Kami handles wrapping,
  copy without the numbers, hover, keyboard focus and Enter. Reproduce
  the earlier prototype failures with repeated numbers, a growing glyph,
  a number on an empty final line and arrow navigation past a number-only
  line. Retest the integrated version even if a prototype passed. Only the
  sealed Kokoro that read this window may request pointing through
  `appd`. Check the same generation, a live key and the unlocked session.
  Keep the R3 exception for highlighting after focus moves separate from
  the foreground check for a fresh read. Deny private targets and copied
  apps. A non-participating window must leave a usable plain answer.
- [ ] **Join the two ends, R3 11.** Keep rich spans and target bindings
  in the selected turn. Number in answer order and reuse a number for
  repeated references. Hover or focus highlights. Click or Enter brings
  the window forward and scrolls to the target without editing, selecting
  or executing it. A reorder keeps a mark on the same row. Deletion or
  replacement removes it. Clear marks on answer change, close, lock or
  loss of the reader. Revalidate before restoring a prior answer.
- [ ] **Ask from the app, R3 14.** With the launcher already present, add
  **Ask Kokoro** to eligible context menus. Require fresh proof of input.
  Pass the identity only. Reread through the normal route, preserve typed
  words and do not send a question. Hide the item on private fields and
  when Kokoro is unavailable. Test keyboard and mouse separately.
- [ ] **Demonstrate and close R3.** In Print Shop ask for two orders.
  Match both numbers in the answer and table, sort, scroll, delete one,
  switch answers, then try invented and old names. Repeat in panel and
  window mode with a scripted model. Check the three panel heights and
  ten open/close cycles with the original window positions restored.
  Locate the historical 89-question trial and compare results with the
  original inputs and scoring. If inputs are missing, document the gap
  and agree on a replacement before claiming parity. Inspect ten marked
  answers and investigate any compliance with hostile instructions.
  Repeat R2's fixed twenty questions by hand for R3 15. Require at least
  18 correct, counting a wrong mark as a wrong answer. Show the result
  and pictures for owner review.

## 4. Prepare real apps

Use the [Files design](../specs/2026-12-23-files-app-design.md) as a draft
and the [Files task plan](2026-12-25-files-app.md) for F numbers. Its order
table calls the first release independent. R4 explicitly puts shared undo
before F16a. **Split browsing from changing files** to respect both the
shared code and the useful early release.

- [ ] **App manager, saving back.** Start from [open, tell and security](2026-12-23-open-tell-security.md)
  and [saving back](2026-12-23-open-save-back.md). Check the existing Kura
  replacement and protocol (Tasks 1–2), reconcile unfinished service, SDK,
  broker and guest changes with their owners, then finish Tasks 3–7
  including Edit. Verify refused, stale, interrupted and durable saves with
  `editor-check` and `applications-check`. Record the integrated revision
  before F14 and R4 2. Saving to an opened document is separate from
  Kokoro's new CSV offer.
- [ ] **Kami step 5, F6–12b.** After R3 9b, give one owner the shared controls
  in sequence. Cover double and secondary clicks, shortcuts, clipboard,
  completion, dialogs, icons, toolbar, disabled controls, concurrent jobs,
  menus and scrolling. Demonstrate each in Print Shop first. Compare
  keyboard, pointer, rendered state and descriptions. The Files release can proceed
  without F12b's scroll strip or F13's titles.
- [ ] **F15, F14a, F18 and F17.** Build browsing when F1, 2, 5, 6, 7a, 7c,
  9, 10 and 12a are ready. Budget five jobs after F10. Seal Files and add
  it to the image after both browsing and budgeting. Deny a copied bundle
  the same rights. Open in Edit after dialogs and sealing. Verify a selected
  path, changed folder, inaccessible folder and live updates through Kami.
  Reading the selection must never open the file. F17a **Open with**
  waits for App manager's list-only request.
- [ ] **F14, safe changes.** After saving back, implement atomic rename
  without replacement and identity-checked removal on both file services.
  The Sumi backend's `rename_new` still reports `NotPossible` at baseline.
  Exercise replacement races, full disk and refusals before F16a.

## 5. Approve an action

[Round 4](2026-12-25-assistant-round4-actions.md) supplies the task numbers.
Kami step 4 owns the command path and undo. Print Shop is the first working
example. The command should behave the same by menu, key and approved
request, subject to the caller's own permissions.

**Decisions before exposing `act`**

| Difference between plans | Proposed resolution to review |
| --- | --- |
| R4 Task 10 expects a final `Do:` line. The tools design uses a typed call and treats calls written as prose as errors. | Use the typed call and one strict validator in `sumi-ai`. Keep prose inert. Update the trial and the older plan together. |
| R4 requires a press for every command. Tools §2 allows automatic display-only commands. | Resolve the display-only case with the owner before enabling K8. Keep view sorting distinct from moving anything. Changes always require approval. |
| R4 questions Q1 and Q3 concern reversible Trash and per-app consent. | Confirm whether the ordinary slip suffices for Trash and whether an additional per-app switch is needed. Retain the trusted second question for permanent deletion, emptying Trash and sending out. No blanket approval. |

- [ ] **R4 1, 2, 4a, 5 and 6a.** Recheck outside-text handling with
  current prompts. After saving back, agree manifest declarations and
  `Caller::Assistant` with App manager. After R3 9b and F6–12, build one
  Kami command handler for menus, shortcuts, `tell` and approved actions.
  Add one undo history, then prove it on two Print Shop orders. Commands
  that the app has not explicitly enabled stay unavailable to Kokoro.
- [ ] **R4 3, 4b, 7, 8 and 9.** Define the offer after 0, 2 and R3 9a.
  Build prepare and perform after 4a and 5. Bind the preview to the actual
  target, argument, selection, effect and undo status. Keep model-supplied
  argument text away from the destination app until the press. A stricter
  effect discovered then requires a second offer before anything runs.
  Require fresh `windowd` proof, trusted `dispd` review where needed and `appd`
  checks after R3 10a. Verify the late-input rule D7x and the locked
  desktop memory budget against R4's 1,970-page stop threshold on x86.
  Recheck the approved offer immediately before performing it. Reject
  changed targets, replay, expiry, lock and refusal.
- [ ] **R4 7b, 10–13.** Connect the proof, validation after R3 11, Kami's
  approval slip and Kokoro. Preview one offer. Exercise **Don't**, a
  single successful press, undo from the result and Ctrl+Z in the app.
  Show actual completion or failure. Check hidden instructions in windows
  and web pages, forged approvals, a missing service and a changed
  selection. Run R4 13's model trial separately. Require no proposals
  caused by hostile content, at least 17 of 18 correct abstentions and
  at least 27 of 30 correct actions under its double penalty for wrong
  targets. Preserve the 89-question baseline. If the trial fails, report
  the score and keep actions unavailable.
- [ ] **R4 15 and 6b.** After saving back and 4a the actions team extends
  `tell` for long jobs with App manager review. Distinguish silence from
  work acknowledged within eight seconds and stopping the wait from
  stopping a job. Keep `tell` a user caller. After 13 show old and new
  values side by side before the change, without changing the revision.

## 6. Use Files and Edit

- [ ] **Finish ordinary Files.** Once F3, 4, 8, 11, 14 and 15, the sealed
  app and R4 5 are ready, implement F16a folder creation, rename, Trash
  and undo. Then F16b adds clipboard operations using F7b. Run F19
  against disk contents as well as the UI. Include collisions, full disk,
  interruption, cross-service moves, denied access and a 10,000-entry
  folder below 22 MiB. If the release measurement for 2,000 files exceeds
  one second, insert F20 before F19.
- [ ] **R4 14, K8 and K9.** Join R4 13 and 15 with F16a, 16b and 18.
  For “sort these files”, ask which folder and whether the person wants
  a sorted view or files moved. K8 shows Pictures alphabetically. Check
  that the disk is unchanged. For K9 the app prepares the exact move,
  destinations and undo information. Test a name collision, changed
  identity, refusal, cancellation partway, a job over eight seconds and
  undo of the completed part. Check permanent deletion in isolation with
  cancel and confirm. Run the ten additional model questions with hostile
  filenames. Recheck the folder recipe.
- [ ] **Close R4 and extend R5.** Complete R4 4c for multi-window commands
  before F23, then account for all R4 work in Task 16. After Files proves
  the controls and permissions, migrate Edit's UI and commands. Verify
  selected text, private fields, stale edits, preview and undo. Preserve
  the earlier save-back integration. Use the same acceptance tests in
  each subsequent app. Never give an app a model dependency just to make
  it understandable.

Keep F21–29 in the Files plan for later usability, more windows, larger
jobs, drag and drop, properties and desktop work. Track the bar's own
description, terminal conversation handoff, Settings, a future screen
reader and broader app adoption separately. A terminal selection does
not authorize sharing the last command or the rest of the buffer.

## Framework adoption

[Frameworks §6](../specs/2026-12-20-sumi-frameworks-design.md) sets the
order. Maintain today's Kami, `sumi-ui` and `sumi-exchange` in
`user-std/` throughout the steps above. Keeping controls self-describing
is required now. Moving packages is a separate choice.

- [ ] **Private framework first.** Keep `sumi-ai` independent of Kami as
  it gains skills, references and validation of proposed actions. Check
  both `ask` and Kokoro against one set of context, cancellation and
  quoting tests. Review new dependencies and the separate workspace
  locks. Use the [framework guide](../../developers/frameworks/README.md)
  before offering a public API.
- [ ] **Asobi second, proposed first public pilot.** Follow the
  [Asobi design](../specs/2026-12-20-asobi-design.md) and
  [The Lantern](2026-12-20-asobi-pilot.md). P1 probes dependencies and
  targets in the existing workspace. P2 isolates scene worlds. P3 tests
  pixels in memory. P4 presents a standalone window. P5 adds animation
  and resources. P6 completes the small game. P7 exercises the same
  scene through the optional Kami adapter with one event loop. P8
  qualifies examples, documentation, builds and adoption. Schedule P7
  with Kami's owner. GPU acceleration and a larger showcase can wait.
- [ ] **Audit before moving libraries.** After the pilot, inventory users,
  ownership of shared types, dependencies and independent uses for Core
  and Foundation, Application, Window, Graphics, UI and Exchange. Keep
  Window usable alone. Review `sumi-gfx` and `sumi-glyphs` together
  and resolve the existing `crates/sumi-graphics` name first. Record a
  decision per candidate, baseline its consumers and migrate incrementally
  only where justified.
- [ ] **Tooling and SDK.** The planned `cargo xtask frameworks` starts
  with discovery, scaffolding, listing, inspection and checks. Add layer,
  graph and exception validation for migration. Later verify generated
  documentation, packaging and compatibility with a clean external
  consumer. Apply the design by review until each check actually exists.

## Checks for every new control

Apply the [Kami rules](../specs/2026-12-23-kami-elements-design.md#2-rules-for-new-parts)
and [framework contracts](../specs/2026-12-20-sumi-frameworks-design.md#4-runtime-contracts)
to controls in Kokoro, Files and the other apps. Keep reusable behavior
in Kami. Supply app-specific items and commands from the app. A control
must still work when Kokoro is unavailable.

1. Compare the rendered states with the owning design and mockup. Use
   theme colours, spacing and type. For Files, use the desktop design
   §8.13 and the relevant parts of mockups
   [14](../specs/2026-12-06-desktop-mockups/14-files.html),
   [15](../specs/2026-12-06-desktop-mockups/15-files-shell.html),
   [16](../specs/2026-12-06-desktop-mockups/16-files-versions.html) and
   [17](../specs/2026-12-06-desktop-mockups/17-files-two-panes.html).
   Check the shared context menu against 17. Follow the Files release
   scope when a mockup also shows a later feature.
2. Exercise each shared element in Print Shop and document a public API
   example. Test keyboard and pointer paths separately. Compare the
   rendered result with the Kami description at each step. Fail the
   test for a missing control, incorrect role, label, value, focus,
   selection, availability or advertised operation. Cover custom drawings
   through the same description interface.
3. Use the description alone to find each public control and navigate
   to eligible targets through Kokoro. Check that the right item stays
   identified after scrolling or sorting, and that removing or replacing
   it invalidates a stale reference. Keep private values hidden and
   disabled operations unavailable. A mark grants no permission to act.
   Record the live Kokoro check separately from the framework test.

## How to verify and hand off each milestone

1. Recheck the branch, base, unmerged work, current design and task list.
   Assign one owner at a time to Kami runtime, broker changes, shared
   messages, dependency locks and the guest image or runner. In particular
   serialize R3 14 with R4 3, 7 and 9. Keep R4 9 separate from Files
   F13, 14a, 17, 17a and 18. Do not edit another stream's in-flight work.
2. Record a failing regression or baseline. Use focused tests for the
   changed crates, for example `cargo test --manifest-path frameworks/Cargo.toml -p sumi-ai`
   or `cargo test --manifest-path user-std/Cargo.toml -p kami --lib`.
   Follow the owning plan's cross-build and guest requirements on
   `x86_64` and `aarch64` with isolated accounts and disposable disks.
   For UI changes run `elements-check` and `kokoro-check` as applicable.
   Check mouse and keyboard separately at 1280×800 and 1920×1200.
   Record frame time, memory, scroll and keystroke costs before and after.
3. Automate with scripted models. Run agreed real-model trials separately
   with synthetic data after changing the words or tools the model sees.
   Retain the model, settings, inputs, expected outcome and score without
   logging private text. Keep a failure visible even if a retry succeeds.
4. Update affected guides, examples, pictures, protocols and invariants.
   Follow the [repository workflow](../../../AGENTS.md) and
   [documentation checks](../../AGENTS.md). Record the base, candidate,
   independent verification and reviews. Use Full review for every change
   landing on main. Check and build docs again at the committed revision.
   Record the integrated commit and any missing evidence against the
   corresponding task before marking it complete.

**Phase demonstration.** Start from the app, ask about two actual items,
follow both references, refuse a proposal, then approve a fresh one and
undo it. Repeat with a replaced row and a locked session. Show that the
old request does nothing. Repeat the relevant steps in Files and Edit.
Keep the desktop usable when model and web services are absent. Report
any unfinished part independently of the wider framework pilot.
