//! Follow the installed Print Shop bundle through a successful look, then
//! through a separate skill call. Neither operation grants access to the web.
use super::*;

const START: &str = "\
    n=1; while test -e /tmp/asked/$n; do n=$((n+1)); done; \
    test -f ~/applications/Shop.app/skills/order-note/SKILL.md && \
    /sys/share/test/signal 560 460\n";

const CHECK: &str = "\
    ! grep -q 'order-note' /tmp/asked/$n /tmp/asked/$((n+1)) && \
    ! grep -q 'Brief about the selected orders' /tmp/asked/$n /tmp/asked/$((n+1)) && \
    grep -q '^app recipe r-' /tmp/asked/$((n+2)) && \
    grep -q 'Brief about the selected orders' /tmp/asked/$((n+2)) && \
    ! grep -q 'Explain the order numbers' /tmp/asked/$n /tmp/asked/$((n+1)) /tmp/asked/$((n+2)) && \
    grep -q 'Explain the order numbers' /tmp/asked/$((n+3)) && \
    test ! -e /tmp/asked/$((n+4)) && \
    /sys/share/test/signal 570 470\n";

pub(super) fn walk() -> Vec<Act> {
    let heard = |text| {
        Do(Step::Expect {
            tag: "llmfake",
            text,
        })
    };
    let mut acts = vec![
        pause(REST),
        Do(Step::Type(START)),
        log("size=560x460 serial=1"),
        log("retired launch"),
        Do(Step::Forbid {
            tag: "webfake",
            text: "request ",
        }),
    ];
    acts.extend(ask_fresh("call bundle Orders"));
    acts.extend([
        heard("answered a call, 8 tools, 0 results"),
        heard("answered a call, 8 tools, 1 results"),
        heard("answered a call, 8 tools, 2 results"),
        heard("answered a result, 8 tools, 3 results"),
        heard("an answer is over after 3 steps"),
        pause(REST),
        See(
            "app-skill-read",
            vec![Colour(SMALL.point((10, 200)), SHEET)],
        ),
        key("sendkey esc"),
        pause(REST),
        Do(Step::Type(CHECK)),
        log("size=570x470 serial=1"),
        log("retired launch"),
        Do(Step::Allow {
            tag: "webfake",
            text: "request ",
        }),
    ]);
    acts
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn need_the_bundle_and_all_three_steps_without_a_web_request() {
        let words = words(&SMALL, walk(), Path::new("shots"));
        let mut steps = steps(&words);
        steps.retain(|step| !matches!(step, Step::Within(_)));
        let lines = [
            "1.1  windowd  size=560x460 serial=1",
            "1.2  windowd  retired launch 1",
            "1.3  windowd  size=1280x65 serial=1",
            "1.4  llmfake  answered a call, 8 tools, 0 results",
            "1.5  llmfake  answered a call, 8 tools, 1 results",
            "1.6  llmfake  answered a call, 8 tools, 2 results",
            "1.7  llmfake  answered a result, 8 tools, 3 results",
            "1.8  llmfake  an answer is over after 3 steps",
            "1.9  windowd  size=570x470 serial=1",
            "2.0  windowd  retired launch 2",
        ];
        let run = |lines: &[&str]| crate::qemu::replay(&steps, &FAIL_ON, lines);
        assert_eq!(run(&lines), Ok(true));
        for n in 0..lines.len() {
            let mut fewer = lines.to_vec();
            fewer.remove(n);
            assert_ne!(run(&fewer), Ok(true), "{n}");
        }
        let mut leaked = lines.to_vec();
        leaked.insert(6, "1.65  webfake  request 1");
        assert_ne!(run(&leaked), Ok(true));
    }
}
