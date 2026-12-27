# Kokoro runs a pipeline over kept rows

C1 follows [the web tools](2026-12-26-kokoro-web.md) under sections 4, 6, 9 and 12 of
[the tools design](../specs/2026-12-26-kokoro-tools-design.md). The scope is a calculation
on rows already held by this conversation. File access, running the person's shell,
commands from skills, access to websites from a command and actions in other apps are
outside this milestone. Write a separate proposal for the owner before work on commands
that can read the person's files.

Use the Full review tier for the milestone. Start with failing checks. Review the
new access rules, launch channel and step reporting along with the implementation.
Keep command lines, row data and diagnostics out of logs and debug output.

## Task 27. Define the command language

- Teach `sort -t C` to split fields at one byte. Accept `\t` for a tab. Preserve
  empty fields. Check a customer name with spaces, numeric keys, missing and empty
  fields and the previous behavior without `-t`.
- Parse one line of up to 4096 bytes in `workrun`, with quoting, backslashes and pipes.
  Limit it to eight stages so the runner and its children fit in one nine-process job.
  Accept only `awk`, `cut`, `grep`, `head`, `sort`, `tail`, `tr`, `uniq` and `wc`.
  Refuse shell expansion, redirection, path names as programs and extra commands.
  Compare at least twenty quoted examples with Fude. Check arbitrary input and limits.

## Task 28. Run a pipeline in a separate job

- Give only the sealed Kokoro a channel to ask `appd` to launch a runner. The desktop
  checks the instance, request and one channel end. Only Kokoro and the runner exchange
  the line and rows. Use a fresh job as the person with room for nine processes,
  twelve threads, 4096 frames and 8 MiB of kernel memory. Kokoro keeps its own limits.
  Allow one runner at a time. Close the job when the runner or Kokoro goes away.
- Put `workrun` in the graphical boot image. It can open the system's programs and
  libraries. Start the children with just the three streams and, for the C loader
  of `awk`, the sealed system image. Give them no namespace, session, network,
  job handle, desktop channels or private environment. Pass the command arguments
  in startup data and leave the process listing's command line empty.
- On a private channel send one job, with a read-only object for the rows. Return
  output in another read-only object or a refusal or a failed stage. Stop at excess
  output, at 1 MiB. Keep up to 1 KiB of a stage's diagnostic. Drain the streams
  while watching for a closed caller even if the commands never write. One port
  can watch all the streams, process exits and cancellation on the same thread.
- Exercise message bounds, malformed bytes and handle counts. Use real host programs
  with fixed synthetic arguments to check sorting, early reads, excess output,
  the first failing stage, `grep` without matches and separation of errors from output.
  Test the right to start a pipeline, job limits and the image inventory.

## Task 29. Offer work in Kokoro

- Advertise `work(rows, line, titles)` only when available. Convert the kept set into
  lines with tabs and no heading. Preserve decimal amounts without their unit and
  disclose replacement of tabs and newlines in cells. Keep only a complete result
  of the stated width. Check numeric columns without inventing a unit. Respect the
  existing limits on rows, columns, bytes and the memory of the assistant.
- The result belongs to the source window. Removing the window forgets the rows.
  Keep private-read protections. Show the command and its result, quote untrusted
  text and count command failures as mistakes. Running a calculation needs no press.
  Saving a file still needs both presses and a preview that names the transformation.
- Try customer totals with the local model on synthetic data. Record what the model
  actually tried. Never run unreviewed model commands on the host.
- Exercise `kokoro-check` with disposable accounts and disks on aarch64 and x86_64.
  Use Print Shop, a grouped sum with `awk` and a numeric sort, then confirm the CSV
  starts with West Print at 315058.50. Check rejection of an unknown program, no
  read of the guest's hosts file, no file created by redirection, an early reader
  of a stream longer than the pipe, rejection of explicit exit 141, an output loop
  stopped at the limit, and Escape during a silent loop. Verify the process list.
- Review affected guides and examples. Run `cargo xtask docs check` and
  `cargo xtask docs build` on the final revision. Continue with skills.
