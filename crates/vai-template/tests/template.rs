use vai_template::Template;
use vai_template::error::{TemplateError, TemplateErrorKind};
use vai_template::pattern::PatternErrorKind;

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
        "%{file:target/*}",
        "%%{ok}",
        "a}b",
        "{\"a\":1}",
        "%{file:*}",
        "%{file:a,b}",
        "%{file:x/{a,{b,c}}}",
        "%{file:python3.11}",
        "%{file:a\\}b}",
        "%{file:[}]}",
        "%{a,b}",
        "%{a-{x,y},b}",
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
        parse_error(&["%{file:}"]),
        pattern(0, 7, PatternErrorKind::EmptyPattern)
    );
    assert_eq!(
        parse_error(&["x", "pre%{file:a//b}"]),
        pattern(1, 12, PatternErrorKind::EmptySegment)
    );
    assert_eq!(
        parse_error(&["%{file:**/a/**}"]),
        pattern(0, 12, PatternErrorKind::ManyGlobStars)
    );
    let (argument, offset, kind) = parse_error(&["é%{file:é/é[]}"]);
    assert_eq!((argument, offset), (0, 12));
    assert!(matches!(
        kind,
        TemplateErrorKind::Pattern(PatternErrorKind::Glob(_))
    ));
}

#[test]
fn an_error_after_an_earlier_placeholder_or_escape_keeps_its_offset() {
    assert_eq!(
        parse_error(&["%%{x} %{a,b} %{file:b//c}"]),
        pattern(0, 22, PatternErrorKind::EmptySegment)
    );
}

#[test]
fn an_empty_word_list_is_an_empty_template() {
    assert!(Template::parse(Vec::<String>::new()).is_ok());
}

#[test]
fn key_selectors_reject_patterns_without_exactly_one_wildcard() {
    for (word, kind) in [
        (
            "é%{file:name|key}",
            TemplateErrorKind::KeyPatternWithoutWildcard,
        ),
        (
            "é%{file:a/b|key}",
            TemplateErrorKind::KeyPatternWithoutWildcard,
        ),
        (
            "é%{file:*/?|key}",
            TemplateErrorKind::KeyPatternWithManyWildcards,
        ),
        (
            "é%{file:**/name|key}",
            TemplateErrorKind::KeyPatternWithGlobStar,
        ),
        (
            "é%{file:*/**/name|key}",
            TemplateErrorKind::KeyPatternWithGlobStar,
        ),
    ] {
        assert_eq!(parse_error(&["echo", word]), (1, 9, kind), "{word}");
    }
}

#[test]
fn value_selectors_accept_globstar_and_many_wildcards() {
    assert!(Template::parse(["%{file:**/target}", "%{file:*/*}"]).is_ok());
}

#[test]
fn only_key_is_a_modifier() {
    for (word, offset, modifier) in [
        ("%{file:a|value}", 9, "value"),
        ("%{file:a|}", 9, ""),
        ("é%{file:*|key|key}", 11, "key|key"),
        ("%{a,b|KEY}", 6, "KEY"),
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
    for word in [
        r"%{file:a\|key}",
        "%{file:{a,b|key}}",
        "%{file:[|]}",
        "%{file:x/{a,[|]}|key}",
        r"%{a\|b,c}",
    ] {
        assert!(Template::parse([word]).is_ok(), "{word}");
    }
}

#[test]
fn only_file_is_a_selector() {
    for (word, prefix) in [
        ("%{a:b}", "a"),
        ("%{File:x}", "File"),
        ("%{x/k:y}", "x/k"),
        ("%{http://a,b}", "http"),
        ("%{:x}", ""),
    ] {
        assert_eq!(
            parse_error(&[word]),
            (0, 2, TemplateErrorKind::UnknownSelector(prefix.to_owned())),
            "{word}"
        );
    }
}

#[test]
fn escaped_or_nested_colons_are_not_selectors() {
    for word in [
        r"%{file:a\:b}",
        "%{file:x/k:y}",
        r"%{http\://a,b}",
        "%{{a:b,c}}",
        "%{file:[:]}",
    ] {
        assert!(Template::parse([word]).is_ok(), "{word}");
    }
}

#[test]
fn pattern_error_offsets_ignore_the_modifier() {
    assert_eq!(
        parse_error(&["echo", "é%{file:é//x|key}"]),
        pattern(1, 12, PatternErrorKind::EmptySegment)
    );
    assert_eq!(
        parse_error(&["%{file:|key}"]),
        pattern(0, 7, PatternErrorKind::EmptyPattern)
    );
    assert_eq!(
        parse_error(&["é%{file:**/x/**|key}"]),
        pattern(0, 14, PatternErrorKind::ManyGlobStars)
    );
}

#[test]
fn an_inline_list_rejects_wildcards_single_values_and_keys() {
    for (word, offset, kind) in [
        ("%{target/*}", 9, TemplateErrorKind::ListWildcard),
        ("é%{a,b?}", 7, TemplateErrorKind::ListWildcard),
        ("%{[ab],c}", 2, TemplateErrorKind::ListWildcard),
        ("%{name}", 2, TemplateErrorKind::ListSingleValue),
        ("%{}", 2, TemplateErrorKind::ListSingleValue),
        ("%{{a}}", 2, TemplateErrorKind::ListSingleValue),
        ("%{a,b|key}", 2, TemplateErrorKind::KeyOnList),
    ] {
        assert_eq!(parse_error(&[word]), (0, offset, kind), "{word}");
    }
    assert!(Template::parse([r"%{\*,\[}", "%{a,}", "%{,}"]).is_ok());
}
