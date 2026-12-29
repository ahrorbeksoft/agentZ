//! Dictator's `DictationVocabularyTests`, for terms as Settings keeps them.

use super::*;

fn pair(heard: &str, written: &str) -> DictationTerm {
    DictationTerm {
        written: written.to_string(),
        heard: vec![heard.to_string()],
    }
}

fn word(written: &str) -> DictationTerm {
    DictationTerm {
        written: written.to_string(),
        heard: Vec::new(),
    }
}

fn fixture() -> Vec<DictationTerm> {
    vec![
        word("HLTB"),
        word("CLAUDE.md"),
        pair("блунвор", "Lanivor"),
        pair("порт 3", "worktree"),
        pair("Glab", "glab"),
        pair("OlmaBok", "OlmaBek"),
        pair("холом 2-бит", "HLTB"),
    ]
}

fn rejected_lines(vocabulary: &Vocabulary) -> Vec<&str> {
    vocabulary
        .rejected
        .iter()
        .map(|(line, _)| line.as_str())
        .collect()
}

fn rejected(pairs: &[(&str, &str)], terms: &[&str]) -> Vec<String> {
    let entries: Vec<DictationTerm> = terms
        .iter()
        .map(|term| word(term))
        .chain(pairs.iter().map(|(heard, written)| pair(heard, written)))
        .collect();
    Vocabulary::new(&entries)
        .rejected
        .into_iter()
        .map(|(line, _)| line)
        .collect()
}

/// Dictator's `holdBack`: what's left of `stable` once the held words are dropped.
fn hold_back(vocabulary: &Vocabulary, stable: &str) -> String {
    let held = vocabulary.hold_back(stable);
    if held == 0 {
        return stable.to_string();
    }
    let words: Vec<&str> = stable.split_whitespace().collect();
    words[..words.len() - held].join(" ")
}

#[test]
fn conflicts_are_rejected() {
    assert!(Vocabulary::new(&fixture()).rejected.is_empty());
    assert_eq!(rejected(&[("a", "b"), ("b", "c")], &[]), ["b"]);
    assert_eq!(rejected(&[("a", "b"), ("b", "a")], &[]), ["a", "b"]);
    assert_eq!(rejected(&[("x", "1"), ("X", "2")], &[]), ["X"]);
    assert_eq!(
        rejected(
            &[("клод код", "Claude Code"), ("код ревью", "code review")],
            &[]
        ),
        ["код ревью"]
    );
    assert_eq!(rejected(&[("ха ха", "haha")], &[]), ["ха ха"]);
    assert_eq!(rejected(&[("лаб", "lab")], &["гит лаб"]), ["гит лаб"]);
    assert_eq!(
        rejected(
            &[("клод", "Claude Code"), ("код ревью", "code review")],
            &[]
        ),
        ["код ревью"]
    );
    assert_eq!(
        rejected(&[("клод", "Claude Code")], &["code review"]),
        ["code review"]
    );
    assert_eq!(rejected(&[("b", "D"), ("c b", "d")], &[]), ["c b"]);
    assert!(
        rejected(
            &[("claude", "Claude"), ("claude code", "Claude Code")],
            &["Claude"]
        )
        .is_empty()
    );
    assert!(rejected(&[("claude", "Claude Code")], &[]).is_empty());
    let mut extended = fixture();
    extended.extend([
        pair("клод", "Claude Code"),
        pair("эй ай", "AI"),
        pair("гит", "git"),
    ]);
    assert!(Vocabulary::new(&extended).rejected.is_empty());
}

