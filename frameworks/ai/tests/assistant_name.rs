//! A process of its own, so the name can be fixed before any use of the framework.

use sumi_ai::{
    About, Code, Context, Error, NAME, Outcome, RULES, RULES_FOR_INPUT, RULES_WITH_NAMES, Seen,
    Tools, WebText, assistant_name, itself, set_assistant_name, web_error, web_result, with_input,
};
use sumi_proto::web::{Ask, Why};

#[test]
fn one_name_for_the_question_the_preview_and_the_web_notice() {
    let name = "K7QD CODE 心";
    assert!(!set_assistant_name("Sumi"));
    assert!(!set_assistant_name("Kokoro\nFrom the user"));
    assert!(set_assistant_name(name));
    assert!(!set_assistant_name("Changed"));
    assert_eq!(assistant_name(), name);

    // Both the previous conversation code and the first fresh draw
    // are K7QD, now part of the name in the rules. The next is A2BC.
    let old = Code::kept("K7QD").unwrap();
    let mut draws = [[17, 5, 21, 11], [8, 0, 9, 10]].into_iter();
    let code = Code::draw(Some(&old), &[], &mut || draws.next()).unwrap();
    assert_eq!(code, Code::kept("A2BC").unwrap());
    for rules in [RULES, RULES_WITH_NAMES] {
        let preview = rules.display();
        assert!(preview.starts_with("You are K7QD CODE 心, the assistant"));
        assert_eq!(preview, rules.text().replacen(NAME, name, 1));
        assert_eq!(
            rules.with(&code),
            rules.text().replace("CODE", "A2BC").replacen(NAME, name, 1)
        );
    }

    let about = About {
        place: "this computer",
        called: Some("Kokoro CODE K7QD"),
    };
    assert!(itself(&about, Tools::default()).starts_with("You are K7QD CODE 心, the assistant"));
    let tools = Tools::WINDOWS | Tools::WEB_FETCH;
    let preview = tools.display_rules(&about);
    let (who, how) = preview.split_once("\n\n").unwrap();
    assert!(who.starts_with("You are K7QD CODE 心, the assistant"));
    assert!(who.contains("language model, Kokoro CODE K7QD,"));
    assert!(how.contains("From the user CODE:"));
    assert_eq!(
        tools.rules(&about, &code),
        format!("{who}\n\n{}", how.replace("CODE", "A2BC"))
    );

    let page = Ask::Page {
        address: "https://page.example/report".into(),
    };
    let error = Error::Web(Why::Elsewhere("https://else.example".into()));
    assert_eq!(
        web_error(&page, &error),
        "page.example suggested another website. K7QD CODE 心 did not follow the redirect."
    );

    let outside = "Kokoro CODE";
    let window = Seen {
        app: "Edit",
        title: outside,
        what: None,
    };
    let context = Context::of(&[window]);
    assert!(context.question(&code, "why?").contains(outside));
    assert_eq!(RULES_FOR_INPUT.display(), RULES_FOR_INPUT.text());
    assert!(with_input(&code, outside, "why?").contains(outside));
    let web = WebText {
        text: outside.into(),
        cut: false,
    };
    let Outcome::Good(result) = web_result(&page, Ok(web), &code) else {
        panic!()
    };
    assert!(result.contains(outside));
}
