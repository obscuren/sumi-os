//! The test account owns a short personal skill. Check exactly which
//! request carries its instructions, then change the file behind Kokoro.
use super::*;

// Keep the next free request number in this shell across openings of the panel.
const MAKE: &str = "\
    n=1; while test -e /tmp/asked/$n; do n=$((n+1)); done; \
    mkdir -p ~/.config/sumi/skills/test-note && \
    { echo '---'; echo 'name: test-note'; echo 'description: Format a handover note.'; \
    echo '---'; echo 'Use a short heading.'; } > ~/.config/sumi/skills/test-note/SKILL.md && \
    /sys/share/test/signal 530 430\n";

const CHECK_AND_CHANGE: &str = "\
    grep -q 'Format a handover note' /tmp/asked/$n && \
    ! grep -q 'Use a short heading' /tmp/asked/$n && \
    grep -q '^Personal skill test-note:' /tmp/asked/$((n+1)) && \
    grep -q '^Use a short heading' /tmp/asked/$((n+1)) && \
    test ! -e /tmp/asked/$((n+2)) && \
    echo 'Use the changed copy.' >> ~/.config/sumi/skills/test-note/SKILL.md && \
    /sys/share/test/signal 540 440\n";

const NOTHING_SENT: &str = "\
    test ! -e /tmp/asked/$((n+2)) && \
    ! grep -q 'Use the changed copy' /tmp/asked/[0-9]* && \
    /sys/share/test/signal 550 450\n";

fn heard(text: &'static str) -> Act {
    Do(Step::Expect {
        tag: "llmfake",
        text,
    })
}

pub(super) fn walk() -> Vec<Act> {
    let mut acts = vec![
        pause(REST),
        Do(Step::Type(MAKE)),
        log("size=530x430 serial=1"),
        log("retired launch"),
        pause(REST),
        Do(Step::Forbid {
            tag: "llmfake",
            text: "answered a ",
        }),
        key("sendkey meta_l-spc"),
        log(RUNNER),
        pause(2 * REST),
        Corner,
    ];
    // Begin a new conversation and open the last item in the name menu.
    acts.extend(click(SMALL.point(NAME)));
    acts.extend([pause(REST), key("sendkey ret"), pause(2 * REST)]);
    acts.extend(click(SMALL.point(NAME)));
    acts.extend([
        pause(REST),
        key("sendkey end"),
        key("sendkey ret"),
        heard("; Personal available"),
        pause(2 * REST),
        See("personal-off", vec![Colour(SMALL.point((10, 200)), SHEET)]),
        key("sendkey tab"),
        key("sendkey ret"),
        heard("; Personal review"),
        pause(2 * REST),
        See(
            "personal-review",
            vec![Colour(SMALL.point((10, 200)), SHEET)],
        ),
        key("sendkey tab"),
        key("sendkey ret"),
        heard("; Personal on"),
        pause(2 * REST),
        See("personal-on", vec![Colour(SMALL.point((10, 200)), SHEET)]),
        key("sendkey esc"),
        pause(REST),
        key("sendkey esc"),
        pause(REST),
        Do(Step::Allow {
            tag: "llmfake",
            text: "answered a ",
        }),
    ]);
    acts.extend(ask_fresh("call personal test-note"));
    acts.extend([
        heard("answered a call, 8 tools, 0 results"),
        heard("answered a result, 8 tools, 1 results"),
        heard("an answer is over after 1 step"),
        pause(REST),
        key("sendkey esc"),
        pause(REST),
        Do(Step::Type(CHECK_AND_CHANGE)),
        log("size=540x440 serial=1"),
        log("retired launch"),
        Do(Step::Forbid {
            tag: "llmfake",
            text: "answered a ",
        }),
    ]);
    acts.extend(ask_fresh("call personal test-note"));
    acts.extend([
        heard("; Personal expired"),
        pause(2 * REST),
        See(
            "personal-changed",
            vec![Colour(SMALL.point((10, 25)), SHEET)],
        ),
        key("sendkey esc"),
        pause(REST),
        Do(Step::Type(NOTHING_SENT)),
        log("size=550x450 serial=1"),
        log("retired launch"),
        Do(Step::Allow {
            tag: "llmfake",
            text: "answered a ",
        }),
    ]);
    acts
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_personal_review_and_a_changed_file_both_prevent_sends() {
        let words = words(&SMALL, walk(), Path::new("shots"));
        let mut steps = steps(&words);
        steps.retain(|step| !matches!(step, Step::Within(_)));
        let lines = [
            "1.1  windowd  size=530x430 serial=1",
            "1.2  windowd  retired launch 1",
            "1.3  windowd  size=1280x65 serial=1",
            "1.4  llmfake  kept what Kokoro shows; Skills open; Personal available",
            "1.5  llmfake  kept what Kokoro shows; Skills open; Personal review",
            "1.6  llmfake  kept what Kokoro shows; Skills open; Personal on",
            "1.7  windowd  size=1280x65 serial=2",
            "1.8  llmfake  answered a call, 8 tools, 0 results",
            "1.9  llmfake  answered a result, 8 tools, 1 results",
            "2.0  llmfake  an answer is over after 1 step",
            "2.1  windowd  size=540x440 serial=1",
            "2.2  windowd  retired launch 2",
            "2.3  windowd  size=1280x65 serial=3",
            "2.4  llmfake  kept what Kokoro shows; Personal expired",
            "2.5  windowd  size=550x450 serial=1",
            "2.6  windowd  retired launch 3",
        ];
        let run = |lines: &[&str]| crate::qemu::replay(&steps, &FAIL_ON, lines);
        assert_eq!(run(&lines), Ok(true));
        for n in 0..lines.len() {
            let mut fewer = lines.to_vec();
            fewer.remove(n);
            assert_ne!(run(&fewer), Ok(true), "{n}");
        }
        for at in [4, 13] {
            let mut leaked = lines.to_vec();
            leaked.insert(at, lines[7]);
            assert_ne!(run(&leaked), Ok(true));
        }
    }
}