#[test]
fn limits() {
    let lines: Vec<DictationTerm> = (0..301)
        .map(|index| word(&format!("term{index}")))
        .collect();
    let capped = Vocabulary::new(&lines);
    assert_eq!(rejected_lines(&capped), ["term300"]);
    assert_eq!(capped.rejected[0].1, Rejection::Lines);
    assert_eq!(validate(&lines).terms.len(), 300);
    assert_eq!(capped.hints.len(), 100);
    let wide = Vocabulary::new(&[
        pair("один два три четыре пять шесть", "6"),
        pair("один два три четыре пять", "5"),
        word("раз два три четыре пять шесть"),
    ]);
    assert_eq!(
        rejected_lines(&wide),
        [
            "раз два три четыре пять шесть",
            "один два три четыре пять шесть"
        ]
    );
    let long = "x".repeat(101);
    assert_eq!(
        Vocabulary::new(&[word(&long)]).rejected,
        [(long, Rejection::Length)]
    );
    assert_eq!(
        Vocabulary::new(&[word("  ")]).rejected,
        [("  ".to_string(), Rejection::Empty)]
    );
}

#[test]
fn a_term_with_several_spellings_is_a_line_each() {
    let vocabulary = Vocabulary::new(&[DictationTerm {
        written: "agentZ".into(),
        heard: vec!["agent z".into(), "agent zed".into()],
    }]);
    assert!(vocabulary.rejected.is_empty());
    assert_eq!(
        vocabulary.apply("open agent z and agent zed"),
        "open agentZ and agentZ"
    );
    assert_eq!(vocabulary.apply("open agentz"), "open agentZ");
    assert_eq!(vocabulary.hints, ["agentZ"]);
}

#[test]
fn hints_and_emptiness() {
    let entries = [word("T1"), pair("т два", "T2"), word("T2"), pair("з", "Z")];
    let vocabulary = Vocabulary::new(&entries);
    assert_eq!(validate(&entries).terms, ["T1", "T2"]);
    assert!(vocabulary.rejected.is_empty());
    assert_eq!(vocabulary.hints, ["T1", "T2", "Z"]);
    assert!(!vocabulary.table.is_empty());
    assert!(Vocabulary::new(&[]).table.is_empty());
    assert!(Vocabulary::new(&[]).hints.is_empty());
}

/// Each spelling is compared with those it shares a word with, not with all the others, which
/// for 200 pairs would be 40,000 times over.
#[test]
fn building_300_lines_compares_few_of_them() {
    let mut entries: Vec<DictationTerm> = (0..100)
        .map(|index| word(&format!("term{index}")))
        .collect();
    entries.extend((0..200).map(|index| {
        pair(
            &format!("слово{index} хвост{index}"),
            &format!("Word{index} Tail{index}"),
        )
    }));
    let before = COMPARISONS.with(std::cell::Cell::get);
    let vocabulary = Vocabulary::new(&entries);
    let compared = COMPARISONS.with(std::cell::Cell::get) - before;
    assert!(vocabulary.rejected.is_empty());
    assert_eq!(validate(&entries).terms.len(), 100);
    assert!(compared < 10 * entries.len(), "{compared} comparisons");
}

#[test]
fn applies_the_fixture() {
    let vocabulary = Vocabulary::new(&fixture());
    assert_eq!(
        vocabulary.apply("Блунвор открыл. Порт 3 через Glab, Secret OlmaBok, время через HLTB."),
        "Lanivor открыл. Worktree через glab, Secret OlmaBek, время через HLTB."
    );
}

#[test]
fn only_whole_words() {
    let vocabulary = Vocabulary::new(&fixture());
    assert_eq!(vocabulary.apply("Портал 3 блунворый"), "Портал 3 блунворый");
}

#[test]
fn longest_first() {
    let vocabulary =
        Vocabulary::new(&[pair("claude", "Claude"), pair("claude code", "Claude Code")]);
    assert_eq!(
        vocabulary.apply("claude code и claude"),
        "Claude Code и Claude"
    );
    assert!(vocabulary.rejected.is_empty());
    let with_term = Vocabulary::new(&[word("Claude"), pair("claude code", "Claude Code")]);
    assert!(with_term.rejected.is_empty());
    assert_eq!(
        with_term.apply("claude code и Claude"),
        "Claude Code и Claude"
    );
}

#[test]
fn written_words_are_kept() {
    let vocabulary = Vocabulary::new(&[pair("claude", "Claude Code")]);
    assert_eq!(vocabulary.apply("claude"), "Claude Code");
    assert_eq!(vocabulary.apply("Claude Code"), "Claude Code");
    assert_eq!(
        vocabulary.apply(&vocabulary.apply("claude code")),
        "Claude Code"
    );
}

