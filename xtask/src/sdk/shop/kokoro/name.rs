//! Use the same name in a terminal and a new desktop session. The first
//! question after signing in already carries personal information.
use super::*;

// The first three requests came from ask, the panel and the model with tools.
// Give the disposable user a name and check the next invocation of ask.
const CHOOSE: &str = "\
    grep -q '^You are Kokoro, the assistant of Sumi' /tmp/asked/1 && \
    grep -q '^You are Kokoro, the assistant of this computer' /tmp/asked/2 && \
    grep -q '^You are Kokoro, the assistant of Sumi' /tmp/asked/3 && \
    mkdir -p ~/.config/sumi && echo 'name = \"Kiko\"' > ~/.config/sumi/assistant.toml && \
    ask hello && grep -q '^You are Kiko, the assistant of Sumi.*You have no tools here' /tmp/asked/[0-9]* && \
    /sys/share/test/signal 510 410\n";

const CHECK: &str = "\
    grep -q '^You are Kiko, the assistant of Sumi.*You can do what your tools do' /tmp/asked/[0-9]* && \
    /sys/share/test/signal 520 420\n";

pub(super) fn walk() -> Vec<Act> {
    let expect = |tag, text| Do(Step::Expect { tag, text });
    let mut acts = vec![
        pause(REST),
        Do(Step::Type(CHOOSE)),
        log("size=510x410 serial=1"),
        log("retired launch"),
        pause(REST),
        key("sendkey ctrl-alt-q"),
        expect("dispd", "protected form Confirm"),
        key("sendkey ret"),
        expect("logind", "desktop session 1 logout committed"),
        expect("logind", "desktop session 1 ended, job empty"),
        expect("dispd", "protected form Entry"),
        pause(REST),
        Do(Step::Type("shelltest\n")),
        Do(Step::Secret(Protected("sumi-test-password\n"))),
        expect("logind", "desktop session 2 verified"),
        log(crate::desktop::RUNNER_READY),
        key("sendkey meta_l-ret"),
        log(TERMINAL),
        pause(REST),
        // No window read and no prior approval. The review must explain
        // why every request needs a press. Refuse this one.
        Do(Step::Forbid {
            tag: "webfake",
            text: "request ",
        }),
        key("sendkey meta_l-spc"),
        log(RUNNER),
        pause(2 * REST),
        Do(Step::Type("call search Amsterdam")),
        pause(REST),
        key("sendkey ret"),
        expect("llmfake", "; Web asks again"),
        pause(2 * REST),
        See("chosen-name", vec![Colour(SMALL.point((10, 200)), SHEET)]),
        Corner,
    ];
    acts.extend(click(SMALL.point(web::DECLINE)));
    acts.extend([
        expect("llmfake", "; Web refused"),
        pause(2 * REST),
        key("sendkey esc"),
        pause(REST),
        Do(Step::Type(CHECK)),
        log("size=520x420 serial=1"),
        log("retired launch"),
    ]);
    acts
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_new_session_requires_a_private_review_and_no_web_traffic() {
        let words = words(&SMALL, walk(), Path::new("shots"));
        let mut steps = steps(&words);
        steps.retain(|step| !matches!(step, Step::Within(_)));
        let lines = [
            "1.1  windowd  size=510x410 serial=1",
            "1.2  windowd  retired launch 3",
            "1.3  dispd  protected form Confirm",
            "1.4  logind  desktop session 1 logout committed",
            "1.5  logind  desktop session 1 ended, job empty",
            "1.6  dispd  protected form Entry",
            "1.7  logind  desktop session 2 verified",
            "1.8  windowd  sheet shortcuts registered",
            "1.9  windowd  size=720x440 serial=1",
            "2.0  windowd  size=1280x65 serial=1",
            "2.1  llmfake  kept what Kokoro shows; Web asks again",
            "2.2  llmfake  kept what Kokoro shows; Web refused",
            "2.3  windowd  size=520x420 serial=1",
            "2.4  windowd  retired launch 7",
        ];
        let run = |lines: &[&str]| crate::qemu::replay(&steps, &FAIL_ON, lines);
        assert_eq!(run(&lines), Ok(true));
        let mut plain = lines;
        plain[10] = "2.1  llmfake  kept what Kokoro shows; Web asks";
        assert_ne!(run(&plain), Ok(true));
        let mut sent = lines.to_vec();
        sent.insert(11, "2.15  webfake  request 4");
        assert_ne!(run(&sent), Ok(true));
    }
}
