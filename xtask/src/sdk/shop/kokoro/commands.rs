//! Exercise the real sealed assistant, runner and programs over Print Shop's rows.

use super::*;

// In a fresh conversation this slip and its Save button are 40 px higher
// than those of the earlier offers. See a_worked_file_fits_in_the_panel.
const WORKED_SLIP: (i32, i32) = (1230, 300);
const SAVE_WORKED: (i32, i32) = (975, 317);

// Check the actual CSV and what Kokoro disclosed before the two presses.
const TOTALS: &str = "\
    until test -e 'Worked customers.csv'; do sleep 1; done; \
    head -n 2 'Worked customers.csv' | grep '^West Print,315058.50' && \
    grep 'worked on by a command' /tmp/asked/shown && \
    /sys/share/test/signal 470 370\n";
const CHECK: &str = "\
    sleep 1; ps -a > /tmp/after-limit && test ! -e /tmp/x && \
    ! grep -E ' (\\[awk\\]|/boot/bin/workrun)$' /tmp/after-limit && \
    /sys/share/test/signal 480 380\n";
// The terminal's own job excludes appd's runner. Request a system snapshot
// while the sheet has the keyboard, then another after stopping the command.
const WATCH: &str = "\
    until grep -q 'call work-stop Orders' /tmp/asked/[0-9]*; do sleep 1; done; \
    sleep 2; ps -a > /tmp/working\n";
const STOPPED: &str = "\
    ps -a > /tmp/stopped && grep ' \\[awk\\]$' /tmp/working && \
    grep ' /boot/bin/workrun$' /tmp/working && \
    ! grep -E ' (\\[awk\\]|/boot/bin/workrun)$' /tmp/stopped && \
    /sys/share/test/signal 490 390\n";

fn allow_snapshot() -> [Act; 5] {
    [
        Do(Step::Expect {
            tag: "dispd",
            text: "prompt on 6",
        }),
        pause(300),
        Do(Step::Secret(Protected("sumi-test-password\n"))),
        Do(Step::Expect {
            tag: "privd",
            text: "processes.list  for shelltest: granted (password)",
        }),
        pause(REST),
    ]
}

fn ask(line: &'static str) -> Vec<Act> {
    let mut acts = vec![
        pause(REST),
        key("sendkey meta_l-spc"),
        log(RUNNER),
        pause(2 * REST),
        Corner,
    ];
    // Start fresh each time, so that no rows from a previous question are available.
    acts.extend(click(SMALL.point(NAME)));
    acts.extend([
        pause(REST),
        key("sendkey ret"),
        pause(2 * REST),
        Do(Step::Type(line)),
        pause(REST),
        key("sendkey ret"),
    ]);
    acts
}

pub(super) fn walk() -> Vec<Act> {
    let heard = |text| {
        Do(Step::Expect {
            tag: "llmfake",
            text,
        })
    };
    let enter = |text, size| [Do(Step::Type(text)), log(size), log("retired launch")];
    let mut acts = ask("call work Orders");
    acts.extend([
        heard("answered a result, 7 tools, 5 results"),
        heard("an answer is over with file 6 on offer"),
        pause(2 * REST),
        See("worked", vec![Colour(SMALL.point(WORKED_SLIP), WELL)]),
        Corner,
    ]);
    acts.extend(click(SMALL.point(SAVE_WORKED)));
    acts.extend([
        Do(Step::Expect {
            tag: "dispd",
            text: BOX,
        }),
        pause(REST),
    ]);
    acts.extend(ends_the_box_at(
        "sendkey s",
        ["worked-saved", "worked-closed"],
        WORKED_SLIP,
    ));
    acts.extend(enter(TOTALS, "size=470x370 serial=1"));
    acts.extend(ask("call work-pipe Orders"));
    acts.extend([
        heard("answered a result, 7 tools, 5 results"),
        pause(2 * REST),
        key("sendkey esc"),
    ]);
    acts.extend(ask("call work-files Orders"));
    acts.extend([
        heard("answered a result, 7 tools, 6 results"),
        pause(2 * REST),
        key("sendkey esc"),
    ]);
    acts.extend(ask("call work-ever Orders"));
    acts.extend([
        heard("answered a result, 7 tools, 4 results"),
        pause(2 * REST),
        key("sendkey esc"),
        pause(REST),
    ]);
    acts.push(Do(Step::Type(CHECK)));
    acts.extend(allow_snapshot());
    acts.extend([log("size=480x380 serial=1"), log("retired launch")]);
    acts.extend([pause(REST), Do(Step::Type(WATCH))]);
    acts.extend(ask("call work-stop Orders"));
    acts.push(heard("answered a call, 7 tools, 3 results"));
    acts.extend(allow_snapshot());
    acts.extend([
        key("sendkey esc"),
        pause(REST),
        key("sendkey esc"),
        pause(REST),
        Do(Step::Type(STOPPED)),
    ]);
    acts.extend(allow_snapshot());
    acts.extend([log("size=490x390 serial=1"), log("retired launch")]);
    acts
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn totals_and_isolation_need_every_checkpoint() {
        let words = words(&SMALL, walk(), Path::new("shots"));
        let mut steps = steps(&words);
        steps.retain(|step| !matches!(step, Step::Within(_)));
        let lines = [
            "1.1  windowd  size=1280x65 serial=1",
            "1.2  llmfake  answered a result, 7 tools, 5 results",
            "1.3  llmfake  an answer is over with file 6 on offer",
            "1.4  dispd  protected review shown",
            "1.5  windowd  size=470x370 serial=1",
            "1.6  windowd  retired launch 5",
            "1.7  windowd  size=1280x65 serial=1",
            "1.8  llmfake  answered a result, 7 tools, 5 results",
            "2.1  windowd  size=1280x65 serial=1",
            "2.2  llmfake  answered a result, 7 tools, 6 results",
            "3.1  windowd  size=1280x65 serial=1",
            "3.2  llmfake  answered a result, 7 tools, 4 results",
            "3.21  dispd  prompt on 6",
            "3.22  privd  processes.list  for shelltest: granted (password)",
            "3.3  windowd  size=480x380 serial=1",
            "3.4  windowd  retired launch 6",
            "4.1  windowd  size=1280x65 serial=1",
            "4.2  llmfake  answered a call, 7 tools, 3 results",
            "4.21  dispd  prompt on 6",
            "4.22  privd  processes.list  for shelltest: granted (password)",
            "4.23  dispd  prompt on 6",
            "4.24  privd  processes.list  for shelltest: granted (password)",
            "4.3  windowd  size=490x390 serial=1",
            "4.4  windowd  retired launch 7",
        ];
        let run = |lines: &[&str]| crate::qemu::replay(&steps, &FAIL_ON, lines);
        assert_eq!(run(&lines), Ok(true));
        for n in 0..lines.len() {
            let mut fewer = lines.to_vec();
            fewer.remove(n);
            assert_ne!(run(&fewer), Ok(true), "missing {n}");
        }
    }
}
