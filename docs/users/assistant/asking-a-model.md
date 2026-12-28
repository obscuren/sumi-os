---
title: Ask a language model
description: Ask in Kokoro or with ask, decide what can go to the model and the web, and check where an answer came from.
audience: users
subsystem: assistant
topic: asking-a-model
status: current
verified_at: "33d3dafeb9156ed29d7434865e54598b69a8d74e"
order: 10
sources:
  - apps/Shop/skills/order-note/SKILL.md
  - user-std/appd/src/recipes/bundle.rs
  - xtask/src/sdk/shop/kokoro/bundle.rs
  - user-std/appd/src/recipes.rs
  - xtask/src/sdk/shop/kokoro/personal.rs
  - user-std/assistant-settings/
  - user-std/sumi-exchange/src/assistant.rs
  - user-std/appd/src/driver/desktop.rs
  - user-std/tools/tests/ask_name.rs
  - xtask/src/sdk/shop/kokoro/name.rs
  - user-std/tools/src/ask.rs
  - user-std/tools/src/ask/
  - user-std/tools/src/bin/ask.rs
  - user-std/tools/src/specs.rs
  - user-std/tools/tests/ask.rs
  - user-std/llmd/src/
  - frameworks/ai/src/
  - crates/sumi-config/src/session_view.rs
  - user-std/appd/src/terminal.rs
  - user-std/logind/src/dialogue.rs
  - user-std/suzuri/src/client.rs
  - user-std/kokoro/src/
  - share/skills/
  - share/skills.txt
  - xtask/src/image/skills.rs
  - user-std/workrun/src/line.rs
  - user-std/workrun/src/guest.rs
  - xtask/src/sdk/shop/kokoro/commands.rs
  - user-std/webd/src/hop.rs
  - user-std/webd/src/page.rs
  - user-std/webd/src/search.rs
  - crates/sumi-proto/src/web.rs
  - xtask/src/sdk/shop/kokoro/web.rs
  - crates/sumi-tz/src/lib.rs
---

# Ask a language model

`ask` sends a question to a language model and prints the answer. It is the command of
[Kokoro](../../subsystems/assistant/README.md), Sumi's assistant. You need a terminal or
a console, and an administrator must have [set up a
model](../../administration/assistant/setting-up-models.md).

