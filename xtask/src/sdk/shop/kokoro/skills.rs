//! The real catalogue is in the sealed system volume. Read one entry in a new
//! conversation and require the fake server to receive the requested steps.
use super::*;

// Inspect the sealed source, a request before any tool result and the requested body.
const CHECK: &str = "\
    grep -q '^name: tidy-a-folder$' /sys/share/skills/tidy-a-folder/SKILL.md && \
    grep -q '^name: totals-from-a-list$' /sys/share/skills/totals-from-a-list/SKILL.md && \
    grep -q 'tidy-a-folder' /tmp/asked/3 && \
    grep -q 'totals-from-a-list' /tmp/asked/3 && \
    ! grep -q 'Decide from the user' /tmp/asked/[0-9]* && \
    ! grep -q 'Check what the user has named' /tmp/asked/3 && \
    grep -q '^Sumi skill tidy-a-folder:' /tmp/asked/[0-9]* && \
    grep -q 'Check what the user has named' /tmp/asked/[0-9]* && \
    /sys/share/test/signal 500 400\n";

pub(super) fn walk() -> Vec<Act> {
    let heard = |text| {
        Do(Step::Expect {
            tag: "llmfake",
            text,
        })
    };
    let mut acts = ask_fresh("call skill tidy-a-folder");
    acts.extend([
        heard("answered a call, 8 tools, 0 results"),
        heard("answered a result, 8 tools, 1 results"),
        heard("an answer is over after 1 step"),
        pause(REST),
        See("skill-read", vec![Colour(SMALL.point((10, 200)), SHEET)]),
        Corner,
    ]);
    // The field and menu now sit below the answer in the expanded panel.
    acts.extend(click(SMALL.point((NAME.0, 186))));
    acts.extend([
        pause(REST),
        key("sendkey end"),
        key("sendkey ret"),
        heard("; Skills open; App skills available"),
        pause(2 * REST),
        See("skills", vec![Colour(SMALL.point((10, 200)), SHEET)]),
        key("sendkey esc"),
        pause(REST),
        key("sendkey esc"),
        pause(REST),
        Do(Step::Type(CHECK)),
        log("size=500x400 serial=1"),
        log("retired launch"),
    ]);
    acts
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_menu_moves_down_after_the_answer() {
        let clicks: Vec<_> = walk()
            .into_iter()
            .filter_map(|act| match act {
                Act::To(point) => Some(point),
                _ => None,
            })
            .collect();
        assert_eq!(clicks, [SMALL.point((80, 32)), SMALL.point((80, 186))]);
    }

    #[test]
    fn a_skill_needs_a_call_the_recipe_and_a_finished_answer() {
        let words = words(&SMALL, walk(), Path::new("shots"));
        let mut steps = steps(&words);
        steps.retain(|step| !matches!(step, Step::Within(_)));
        let lines = [
            "1.1  windowd  size=1280x65 serial=1",
            "1.2  llmfake  answered a call, 8 tools, 0 results",
            "1.3  llmfake  answered a result, 8 tools, 1 results",
            "1.4  llmfake  an answer is over after 1 step",
            "1.45  llmfake  kept what Kokoro shows; Skills open; App skills available",
            "1.5  windowd  size=500x400 serial=1",
            "1.6  windowd  retired launch 8",
        ];
        let run = |lines: &[&str]| crate::qemu::replay(&steps, &FAIL_ON, lines);
        assert_eq!(run(&lines), Ok(true));
        for n in 0..lines.len() {
            let mut fewer = lines.to_vec();
            fewer.remove(n);
            assert_ne!(run(&fewer), Ok(true));
        }
    }
}