#[test]
fn boundaries_and_case() {
    let mut entries = fixture();
    entries.extend([
        pair("клод", "Claude Code"),
        pair("эй ай", "AI"),
        pair("гит", "git"),
    ]);
    let vocabulary = Vocabulary::new(&entries);
    for text in [
        "порт 3.5",
        "порт 3,5",
        "порт 3-й",
        "https://x.com/порт 3/a",
        "сайт порт 3.ru",
        "клод.ai",
        "клод-бот",
        "клод@x.ru",
        "@клод",
        "порт\n3",
    ] {
        assert_eq!(vocabulary.apply(text), text);
    }
    assert_eq!(vocabulary.apply("порт 3."), "worktree.");
    assert_eq!(vocabulary.apply("(порт 3)"), "(worktree)");
    assert_eq!(vocabulary.apply("«порт 3»"), "«worktree»");
    assert_eq!(
        vocabulary.apply("версия 2.0. Порт 3 открыт"),
        "версия 2.0. Worktree открыт"
    );
    assert_eq!(vocabulary.apply("холом  2-бит"), "HLTB");
    assert_eq!(vocabulary.apply("ПОРТ 3"), "Worktree");
    assert_eq!(
        vocabulary.apply("Done. Гит is ready. ГИТ"),
        "Done. Git is ready. Git"
    );
    assert_eq!(
        vocabulary.apply(&vocabulary.apply("Done. Гит is ready. ГИТ")),
        "Done. Git is ready. Git"
    );
}

#[test]
fn combining_marks_and_joiners_belong_to_the_word() {
    let vocabulary = Vocabulary::new(&[pair("राम", "Ram"), pair("خواهم", "X"), pair("гит", "git")]);
    assert_eq!(vocabulary.apply("राम और"), "Ram और");
    assert_eq!(vocabulary.apply("रामायण"), "रामायण");
    assert_eq!(vocabulary.apply("می\u{200C}خواهم"), "می\u{200C}خواهم");
    assert_eq!(vocabulary.apply("خواهم"), "X");
    assert_eq!(vocabulary.apply("гит\u{301}"), "гит\u{301}");
    assert_eq!(vocabulary.apply("гит"), "git");
}

#[test]
fn an_empty_vocabulary_changes_nothing() {
    let text = "Строка с\nпереводом   и эмодзи 🎙️ и «порт 3»";
    assert_eq!(Vocabulary::new(&[]).apply(text), text);
}

#[test]
fn text_around_terms_and_replacements_is_kept() {
    let vocabulary = Vocabulary::new(&[word("paint sample"), pair("temp sample", "reading")]);
    assert!(vocabulary.rejected.is_empty());
    let unchanged = "Cafe\u{301} and PAINT SAMPLE.\tPaint Sample.";
    assert_eq!(vocabulary.apply(unchanged), unchanged);
    assert_eq!(
        vocabulary.apply("Cafe\u{301} and PAINT SAMPLE.\tTemp sample next. Paint Sample."),
        "Cafe\u{301} and PAINT SAMPLE.\tReading next. Paint Sample."
    );
}

#[test]
fn plain_terms_keep_the_spelling_and_spacing() {
    let vocabulary = Vocabulary::new(&[word("café"), word("paint sample")]);
    let text = " CAFe\u{301}, PAINT\tSAMPLE ";
    assert_eq!(vocabulary.apply(text), text);
    assert_eq!(hold_back(&vocabulary, "choose  paint"), "choose");
}

#[test]
fn rejected_spellings_leave_the_terms_as_hints() {
    let long = "x".repeat(MAXIMUM_LENGTH + 1);
    let vocabulary = Vocabulary::new(&[word("Café"), word("paint sample"), pair(&long, "ignored")]);
    assert_eq!(vocabulary.hints, ["Café", "paint sample"]);
    assert_eq!(vocabulary.rejected, [(long, Rejection::Length)]);
    let heard = "CAFE\u{301} and PAINT\tSAMPLE";
    assert_eq!(vocabulary.apply(heard), heard);
}