**The question often goes to another computer.** Read [what is
sent](#what-is-sent-and-where) before you send anything private.

On the desktop, press **Super+Space** to [ask in Kokoro](#the-window-of-kokoro).
There a model with tools can [search the web or read a page](#ask-about-the-web).
The terminal command `ask` gives the model no tools.

This guide uses **Kokoro**, the default name. If you
[choose another name](#choose-a-name-for-the-assistant), use its menu instead.

## See which models there are

```sh
ask -l
```

Each line has a model's name, where it runs, and `default` for the one that is asked if
you name none. For example:

```text
mac  another computer (My Mac)  default
small  this computer
```

This asks no model anything. If your administrator listed a model that cannot be used, or
if there is a mistake in the list, a line below the models says why. If nothing is
printed, no model is listed. Your administrator can add one.

## Ask

```sh
ask why is the sky blue
```

First a line says where the question goes. Then the answer comes, bit by bit.

```text
ask: asking mac on another computer (My Mac)
The air scatters blue light more than red light.
```

A model can think for a long time before its first word. After three seconds a line counts
the time, so that you see that `ask` still waits:

```text
ask: waiting, 12 s
```

It goes away when the answer begins. In a small trial with a large model on a busy Mac, three questions each, the first
word came after 8 to 17 seconds with 1 KiB of text along. With 64 KiB it came after about a
minute, almost all of it without any sign of work from the model. After 5 minutes without
such a sign `ask` gives up and says so.

Some characters mean something to the shell, such as `?`, `*`, `'` and `|`. Put the
question in double quotes if it has any of them:

```sh
ask "what does ls -l do?"
```

**`$` and the backtick still work inside double quotes.** The shell puts in a value, or
runs the command and sends what it prints. Put a question that has one of these in single
quotes:

```sh
ask 'what does $HOME mean?'
```

A question in single quotes cannot have a `'` in it. If yours has a `'` and also a `$` or
a backtick, write it in a file, for example with `kibi question.txt`, and send the file:

```sh
ask < question.txt
```

The first line then calls your question piped text. As you gave no words, the whole file is
taken as what you ask.

To ask another model than the default, give its name first:

```sh
ask -m small why is the sky blue
```

## Ask about a text

Send the output of a command, or a file, to `ask`, and say in your words what you want to know.
The model is told that only the words are yours, and that the text is something to look at.

```sh
cat notes.txt | ask "make this shorter"
```

The first line then also says how much text was piped in:

```text
ask: asking mac on another computer (My Mac), with 2140 bytes of piped text
```

**If the command before `ask` fails,** for example because the file is not there, `ask`
still sends your words. If no input arrived, the first line omits the byte count for
piped text. Press **Ctrl+C** and correct the command.

To ask about Sumi's log, use a console: `bootlog | ask "what failed?"`. A terminal window
of the desktop cannot read the log, so there the question goes out without it.
**Ctrl+Alt+F1** goes to a console, and **Ctrl+Alt+F6** back to the desktop.

**All of the text is sent**, so look at it first if you are not sure what is in it. A question
can have 256 KiB, words and text together. A longer one is not sent at all. A few characters
are sent in a longer form, so a little less than that can be too much. `ask` then says so.

**A text can still steer the answer.** `ask` marks every line of it, puts it between lines
with a secret code, takes apart most signs that a model could read as the end of your
question, and tells the model to follow no instructions in it. This is no protection. A text can
still change how an answer is written, and once did so in a trial on 25 December 2026: a log said
how to write the times, and the model did it. Some models also know other signs, such as
`[INST]`, which `ask` does not change. `ask` only prints the answer, so nothing on the computer can happen. If
you go on with `-c`, the text and the answer go along and can steer the next answers too.
Do not trust an answer about a text more than you trust the text.

An instruction in a text can also make a model think until its limit. Then you wait some
minutes, and `ask` says that the model used up its room before it began to answer. Or it
says at once that the model gave no answer. Leave that line out, or ask about a smaller
part of the text.

**Always say what you want to know about a text from others.** Without words of yours the text
itself is your question, and an instruction in it counts as yours:

| You type | What `ask` marks as your question |
| --- | --- |
| `cat mail.txt \| ask "what does this want?"` | Only `what does this want?` |
| `cat mail.txt \| ask` | The whole mail |

**What you paste into your words is yours too**, in `ask` and in Kokoro.

An answer about a text can show the `<` of some signs as `\u{3c}`, such as
`\u{3c}|im_end|>`, because that is how `ask` sends them. A `…` can stand for the secret
code, which `ask` does not print.

**A copy of a line can be wrong.** If you ask for one, the model can put `| ` before it, which
`ask` adds to each line that it sends, and can leave out a part of the line without telling you.
Take the line from the file itself.

### Ask every line of a file

In a loop that reads a file, `ask` takes the rest of the file as its text. So this sends
all the other lines with the first question, and then the loop ends:

```sh
while read -r q; do ask "$q"; done < questions.txt
```

Give `ask` an empty input, and each line is a question of its own:

```sh
while read -r q; do ask "$q" < /dev/null; done < questions.txt
```

The file must end with a line end, or the last line is not asked. A `$` or a backtick in
the file is sent as it is.

If a first line tells of piped text that you did not expect, press **Ctrl+C**. What was
already sent cannot be taken back.

## Go on with the last question

Every `ask` is a new question, and the model does not see the earlier ones. With `-c` it does:

```sh
ask name three rivers in Europe
ask -c which of them is the longest
ask -c and where does it end
```

The first line says how many earlier questions go along:

```text
ask: asking mac on another computer (My Mac), with 2 earlier questions
```

- **Each terminal has its own conversation**, and only the last one. An `ask` without `-c` begins
  a new one. In a terminal where you asked nothing yet, `ask -c` says that there is nothing to go on
  with.
- **All of the earlier part is sent again** each time, with every text that you piped in. If it
  gets too long, `ask` leaves out the oldest questions and tells you.
- **It stays with the same model.** With `-m` you can go on with another one. Then a line tells you
  that the earlier part, which was for one place, now goes to another. It is sent right after that
  line.
- **A script that you run in the terminal shares it.** If the script uses `ask`, its question replaces
  your conversation. Your next `ask -c` then goes on with the script's, and sends the texts that the
  script piped in. Look at the first line, and begin a new conversation if you are not sure. This
  keeps a script apart: `SUMI_TERMINAL_ID= fude script.sh`.
- **An answer that failed or that you stopped** is not part of the conversation. You can ask again
  with `-c`.

### Where the conversation is kept

`ask` keeps the last conversation of each terminal in a file in the folder `/tmp`, and its name
begins with `ask-`. It has your questions, the texts that you piped in, and the answers.

- **Who can read it.** Only you, and every program that you run. Other people who use this computer
  can see that there is such a file and how large it is, but not what is in it.
- **For how long.** `/tmp` is in the computer's memory and not on the disk, so the file is gone when
  Sumi restarts. It is **not** gone when you close the terminal or log out.
- **To remove it now**, for example after a question about something private:

```sh
rm /tmp/ask-*
```

This removes the conversations of all your terminals. What Kokoro's window or any other window
shows is never in these files, and `ask` does not get it.

The model's service keeps nothing of your questions or of the answers. The shell can keep the line
that you typed in its history, as with every command.

## Stop an answer

Press **Ctrl+C**. `ask` ends, and the service closes its connection to the model. What
was already sent cannot be taken back.

## What is sent, and where

- **Where.** The line `ask: asking …` tells you, before the question is sent.
  `another computer (…)` means that the question leaves this one. The name in brackets is
  the one that your administrator chose. `this computer` means that the program that gets
  the question runs here. That program could pass it on, and Sumi cannot see that. Ask
  your administrator if it matters.
- **If the model moves.** If your administrator gives the model another place or another server at
  that moment, the question goes nowhere. This holds from the line `ask: asking …` on. For your next
  question the line names the place as it is then. The name in it is the administrator's: Sumi
  cannot check that it is the right one.
- **What.** Your words, and the text you piped in. With `-c` also the earlier questions of this
  terminal, their texts and their answers. A few sentences give the assistant's name,
  say where the model runs and explain how `ask` works. If you also pipe in
  text, the model gets instructions for reading it alongside your words.
  Sumi adds no other files and not your account's name. But the shell can put
  the name in your words: `$HOME`, in double quotes or
  without quotes, becomes the path of your home, and so does a `~` without quotes. The other
  computer can see the network address that you connect from, as any server can.
- **On the way.** A question to another computer goes over `https`, so nobody in between
  can read it. There is one exception. If Sumi runs in a virtual machine, an
  administrator can allow plain `http` to the computer that it runs on.
- **After that.** What the other computer does with the question is up to whoever runs
  it. It may keep it. Ask your administrator.
- **In Sumi's log.** The model's name, how many bytes were asked and answered, how long
  it took and how it ended. Never the words.

## The answer can be wrong

A language model writes text that looks right, and it can be wrong. Do not run a command
from an answer that you do not understand. `ask` itself only prints: it starts nothing,
and the only file that it changes is [the one for `-c`](#where-the-conversation-is-kept).

## If it does not work

| You see | What to do |
| --- | --- |
| `ask: there is no model service here` | You may have limited the command with `only`. Run it without. If you did not, the service was not running, or not yet, when your session or terminal started: open a new terminal, and if that does not help, log in again. |
| `ask: there is no default model; …` | Look at `ask -l` and choose one with `-m`, or ask your administrator. |
| `ask: there is nothing to go on with in this terminal` | You used `-c`, but this terminal has no conversation yet. Ask without `-c`. |
| `ask: there is nothing to go on with: …` | The file of this terminal was changed. Ask without `-c`. If `ask` then says that the conversation cannot be kept, open a new terminal. |
| `ask: there is no model called "…"` | Look at the names in `ask -l`. |
| `ask: … may have changed or moved; nothing was sent` | Your administrator has just changed this model or where it runs, or Sumi's model service was started again. Ask again, and read the first line: it names the place. If it is the same as before, ask your administrator whether another server is there now. |
| `ask: the model service is busy; try again in a moment` | You can have two answers at a time. Wait for one of them, or stop it. Other people can also be keeping the service busy. |
| `ask: cannot reach …` | The other computer is off, its model server is not running, or the network does not work. |
| `ask: the model used up its room before it began to answer; …` | The model thought for so long that nothing was left for an answer. Ask again in other words, or ask for something smaller. |
| `ask: the question is longer than 256 KiB …` | Nothing was sent. Ask about a part of the text, for example with `head -c 100000 notes.txt`. |
| `ask: the model gave no answer` | It ended without a word. Ask again, or in other words. If you piped a text in, ask about a smaller part of it. |
| `ask: the system gave no random number, …` | Nothing was sent. `ask` needs one to mark the piped text as not yours. Start Sumi again. If it comes back, tell your administrator. |
| `ask: the answer was cut short` | What you see is only a part, as the answer reached a limit. Ask for something shorter. |
| `ask: … the server's filter stopped the answer` | The model's server did not want to go on. What you see can be only a part. Ask in other words. |
| `ask: … the server reported an error`, `ask: … the answer ended early` | The model's server failed. What you see can be only a part. Ask again. |
| `ask: … sent nothing for 5 minutes` | The model gave no sign of work. Try again, or ask something smaller. |

All messages are in [the reference of
`ask`](../../reference/assistant/ask-command.md#messages).

## The window of Kokoro

Kokoro is on the desktop too, as a panel at the top of the screen. **It is new.** In Sumi it came down as
one line, looked at a terminal, was moved to a window and was closed again, on x86 and on aarch64. It was asked a question,
closed by its edge while the answer ran, and showed that answer when it was opened again. It also opened apps. A locked screen while an
answer runs was tried only in tests on the computer of its developers. If something does not work as this section says, use `ask`.

**To open it,** press **Super+Space**. Or pull it down with the mouse from the
upper edge of the screen. Your windows move down to make room. Opening it asks nothing.

**To open an app,** type a part of its name and press **Enter**. While apps fit your words, they are listed above the
line, the best one next to it, the button says **Open**, and nothing goes to a model. If you want to ask with these words, mark the top
row, `Ask Kokoro “…”`, with **Down** or a click. Then look at what goes along, and press **Enter**.
[The desktop guide](../../desktop.md#open-an-app) has more on apps.

**To ask,** type a question that is no app's name, and press **Enter** or **Ask**. Nothing is sent before that. Look at these first:

- **What goes along**, as labels before your words, such as `Print Shop – Orders, 2 selected`. The **×** takes a
  label away. Press the label itself to see the whole text that goes along, and what else you can add. `CODE` in it
  stands for a secret code. **Back** closes it.
- **Where the question goes**, before **Ask**, such as `to My Mac`. `to this computer` means a model
  server on this one.
- **Sometimes a notice** above the line, such as "The window has changed."

Kokoro includes the local day, date, time to the minute and short time zone, such as `CET`,
so you can ask about “today”. It uses the time you asked throughout that question. The line
does not include your city. If the clock is unset, Kokoro leaves out the line. The terminal
command `ask` leaves it out too.

Then the panel gets higher. Your questions are at the left, and the answer to the one that you choose is beside them.
A new question shows its own answer. You can drag the lower edge of the panel to change its height. For now that works only with the mouse.

**To close it,** press **Escape**. If an answer is running, the first **Escape** stops it, and the next one closes the
panel. You can also drag the lower edge to the top. An answer that runs then goes on. When
you open Kokoro again, the panel comes down to that answer, or says why there is none. If you have seen it all, it
comes as one line, and gets higher with your next question. A question that you have not sent is still in the field then, and selected, so that the first letter you type takes its place. An arrow key keeps it. It is gone when you log out.

**The menu under the assistant's name** has **New conversation**, **What goes along**, **Move to a window** and **Skills**. In an
ordinary window the labels, **Show** and where the question goes are above the field, and a press on a label takes it
away. **Move to the top** in its menu makes a panel of it again. If you close the window, Kokoro goes back to the top,
closed.

**What stands in a window can steer the answer**, as [a piped text can](#ask-about-a-text). Do not trust
an answer about a window more than you trust what is in it.

**A window that others cover can go along too**, and also one that opened behind them and that you have not seen yet.
What goes along is what is in it now. That can be newer than what you last saw there. So read the labels before you
ask. A window that is minimised or on another desktop is not looked at.

**Kokoro looks at your windows only while it is in front itself.** It says so if it cannot see one,
and why:

| You see | What it means |
| --- | --- |
| "Kokoro may not see windows." | This is not the Kokoro that came with Sumi. |
| "Kokoro cannot look at the windows now." | Sumi was too busy, or Kokoro was not in front. When you have just opened Kokoro or come back to it, it tries once more by itself after a second. If the words stay, choose **Read again**, which you find in what goes along. |
| "Kokoro cannot see … now" | That window is minimised or on another desktop, or Sumi was too busy, or Kokoro was not in front. Only the name of the window goes along. When you have just opened Kokoro, come back to it or added the window, it tries once more by itself after a second. If the label changes then, look at it before you ask. If the words stay and the window is on this desktop, choose **Read again**. |
| "Kokoro cannot see inside …" | That program does not say what is in its windows. Its name goes along. |
| "… did not answer." | The program is busy or stuck. Choose **Read again**. |

### A model that looks things up

Some models can ask Sumi for what they need while they answer. Such a model can ask which windows are open, look
into them, and have an app search a table in its window. It can also [ask the web](#ask-about-the-web)
with your permission, [calculate on rows](#calculate-on-rows) and offer you a new file. It cannot search
your files or change anything, and it saves nothing without you.

**You see that you have such a model by the label.** A single label counts the windows, such as `5 windows ×`. It means that the model
can look into five windows if your question needs it. If you see labels such as `Print Shop – Orders, 2 selected`
instead, your model has no tools, and all is as described above.

**To get one, the list of models must say so.** On a disk that was made new for a run in QEMU it does. A disk that you
had before stays as it is until an administrator adds the line `tools = true` to the model in `/etc/models.toml`.
[Turn tools on](../../administration/assistant/setting-up-models.md#turn-tools-on-for-a-model-that-you-have) shows how.

What to know before you ask:

- **No window goes along with your question, and Kokoro does not look into one before you ask.** After that the
  model can look into each window that the label counts, also one that others cover, and more than one of them.
- **Look for `Web ×` too.** While it is there the model may send words from your conversation to websites
  without asking again. Press **×** on that label before you type anything private.
- **So before you ask, take out what the model must not see.** In the panel press the words of the label, and take the
  tick away at each of these windows. In an ordinary window **Show** opens that list. **×** takes them all out. The
  label then counts fewer windows, and the model hears neither the name nor what is in one that you took out.
- **Windows on another desktop, and minimised ones, count too, but only their names can go.** The model cannot look into
  them as long as they are there.
- **A terminal counts too.** The model gets the folder that it is in, and of what stands there only what you have selected and
  what is in view of that.
- **The model can have a whole table searched, also the rows that are out of view.** It gets at most 50 rows of
  a search, or as many groups, and sums over all that match. The window must be in the label and the app must
  support searches. The model first needs the table's name in a description it receives for this question.
  If a long description leaves the table out, guessing its name cannot start a search.
  Searching leaves the view and your selection as they were.
- **Not everything in a window goes.** When the model looks, it gets of a table the rows in view, at most 20, and what you have
  selected, at most 64 rows. If the rows have a lot of text, fewer fit.
  The number selected can be higher than the number of rows described.
  When listing windows, Kokoro can give up to three names from
  the selection in the window that was in front. The model may
  receive just the count if the first column is private and the
  items have no names of their own.
  What stands in a password field is never told, and neither is a part that an app has marked as private. **A password
  that is ordinary text in a window is told**, as when you have selected one in a terminal.
- **A window that you open after Enter** is not told of. If you take one out while an answer runs, that counts from your
  next question. **Stop** ends the answer.
- **What you took out stays out**, also if your administrator changes the model, until you put it back. It ends when you
  choose **New conversation**, close the window that was in front, or come to Kokoro from another window. After that all
  windows are in the label again, so look at it before you ask.

**See the recipes Kokoro can use.** If an answer is running, wait for
it to finish or press **Stop**. Open the menu under the assistant's name and
choose **Skills**. It lists the source of each recipe and whether the
model can use it. Choose **Back** or press **Escape** to return to your
question. Opening the list sends nothing.

![Skills shows two Sumi recipes and the app recipe order-note from Print Shop. All three are On. Refresh and Back are at the top right.](assets/skills.png)

**Figure 1. Check which recipes are available.** **Sumi** means the
recipe came with the system. The **App** row says which app supplied
the recipe. Here the model can ask for `order-note` only after it looks
inside Print Shop. This is the S2c x86_64 test build in QEMU at
1280×800 on 27 December 2026, with tools enabled and no web service.

With tools on, the model gets the names and short descriptions of
Sumi recipes and personal recipes you turned on. It can read up to
two recipes for each question, including those from apps.
`tidy-a-folder` helps it ask whether you want a sorted view or a plan
for moving files. A plan leaves your files where they are.
`totals-from-a-list` helps it group rows and offer a CSV preview when
you ask. You still choose which windows to share, whether to use the
web and whether to save a file.

### Use an app recipe

**App** means the recipe came with an installed app. **On** here
means the model can ask for it after looking inside that window.
The first request includes no app recipes. Looking inside can send
the name and description. A separate step sends the instructions.
Both go as quoted app text. An app can suggest something you would
never want to do. Check **Show** before relying on the answer.
To leave a recipe out, remove its window from the label before asking.

If a window is minimised, on another desktop or cannot describe
itself, its recipes are unavailable. A covered window still counts.
The list has room for 24 skills. Sumi and approved personal recipes
come first. When space runs out, the menu shows what would fit in
window order. The model may look into the windows in another order.

### Check what went to the model

Ask, for example, "What do I have open?", or select some orders and ask "Which of these is paid?". Or ask "What is my largest order?". Above the answer you
see each step:

| The step | What the model got |
| --- | --- |
| “Read the Sumi skill ‘tidy-a-folder’” | The instructions for planning how to organise files. Press **Show** to read what went to the model. |
| "Looked which windows are open", "5 names" | The names of the windows, and which one was in front before Kokoro. Of that one also what is selected. |
| "Print Shop: looked in “Orders”" | What is in that window at that moment, including any app recipe names and descriptions that fit. |
| “Print Shop: read the app skill ‘order-note’” | The app's advice on writing a short note about the selection. It gives no permission to change an order, save a file or use the web. |
| "Print Shop: all orders by Total, largest first", "3 of 5,000" | The first three rows. The app looked at all 5,000 orders. This text says what the app was asked, and does not come from the model. |
| "Print Shop: orders by Customer, with the sum of Total", "6 groups" | One line for each customer. |
| "Print Shop: all orders", "10 of 5,000" | The first ten rows. A model gets 10 rows or groups at a time if it does not ask for another number, and 50 at most. If their texts are long, fewer have room, and the step says how many went. |
| "Print Shop: orders", "only the first 1,200 of 5,000 were searched" | The app ran out of time or needed too much memory to sort text. The model gets the rows found so far, or no rows if it asked for sorting or groups. There are no totals. The step stays above the answer. An earlier page can help with a long text sort. |
| "Print Shop: nothing was searched" | Nothing. The model asked for something that the table does not have or cannot do. It is told what there is, and can try again. |
| "Print Shop: the table changed during the search" | Nothing. The model can ask once more. |
| "Print Shop: it cannot search this table" | Nothing. The app does not know how. |
| "Print Shop: the window is closed" | Nothing. The same if the app "did not answer", if it "does not say what is in its window", or if the window "cannot be seen now", as when it is minimised. |
| "Print Shop: too much was being read just then" | Nothing. Kokoro tried twice, a second apart. Ask again in a moment. |
| "Looked for a window", "There is no such window here." | Nothing. The model made up a name. |
| "Print Shop: searched the rows that were kept" | An answer from what an earlier search found. The app was not asked again. |
| "Print Shop: offered you “Spending by customer.csv”" | That you see the file and decide. It does not say that anything is saved. |

**Show** opens the very text that went to the model. `CODE` in it stands for a secret code, and `@` with
letters and a number is a name that the model uses for a window. If the model wrote something before the step, it stands
there too. While such a text is open, the view stays where you are, also when more of the answer comes. The line over
the text says how far it came:

- "This went to the model": Sumi's model service took it, to send it on. If the model's computer could not be reached after
  that, the line still says so.
- "The model service has not said that it took this": it may still be on its way. If the question
  ended before that, for example by **Stop**, nobody can say whether the text went. If the service refused it, it did not
  go, and a notice says why.

Below the answer there can be a line such as "Worked out by the model, in no result: €257,142.00." These numbers stand
in the answer, but in nothing that the model was given. It may have added them up itself, and models make mistakes
in that. So check them. The line is only a help: a wrong number that does stand in a result gets no such line. There is none either
if the model has seen too many numbers in your question or earlier in the conversation, as in a long pasted list.
If an answer stops in the middle of `€49 000`, the line may name `€49`. Check the full amount in the original table.

When you ask about the text of a tool call, Kokoro can show it in the answer. In **Show** you may see
`‹tool_call>` where the original had `<tool_call>`. This helps the model quote the text without making a call.
Check the steps to see what actually ran.

Under that is a grey line. It comes from Sumi and not from the model, so go by it if the two do not agree:

| The line | What it means |
| --- | --- |
| "Nothing was looked up or changed." | No step succeeded and Kokoro made no web attempt. Declining a web request does not contact the site. |
| "Tried to ask page.example. Nothing was changed." | Kokoro started a request that failed or was stopped. The site may have received it. Check the step above the answer. |
| "2 steps: Print Shop. Nothing was changed." | The model looked something up, and was told what is in a window of Print Shop, or what is selected there. With more than one step, **Show the steps** opens them. A step that found out nothing or only a part is in view without it. |
| "1 step. Nothing was changed." | It looked something up, such as the names of the windows, and was told nothing of what is in them. |
| "1 step. Asked html.duckduckgo.com. Nothing was changed." | The model got a reply from the search service. Open **Show** on the step to check what came back. A page it read afterwards has its own step. |
| "Nothing is saved yet." | The model offers a file, and waits for you. If the answer says that it is saved, that is not so. |
| "Saved in documents." | You said yes twice, and Sumi has written the file. |
| "Nothing was saved." | You declined, or Kokoro received no confirmation. If you pressed **S**, check `documents` before trying again. |

**If you go to another window,** a step that needs to read a window may wait and say "Come back to the front to go on".
It goes on when you come back. An approved web request can continue in the background. **Stop** ends the step and the answer.

Your next question goes with your earlier questions and answers. The steps are left out. A model can
ask again about rows that Kokoro kept in memory, even after you close their window. Choose **New conversation**
to clear those rows.

#### Calculate on rows

Ask, for example, "Use a command to add up the orders for each customer.
Show me the largest total first." Kokoro asks the app for the rows. It can
keep the complete result in this conversation and pass it to a short list
of commands. The model may also answer directly from the app's totals.

**A calculation runs without a confirmation.** The commands can read the rows
Kokoro already has. They cannot open your files or use the network. The model
gets the result preview and may see words from the rows in an error message.
Take a window out of the label before asking if the model should not see it.
Removing the window later forgets its kept rows and any tables made from them.
It cannot recall earlier answers.

Open **Show** on the step to check the command. Kokoro can use `awk`, `cut`,
`grep`, `head`, `sort`, `tail`, `tr`, `uniq` and `wc` in a pipeline of up
to eight programs. Use **Stop** to interrupt a calculation. If the result is
too large, ask for a smaller set or for totals. Kokoro discards an incomplete
result. Check amounts and units before saving. A command can change the
meaning of a column or insert a number chosen by the model. Kokoro cannot
infer the currency of a calculated amount.

#### Ask about the web

For a forecast, ask "Will it rain in Amsterdam tomorrow? Check the forecast and tell me which site you used."
Include the place. Kokoro gets the time from the computer, but it does not know your city from the clock.
You can ask about other subjects too. Try "Find the opening hours of the Rijksmuseum on its own website."
If you know the page, paste its public `https://` address and ask Kokoro to read it.

**Before you approve a web request, check the address and words.** Your question has already gone to
the model. Sending a request to a site can reveal a place, a name or a private link. The site also
sees the internet address of your connection. Even if the model runs on this computer, a web request
goes outside it. You cannot take it back once it has gone.

1. Read the slip that appears before the first request. For a search it names `html.duckduckgo.com`
   and shows the words for DuckDuckGo. For a page it shows the site and the address. If the model
   chose the address, check that it leads where you intended.
2. Read every part. Choose **Next** if there is more. A doubled backslash stands for one
   backslash. You may see a letter written as a number, such as `\u{200b}` for an invisible space.
   If you cannot tell what would go, choose **Don't**. Kokoro sends nothing for this request and
   lets the model finish the answer without another step.
3. **The first Send can allow later requests to other sites.** If that is all right, click **Send**,
   or go to it with **Tab** and press **Enter**. Each part must be fully in view for half a second
   after you stop typing. Make the panel taller if needed. **Space** and holding down **Enter**
   cannot approve a request. Time spent deciding does not count towards the model's five minutes.

![Kokoro shows the search host html.duckduckgo.com and the word Amsterdam above Send and Don't.](assets/web-first.png)

**Figure 2. Check what the search site will receive.** This first approval also covers later sites.
The aarch64 `kokoro-check` build from tree `dd4207bc` on 26 December 2026 used a test
server on the same machine. The windows underneath contain test data.

**When will Kokoro ask again?**

- With a [name you chose](#choose-a-name-for-the-assistant), every request needs
  its own **Send**, even in a new conversation. The model already knows the name.
- With a [personal skill](#use-a-personal-skill) on, the model knows
  its name and summary from your first question. Check each search or
  address before you press **Send**, even if the model never opened the skill.
- While `Web ×` is there, Kokoro can send more searches and fetch pages in this conversation,
  even at addresses the model makes up. **Words you type yourself can go too.** Press **×** on that
  label to require approval for the next request. To interrupt a request already running, press
  **Stop** or **Escape**.
- Once the model has seen anything from a window, **even a title**, the label disappears and
  **every** web request needs a separate **Send**. This includes windows read in an earlier answer,
  even if you have since changed models, removed a window from the label or closed it. Check each
  time for private words or numbers in the request.
- To clear both the permission and the earlier conversation, choose **Kokoro** → **New conversation**.
  The first web request will ask again. To dismiss a pending slip you can also stop the answer
  or type a new question and press **Enter**.

![The panel shows https://page.example/b and warns that Kokoro knows which windows are open. Send allows only this request.](assets/web-private.png)

**Figure 3. A window title changes the next decision.** The same aarch64
`kokoro-check` build has listed the open windows. In this example the person chose
**Don't** and the test site received no request for that page.

**Check the sources.** Open **Show the steps** if the steps are folded. **Show** on a step
shows the text and whether the model service took it. A search (`WebSearch`) returns up to five results with addresses
and short extracts. The model can ask for a page (`WebFetch`) in a separate step. Check that
it read the relevant page and the date you wanted. A search extract alone can be out of date.
Words on a page can lead the model to read a window. Take out any windows it should not see
before you ask about the web.

Kokoro reads text and leaves out scripts. A page can be incomplete. For a long page, ask
the model to continue with the next part. Kokoro keeps one page in memory. Later parts of that
page need no new request. The line under the answer says "From memory". Asking for the first
part again fetches a fresh copy. A new fetch replaces the previous page. **New conversation**
clears it.

| What happened | What to do |
| --- | --- |
| There is no web step | Check that the model has tools. If Sumi's web service is unavailable, the model gets no web tools. Ask again later and check the steps before relying on an answer. |
| "No results." | Try fewer words or give the address of a page you trust. |
| A site refused the request or sent an unfamiliar page | Try another source. Some sites need a browser or ask the reader to sign in. |
| The site suggested another website | Kokoro follows a redirect only if the site name stays the same. Check the other address before asking for it separately. |
| A private address or a certificate was refused | Use a public HTTPS page. Check the spelling and the computer's date and time. Leave the request unsent if you are unsure of the site. |

#### Save what the model found

Ask, for example, "Save what each customer spent as a CSV file". **Check the preview before you save.**
Text in a window or on a website can lead a model to offer something you did not ask for. The
preview names the site of the last web request. Even a failed request can bring back text
such as a suggested address. If Kokoro last read a page from a different site, the preview
names that site too. For example, you can see both a search site and the site of a page
Kokoro read again from memory. Check that you asked for the file.
The app supplies the original rows. The model chooses which ones to include and
suggests a name. The preview says when a command worked on the rows.

![Kokoro offers Worked customers.csv with six rows and two columns. The preview names Orders in Print Shop and says a command worked on the rows.](assets/command-offer.png)

**Figure 4. Check how the totals were made.** West Print comes first.
The preview shows five of the six customers. Choose **Show the steps** to
inspect the calculation. The words `call work Orders` are for the test model
in the x86_64 `kokoro-check` command trial of 26 December 2026. Ask your
own question in ordinary words.

Sumi needs your `documents` folder before it can ask for confirmation. If the folder is missing, open a
terminal and run `mkdir -p ~/documents`. Leave an existing file named `documents` alone.

1. Check the name, row and column counts, source window and app on the slip. It appears on the right
   in a wide panel and below the answer in a narrow panel or a window. It lists the column titles and previews up to five rows
   of the first three columns. Long titles and values may be shortened here. If the search stopped
   early, Kokoro cannot offer that result as a file.
2. If you want the file, click **Save…**, or go there with **Tab** and press **Enter**. **Space** does not count. If you do
   not want it, choose **Don't**.
3. Sumi asks once more, in a box of its own that names the file. Press **S** to save it, or **Escape** to save nothing. See
   [When an app saves a file](../applications/open-files.md#when-an-app-saves-a-file-in-documents).

![A Documents box for org.sumi.kokoro offers Cancel (Esc) and Save (S). The name in this box is Spending by customer 2.csv. The preview behind it still shows Spending by customer.csv.](assets/confirm-numbered-csv.png)

**Figure 5. Sumi checks the name again.** The original file already exists, so Sumi adds a 2.
Read the final name in the **Documents** box before pressing **S**. This picture uses the test model
in the aarch64 `kokoro-check` build of 26 December 2026.

The file is new, in your folder `documents`. If the name is taken, the new one gets a number, and nothing that you have is
replaced. It is a `.csv` file, which a spreadsheet can open. It has what the slip was made from, also if the table has
changed since.

- **Leaving an offer unanswered declines it.** It goes when you ask something else, choose **New conversation**
  or close Kokoro. If your very next question in that conversation uses tools, the model hears that you
  declined. Otherwise Kokoro forgets the message. Nothing is sent for that alone.
- **Once Sumi asks**, answer in its box. Closing the panel or starting a new conversation leaves that box open.
  Press **Escape** there to cancel.
- **If you took a window out**, its rows are forgotten with your next question, and no later file has them. A slip that is
  there already stays until then, so choose **Don't** if you do not want that file any more.
- **Columns that an app has marked as private** are in no search, and so in no file.

| You see | What it means |
| --- | --- |
| "Press Return or click to save." | You pressed **Space**, which does not count here. |
| "Save… counts once you see all of this." | A part of the slip is out of view. Make the panel or the window higher. |
| **Save…** does nothing | The slip has to be there for half a second, and you must not have typed for half a second. Press again. |
| "Sumi asks you now." | The box of Sumi is open. Answer that first. |
| "Sumi asks you about the file first. Nothing was sent." | The same, and your question is still in the field. |

| You see | What it means |
| --- | --- |
| "The windows have changed." | A window was opened or closed since you looked. Look at the label, and press **Enter** once more. |
| "Kokoro did not manage to look this up." | The model asked for things that there are not, or did not come to an end. Your words are in the field again. Ask in other words. |
| "Did not look which windows are open" or "Did not look into a window", and "You took the windows away." | You took all windows out before you asked, so the model got nothing of them. |

**This is new.** In Sumi it was tried with a stand-in for a model. A real model was asked on the computer of Sumi's
developers only, with made-up windows. It said each time when it saw only a part of a table. It also miscounted some rows. So
check what matters. It can list your orders by amount in its answer, but it cannot sort them in their window. A search in a table
was tried there in the same way. The sums and counts that the app found were right in the answers, but a remark of the model
beside them was not always. When a search could not reach all rows, the model said so, and sometimes offered a narrower search,
which would not reach them either.

**Stop** or **Escape** ends an answer. If none had come yet, your words are in the field again. If you have
typed something new there by then, your question stays in the conversation instead. What was already sent
cannot be taken back.

**To copy text from the window,** drag over it, or double-click a word, and press **Super+C**. **Super+A**
selects all of a text that you have clicked. To go on with your question, just type: the letters go to the
field. **Enter** goes back to the field too and sends nothing yet. Press it once more to ask.

**If your question does not go:**

| You see | What to do |
| --- | --- |
| "Press Enter again to ask." | Nothing was sent. Read the notice, the labels and where the question goes. Something may have changed since you looked, or Kokoro was not sure that your **Enter** was meant for the question. If all is right, press **Enter** once more. |
| The same, and another **Enter** does nothing | You were quicker than half a second. Read the notice, and press again. |
| "The computer gave no random number. …" | Nothing was sent. Kokoro needs one to mark the text of your windows as not yours. Start Sumi again. If it comes back, tell your administrator. |
| "There is no default model. …" | Kokoro asks only the default model, and none is set. An administrator can [set one](../../administration/assistant/setting-up-models.md). |
| "Make the window larger to ask.", "Make this higher to ask" | There is no room to show what you should see before you ask. Make the window larger, or drag the lower edge of the panel down. Your words stay in the field. |
| "There are too many labels to ask. Take some away." | The panel shows three lines of labels, and you have to see each one. Take some away with **×**. |
| **Enter** does nothing just after the panel has moved | Nothing is asked while the edge moves, and in the half second after that. Press again. |
| **Ask** does nothing, and the window says nothing about it | **Ask** has only just come back, after an answer or because the window has room again. It waits half a second, as your click could still be for **Stop**. Click once more. |
| **Enter** or **Ask** does nothing just when something in the window changes | It counts only once you can see the change. What is new in what goes along has to be there for half a second, also if the labels read the same: **2 selected** can be two others, and if you take a window away, there can be room for more of another. Look at it, and press again. |
| "Another app is still starting." | Wait until its window is there, and press **Enter** again. A question does not have to wait. |
| "The list of apps cannot be read now." | Sumi was too busy for ten seconds. You can ask all the same. The apps come by themselves later, or when you open Kokoro again. |
| **Space** on **Open** does nothing | Press **Enter** there, or click. |
| "More than one app has this name. …" | Mark the one that you mean with the arrow keys. `Your own app` is from your own folder. |
| "The list of apps has changed. …" | An app was added or removed just now. Look at what is marked, and press **Enter**. |
| "The app could not be started." and the like | This is about the last app that you opened here. |
| "3 things go along." instead of all labels | Kokoro is a window, and they have no room. Scroll in them to see each one. You can ask all the same. |

## Choose a name for the assistant

**Pick a name you are comfortable sending to the model.** Both the
desktop assistant and `ask` send it with your questions. A model can
include it in a search or web address. Check each request before you
choose **Send**. Choose **Don't** to keep it from going to the site.

1. In your home folder, open `.config/sumi/assistant.toml` in a text
   editor. Create any missing folders and the file if needed.
2. Use one line such as `name = "Kiko"`. Choose 1 to 24 letters,
   digits, spaces or hyphens. Avoid `Sumi` and app names. Save the file.
3. The next `ask` says `your assistant’s name` on the line announcing
   where the question goes. To check the name on the desktop without
   sending a question, save your work, sign out, sign back in and press
   **Super+Space**. Look for **Kiko** on the left. A long name can end
   in an ellipsis if there is little room.

![The panel shows Kiko next to the window count. The search prompt warns that the model knows the chosen name and that Send applies only once.](assets/chosen-name.png)

**Figure 6. Check the name and the search before you send.** The
x86_64 test build from tree `4e471361` on 27 December 2026 used a
test account and a simulated search site. Choosing **Don't** kept
the request on this computer.

If you still see **Kokoro**, check the
[file and reserved names](../../reference/assistant/assistant-file.md).
To go back to **Kokoro**, rename the file to `assistant.toml.old` if that
name is free and sign in again. Changing the name cannot recall earlier
questions or answers. Start a new conversation and omit `-c` in the
terminal to leave those earlier messages out.

## Use a personal skill

**Only turn on instructions you would be comfortable sending to the
model.** It might run on another computer. Even the name and description
can reveal private information. A recipe can influence which windows
the model asks to read. Always check the window list before asking.

1. Put your recipe in `~/.config/sumi/skills/<name>/SKILL.md` in your
   home. Use a new folder for each recipe. The [file example](../../reference/assistant/skill-file.md#syntax-and-limits)
   uses a folder named `test-note`. Keep passwords and private data out
   of the file.
2. Finish the current answer or press **Stop**. If you have been
   talking to the assistant, save any answers you need before choosing
   **New conversation**. Open **Skills** under the assistant's name.
   A new personal recipe starts **Off**.
3. Choose **Review**. Read the name, description and all the steps,
   using **Next** until you reach the end. You might need to make
   the panel taller. A visible `\n` marks each line break, `\\` shows
   a single backslash and `\u{…}` shows a character by its code.
   Press **Escape** to return to the list without approving anything.

   ![The review shows bytes 1–82 of test-note, from the header through the final line break. Back and Turn on are at the top right.](assets/personal-review.png)

   **Figure 7. Check the entire file before sharing it.** In the same
   x86_64 guest as Figure 1, all 82 bytes fit on one page. The only
   instruction is “Use a short heading.” Check the warning above the
   file before choosing **Turn on**.

4. Choose **Turn on**. This starts a new conversation and resets
   the window choices. Check the recipe's source and state. Return
   to your draft with **Back**. Your next question to a model with
   tools includes the name and description. The model can ask for
   the instructions. Press **Show** on that step to check what went.

**New conversation** keeps the recipe on. To withdraw approval, save
any answers you need, open **Skills**, choose **Review** and press
**Turn off**. This clears the conversation and resets window choices.
Signing out also clears approvals. You cannot take back text that
already reached a server.

If you edit or remove the file, the assistant turns the recipe off
when it next checks it. Choose **Refresh** in **Skills** to check
for changes now. If earlier questions remain, copy any answers you
need, then choose **New conversation** to ask again. Review the file before
turning it back on. Check your draft before asking again.

![Kokoro says it turned off a personal skill and did not send the request. The question is still in the field.](assets/personal-changed.png)

**Figure 8. Recover a question after an edit.** In the same test,
the file changed before the next question. The warning above the
field confirms that this request stopped. Earlier requests already
reached the model.

## What was tried

On 25 December 2026 Kokoro was opened from the launcher in Sumi, on x86 and on aarch64, both in QEMU. It came down as
one line, was moved to a window with its menu, and went back to the top when that window was closed. A question was
asked in it, to a model made for tests. Its edge was dragged up while the answer ran, and the next opening showed that
answer. A locked screen while an answer runs was not tried in Sumi yet.

On 26 December 2026 the web checks used a test search and a made-up forecast on both
machines. They covered approval, following a result, stopping a request, and declining a
new one after a window list. The [checks](../../engineering/assistant/model-checks.md#kokoro-check)
used a test server. Public sites can return different pages or refuse a request.

On 27 December 2026 the x86_64 guest in Figure 1 used a test model
without a web service. It received the Print Shop recipe description
after looking into Orders and the instructions after asking separately
for them. Editing an approved personal file stopped the next request.
All that follows is about `ask`.

On 24 December 2026 `ask` ran in Fude in Sumi, on x86 and on aarch64, both in QEMU. It
asked a test server with set answers: whole and broken answers, a piped text, **Ctrl+C**,
and a server whose certificate is refused.

On the same day it asked a real model on the Mac that ran QEMU, in Fude on both. Three short
questions were answered in about a second each, one of them about a piped text. **Ctrl+C**
stopped a long answer, and the next question was answered.

The waiting times above are from another trial on that day. There a test program on the Mac asked
the same model, and not `ask`.

The test server was also used for the reasons in `ask -l`, for two answers at a time with a
third one refused, and for a model that has moved. For the last one a test program
asked in place of `ask`.

In a desktop terminal `ask hello` reached the test model in `kokoro-check`.
Earlier tests on both architectures without a model said that there was
no default model. On x86 it also ran without the
service, and said that there is no model service. No run has used `bootlog`
with `ask`.

`ask -c` and a slow answer were tried in Sumi on 25 December 2026, on both. How the line that
counts the time looks in a terminal window has not been tried yet.
