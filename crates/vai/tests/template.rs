use vai::Template;
use vai::error::{TemplateError, TemplateErrorKind};
use vai::pattern::PatternErrorKind;

fn parse_error(words: &[&str]) -> (usize, usize, TemplateErrorKind) {
    let TemplateError {
        argument,
        offset,
        kind,
        ..
    } = Template::parse(words).unwrap_err();
    (argument, offset, kind)
}

fn pattern(
    argument: usize,
    offset: usize,
    kind: PatternErrorKind,
) -> (usize, usize, TemplateErrorKind) {
    (argument, offset, TemplateErrorKind::Pattern(kind))
}

#[test]
fn a_well_formed_template_parses() {
    Template::parse([
        "echo",
        "%{target/*}",
        "%%{ok}",
        "a}b",
        "{\"a\":1}",
        "%{*}",
        "%{a,b}",
        "%{x/{a,{b,c}}}",
        "%{python3.11}",
        "%{a\\}b}",
        "%{[}]}",
        "%",
        "100%",
        "",
    ])
    .unwrap();
}

#[test]
fn an_unclosed_placeholder_reports_the_opener() {
    for (word, offset) in [
        ("pre%{abc", 3),
        ("%{a{b}", 0),
        ("é%{a", 2),
        ("%{a\\}", 0),
        ("%{[}", 0),
    ] {
        assert_eq!(
            parse_error(&[word]),
            (0, offset, TemplateErrorKind::UnclosedPlaceholder),
            "{word}"
        );
    }
}

#[test]
fn pattern_errors_report_offsets_in_the_word() {
    assert_eq!(
        parse_error(&["%{}"]),
        pattern(0, 2, PatternErrorKind::EmptyPattern)
    );
    assert_eq!(
        parse_error(&["x", "pre%{a//b}"]),
        pattern(1, 7, PatternErrorKind::EmptySegment)
    );
    assert_eq!(
        parse_error(&["%{**/a/**}"]),
        pattern(0, 7, PatternErrorKind::ManyGlobStars)
    );
    let (argument, offset, kind) = parse_error(&["é%{é/é[]}"]);
    assert_eq!((argument, offset), (0, 7));
    assert!(matches!(
        kind,
        TemplateErrorKind::Pattern(PatternErrorKind::Glob(_))
    ));
}

#[test]
fn an_error_after_an_earlier_placeholder_or_escape_keeps_its_offset() {
    assert_eq!(
        parse_error(&["%%{x} %{a} %{b//c}"]),
        pattern(0, 15, PatternErrorKind::EmptySegment)
    );
}

#[test]
fn an_empty_word_list_is_an_empty_template() {
    assert!(Template::parse(Vec::<String>::new()).is_ok());
}

#[test]
fn key_selectors_reject_patterns_without_exactly_one_wildcard() {
    for (word, kind) in [
        ("é%{name|key}", TemplateErrorKind::KeyPatternWithoutWildcard),
        ("é%{a/b|key}", TemplateErrorKind::KeyPatternWithoutWildcard),
        (
            "é%{*/?|key}",
            TemplateErrorKind::KeyPatternWithManyWildcards,
        ),
        ("é%{**/name|key}", TemplateErrorKind::KeyPatternWithGlobStar),
        (
            "é%{*/**/name|key}",
            TemplateErrorKind::KeyPatternWithGlobStar,
        ),
    ] {
        assert_eq!(parse_error(&["echo", word]), (1, 4, kind), "{word}");
    }
}

#[test]
fn value_selectors_accept_globstar_and_many_wildcards() {
    assert!(Template::parse(["%{**/target}", "%{*/*}"]).is_ok());
}

#[test]
fn only_key_is_a_modifier() {
    for (word, offset, modifier) in [
        ("%{a|value}", 4, "value"),
        ("%{a|}", 4, ""),
        ("é%{*|key|key}", 6, "key|key"),
        ("%{*|KEY}", 4, "KEY"),
    ] {
        assert_eq!(
            parse_error(&[word]),
            (
                0,
                offset,
                TemplateErrorKind::UnknownModifier(modifier.to_owned())
            ),
            "{word}"
        );
    }
}

#[test]
fn bars_that_are_escaped_or_nested_stay_in_the_pattern() {
    for word in [r"%{a\|key}", "%{{a,b|key}}", "%{[|]}", "%{x/{a,[|]}|key}"] {
        assert!(Template::parse([word]).is_ok(), "{word}");
    }
}

#[test]
fn other_colons_stay_in_the_pattern() {
    for word in ["%{a:b}", "%{key:*}", "%{kk:x}", "%{K:x}", "%{x/k:y}"] {
        assert!(Template::parse([word]).is_ok(), "{word}");
    }
}

#[test]
fn pattern_error_offsets_ignore_the_modifier() {
    assert_eq!(
        parse_error(&["echo", "é%{é//x|key}"]),
        pattern(1, 7, PatternErrorKind::EmptySegment)
    );
    assert_eq!(
        parse_error(&["%{|key}"]),
        pattern(0, 2, PatternErrorKind::EmptyPattern)
    );
    assert_eq!(
        parse_error(&["é%{**/x/**|key}"]),
        pattern(0, 9, PatternErrorKind::ManyGlobStars)
    );
}