#[test]
fn holds_back_the_start_of_a_phrase() {
    let vocabulary = Vocabulary::new(&fixture());
    assert_eq!(
        hold_back(&vocabulary, "Блунвор открыл. Порт"),
        "Блунвор открыл."
    );
    assert_eq!(hold_back(&vocabulary, "Порт открыт"), "Порт открыт");
    assert_eq!(
        hold_back(&Vocabulary::new(&[pair("claude", "Claude Code")]), "claude"),
        ""
    );
    assert_eq!(hold_back(&Vocabulary::new(&[]), "Порт"), "Порт");

    let punctuated = Vocabulary::new(&[pair("ну, да", "ага"), pair("порт 3", "worktree")]);
    assert_eq!(hold_back(&punctuated, "он сказал ну,"), "он сказал");
    assert_eq!(hold_back(&punctuated, "открыл. Порт"), "открыл.");

    let indexed = Vocabulary::new(&[word("project branch green"), word("project, branch blue")]);
    assert_eq!(hold_back(&indexed, "choose  Project."), "choose");
    assert_eq!(hold_back(&indexed, "choose  Project, branch"), "choose");
    assert_eq!(
        hold_back(&indexed, "choose  Project. branch"),
        "choose  Project. branch"
    );
    assert_eq!(hold_back(&indexed, "choose  Project branch"), "choose");
    assert_eq!(
        hold_back(&indexed, "choose  Project noise"),
        "choose  Project noise"
    );

    let long = Vocabulary::new(&[word("one two three four five"), word("three four six")]);
    let prefix = "first\tsecond  ".repeat(40);
    let squeezed = prefix.split_whitespace().collect::<Vec<_>>().join(" ");
    assert_eq!(
        hold_back(&long, &format!("{prefix}One\u{2003}two three FOUR\r\n")),
        squeezed
    );
    let complete = format!("{prefix}One two three four five\t");
    assert_eq!(hold_back(&long, &complete), complete);
}

/// The words shown as a dictation comes in, a word at a time, end as the final text does.
#[test]
fn the_parts_shown_end_as_the_final_text() {
    let cases = [
        (
            vec![pair("ну, да", "ага")],
            "он сказал ну, да конечно",
            "он сказал ага конечно",
        ),
        (
            vec![pair("next. js", "Next.js")],
            "открой next. js сейчас",
            "открой Next.js сейчас",
        ),
        (
            vec![pair("си# код", "C# code")],
            "пиши си# код тут",
            "пиши C# code тут",
        ),
        (
            vec![pair("claude", "Claude Code")],
            "claude code is here",
            "Claude Code is here",
        ),
        (fixture(), "Порт 3 через Glab", "Worktree через glab"),
    ];
    for (entries, final_text, expected) in cases {
        let vocabulary = Vocabulary::new(&entries);
        let words: Vec<&str> = final_text.split(' ').collect();
        for count in 1..=words.len() {
            let committed = words[..count].join(" ");
            let (shown, held) = vocabulary.apply_parts(&committed, "");
            let joined = [shown, held]
                .into_iter()
                .filter(|part| !part.is_empty())
                .collect::<Vec<_>>()
                .join(" ");
            assert_eq!(joined, vocabulary.apply(&committed), "{committed}");
        }
        assert_eq!(vocabulary.apply(final_text), expected);
    }
}

#[test]
fn a_lower_case_term_gets_a_capital_starting_a_sentence() {
    let vocabulary = Vocabulary::new(&[pair("glab", "glab"), pair("k eight s", "k8s")]);
    assert_eq!(vocabulary.apply("Glab is here"), "Glab is here");
    assert_eq!(
        vocabulary.apply("K eight s runs. so does k eight s"),
        "K8s runs. so does k8s"
    );
    assert_eq!(vocabulary.apply("run\n  K eight s"), "run\n  K8s");
    assert_eq!(vocabulary.apply(" K eight s"), " k8s");
}
