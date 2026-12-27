//! Search and follow one result, cancel a later fetch, then read window
//! names. From that point even one more request needs a new press.

use super::*;

const QUERY: &str = "call search Amsterdam";
const SLOW: &str = "call fetch https://page.example/slow";
const PRIVATE: &str = "call fetch https://page.example/b";
const SEND: (i32, i32) = (55, 132);
pub(super) const DECLINE: (i32, i32) = (106, 132);
const CHECK: &str = "\
grep '^GET /html/?q=Amsterdam HTTP/1.1' /tmp/web/1 && \
grep '^Host: html.duckduckgo.com' /tmp/web/1 && \
grep '^GET /a HTTP/1.1' /tmp/web/2 && grep '^Host: page.example' /tmp/web/2 && \
grep '^GET /slow HTTP/1.1' /tmp/web/3 && test ! -e /tmp/web/4 && \
grep 'no network service.*2 steps. Asked html.duckduckgo.com, page.example. Nothing was changed.' /tmp/asked/shown && \
grep '12 .*C with showers' /tmp/asked/[0-9]* && \
grep 'Web asks again' /tmp/asked/shown && grep 'Web refused' /tmp/asked/shown && \
/sys/share/test/signal 460 360\n";

fn expect(tag: &'static str, text: &'static str) -> Act {
    Do(Step::Expect { tag, text })
}

/// Start after the five CSV offers, back at the terminal. Close and reopen
/// between questions so keyboard focus is always in the question field.
pub(super) fn walk() -> Vec<Act> {
    let at = |point| SMALL.point(point);
    let next = |text| {
        [
            pause(REST),
            key("sendkey esc"),
            pause(REST),
            key("sendkey meta_l-spc"),
            log(RUNNER),
            pause(2 * REST),
            Do(Step::Type(text)),
            pause(REST),
            key("sendkey ret"),
        ]
    };
    let mut acts = vec![
        Do(Step::Await {
            tag: "webd",
            text: "webd: loopback check only",
        }),
        Do(Step::Await {
            tag: "webfake",
            text: "webfake: ready",
        }),
        Do(Step::Forbid {
            tag: "webfake",
            text: "request ",
        }),
        pause(REST),
        key("sendkey meta_l-spc"),
        log(RUNNER),
        pause(2 * REST),
        Corner,
    ];
    // New conversation is the first command in the Kokoro menu.
    acts.extend(click(at(NAME)));
    acts.extend([
        pause(REST),
        key("sendkey ret"),
        pause(2 * REST),
        Do(Step::Type(QUERY)),
        pause(REST),
        key("sendkey ret 3000"),
        expect("llmfake", "; Web asks"),
        pause(HELD + REST),
        See("web-first", vec![Colour(at((10, 200)), SHEET)]),
        Corner,
        Do(Step::Allow {
            tag: "webfake",
            text: "request ",
        }),
    ]);
    acts.extend(click(at(SEND)));
    acts.extend([
        expect("webfake", "request 1"),
        expect("webfake", "request 2"),
        expect("llmfake", "an answer is over after 2 steps"),
        pause(REST),
        See("web-result", vec![Colour(at((10, 200)), SHEET)]),
    ]);
    // This call needs no new approval. The server waits for a disconnect.
    acts.extend(next(SLOW));
    acts.extend([
        expect("webfake", "request 3"),
        key("sendkey esc"),
        expect("webfake", "left before answer"),
        Do(Step::Forbid {
            tag: "webfake",
            text: "request ",
        }),
    ]);
    acts.extend(next(CALL));
    acts.push(expect("llmfake", "an answer is over after 1 step"));
    acts.extend(next(PRIVATE));
    acts.extend([
        expect("llmfake", "; Web asks again"),
        pause(2 * REST),
        See("web-private", vec![Colour(at((10, 200)), SHEET)]),
        Corner,
    ]);
    acts.extend(click(at(DECLINE)));
    acts.extend([
        expect("llmfake", "; Web refused"),
        pause(2 * REST),
        key("sendkey esc"),
        pause(REST),
        Do(Step::Type(CHECK)),
        log("size=460x360 serial=1"),
        log("retired launch"),
    ]);
    acts
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn search_then_fetch_then_a_private_refusal() {
        let words = words(&SMALL, walk(), Path::new("shots"));
        let mut steps = steps(&words);
        steps.retain(|step| !matches!(step, Step::Within(_)));
        let lines = [
            "1.1  webd  webd: loopback check only",
            "1.2  webfake  webfake: ready",
            "2.1  windowd  size=1280x65 serial=1",
            "3.1  llmfake  kept what Kokoro shows; Web asks",
            "4.1  webfake  webfake: request 1",
            "5.1  webfake  webfake: request 2",
            "6.1  llmfake  kept what Kokoro shows; Web answered; an answer is over after 2 steps",
            "7.1  windowd  size=1280x65 serial=2",
            "7.2  webfake  webfake: request 3",
            "7.3  webfake  webfake: left before answer",
            "8.1  windowd  size=1280x65 serial=3",
            "8.2  llmfake  kept what Kokoro shows; an answer is over after 1 step",
            "9.1  windowd  size=1280x65 serial=4",
            "9.2  llmfake  kept what Kokoro shows; Web asks again",
            "9.3  llmfake  kept what Kokoro shows; Web refused",
            "9.4  windowd  size=460x360 serial=1",
            "9.5  windowd  retired launch 5",
        ];
        let run = |lines: &[&str]| crate::qemu::replay(&steps, &FAIL_ON, lines);
        assert_eq!(run(&lines), Ok(true));
        for n in 0..lines.len() {
            let mut fewer = lines.to_vec();
            fewer.remove(n);
            assert_ne!(run(&fewer), Ok(true), "missing {n}");
        }
        for at in [3, 13, 14, 15] {
            let mut extra = lines.to_vec();
            extra.insert(at, "3.0  webfake  webfake: request 4");
            assert!(run(&extra).is_err());
        }
        for marker in ["Web asks", "Web asks again", "Web refused"] {
            assert!(include_str!("../../../../../user-std/kokoro/src/window.rs").contains(marker));
            assert!(include_str!("../../../../../user-std/llmfake/src/lib.rs").contains(marker));
        }
    }
}
