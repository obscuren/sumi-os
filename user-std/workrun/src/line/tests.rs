use super::*;
use crate::wire::ERROR_MAX;

#[test]
fn a_line_becomes_programs() {
    let line = read(r"awk -F'\t' '{print $1,$2}'|sort -t '\t' -k 2 -n -r | head -n 5").unwrap();
    let [awk, sort, head] = line.stages() else {
        panic!("expected three stages")
    };
    assert_eq!(awk.program, "awk");
    assert_eq!(awk.arguments, [r"-F\t", "{print $1,$2}"]);
    assert_eq!(sort.program, "sort");
    assert_eq!(sort.arguments, ["-t", r"\t", "-k", "2", "-n", "-r"]);
    assert_eq!(head.program, "head");
    assert_eq!(head.arguments, ["-n", "5"]);
}

// Checked with Fude's printf '%s\0' followed by each line, so the shell
// splits the words but none of the named programs runs.
#[test]
fn it_means_the_same_as_in_fude() {
    let examples: [(&str, &[&str]); 20] = [
        ("grep word", &["grep", "word"]),
        ("  wc -l\t ", &["wc", "-l"]),
        ("grep 'two words'", &["grep", "two words"]),
        (r#"grep "two words""#, &["grep", "two words"]),
        (r"grep two\ words", &["grep", "two words"]),
        (r#"grep foo' '"bar""#, &["grep", "foo bar"]),
        (r#"grep '' """#, &["grep", "", ""]),
        ("tr -d '[:digit:]'", &["tr", "-d", "[:digit:]"]),
        (
            r"sort -t '\t' -k 2 -n",
            &["sort", "-t", r"\t", "-k", "2", "-n"],
        ),
        (r"awk -F'\t' '{print $1}'", &["awk", r"-F\t", "{print $1}"]),
        (
            r"awk -v OFS='\t' '{print $2,$1}'",
            &["awk", "-v", r"OFS=\t", "{print $2,$1}"],
        ),
        (r#"grep "\"one\"""#, &["grep", r#""one""#]),
        (r#"grep "x\\y""#, &["grep", r"x\y"]),
        (r#"grep "x\ty""#, &["grep", r"x\ty"]),
        (r"grep x\|y", &["grep", "x|y"]),
        (r"grep 'can'\''t'", &["grep", "can't"]),
        ("grep '雪 だ'", &["grep", "雪 だ"]),
        ("tr 'a-z' 'A-Z'", &["tr", "a-z", "A-Z"]),
        ("g're'p 'a|b'", &["grep", "a|b"]),
        (r"grep \$3", &["grep", "$3"]),
    ];
    for (text, words) in examples {
        let line = read(text).unwrap();
        let [stage] = line.stages() else {
            panic!("expected one stage")
        };
        assert_eq!(stage.program, words[0]);
        assert_eq!(stage.arguments, &words[1..]);
    }
}

fn refusal(text: &str) -> String {
    let reason = read(text).err().expect("expected a refusal");
    assert!(!reason.is_empty() && reason.len() <= ERROR_MAX);
    reason
}

#[test]
fn what_is_refused_is_named() {
    for sign in "><;&`$*?[~()#{}".chars() {
        assert!(refusal(&format!("grep x{sign}")).contains(sign));
        assert_eq!(
            read(&format!("grep '{sign}'")).unwrap().stages()[0].arguments,
            [sign.to_string()]
        );
    }
    for text in [r#"awk "{print $1}""#, "awk $1"] {
        let why = refusal(text);
        assert!(why.contains('$') && why.contains("Put the awk program in single quotes."));
    }
    assert!(refusal("grep \"`wc`\"").contains('`'));
    for text in ["wc\nhead", "wc '\n'", "wc \"\n\"", "wc \\\n", "wc\r"] {
        assert!(refusal(text).contains("line"));
    }
    assert!(refusal("grep 'x\0y'").contains("NUL"));
}

#[test]
fn only_the_nine_names() {
    for name in [
        "awk", "cut", "grep", "head", "sort", "tail", "tr", "uniq", "wc",
    ] {
        assert_eq!(read(name).unwrap().stages()[0].program, name);
    }
    for name in ["/bin/awk", "grep/", "sed", "cat", "AWK"] {
        let why = refusal(&format!("head | {name}"));
        assert!(why.contains(&format!("There is no {name} here.")));
        assert!(why.contains(&PROGRAMS.join(", ")));
    }
    refusal(&"字".repeat(LINE / 3));
}

#[test]
fn a_stage_needs_a_name_and_whole_words() {
    for text in [
        "",
        " \t",
        "'' wc",
        "| wc",
        "wc | ",
        "wc || head",
        "wc | |head",
        "wc '",
        "wc \"",
        "wc \\",
        "wc \"x\\",
    ] {
        refusal(text);
    }
}

#[test]
fn nine_programs_are_too_many() {
    assert_eq!(read(&["wc"; 8].join("|")).unwrap().stages().len(), 8);
    assert!(refusal(&["wc"; 9].join("|")).contains('8'));
}

#[test]
fn the_limit_is_in_bytes() {
    let text = format!("grep x{}", "é".repeat(2045));
    assert_eq!(text.len(), 4096);
    assert!(read(&text).is_ok());
    assert!(refusal(&(text + " ")).contains("4096"));
}

#[test]
fn random_text_never_panics() {
    let mut seed = 41_u32;
    let alphabet = [
        '雪', '\t', '\\', '\'', '"', 'a', ' ', 'b', '|', '$', '\n', '>', '\0',
    ];
    for n in 0..2048 {
        let mut text = String::from("grep ");
        for _ in 0..n % 96 {
            seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
            text.push(alphabet[seed as usize % alphabet.len()]);
        }
        match read(&text) {
            Ok(line) => assert!((1..=STAGES).contains(&line.stages().len())),
            Err(error) => assert!(!error.is_empty() && error.len() <= ERROR_MAX),
        }
    }
}
