use vai::error::{TemplateError, TemplateErrorKind};
use vai::pattern::PatternErrorKind;
use vai::{SourceName, Template};

fn file() -> Vec<SourceName> {
    vec!["file".parse().unwrap()]
}

fn parse_error(words: &[&str]) -> (usize, usize, TemplateErrorKind) {
    let TemplateError {
        argument,
        offset,
        kind,
        ..
    } = Template::parse(words, &file()).unwrap_err();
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
    Template::parse(
        [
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
        ],
        &file(),
    )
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
    assert!(Template::parse(Vec::<String>::new(), &file()).is_ok());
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
    assert!(Template::parse(["%{**/target}", "%{*/*}"], &file()).is_ok());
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
        assert!(Template::parse([word], &file()).is_ok(), "{word}");
    }
}

#[test]
fn escaped_colons_stay_in_the_pattern() {
    for word in [
        r"%{a\:b}",
        r"%{key\:*}",
        "%{{a:b,c}}",
        "%{[:]}",
        r"%{file:x/k\:y}",
    ] {
        assert!(Template::parse([word], &file()).is_ok(), "{word}");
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

fn parse_with(words: &[&str], names: &[&str]) -> Result<Template, TemplateError> {
    let names: Vec<SourceName> = names.iter().map(|name| name.parse().unwrap()).collect();
    Template::parse(words, &names)
}

fn kind_at(words: &[&str], names: &[&str]) -> (usize, TemplateErrorKind) {
    let error = parse_with(words, names).unwrap_err();
    (error.offset, error.kind)
}

#[test]
fn a_named_source_must_be_declared() {
    assert!(parse_with(&["%{a:x}", "%{b:y/*|key}"], &["a", "b"]).is_ok());
    assert_eq!(
        kind_at(&["é%{c:x}"], &["a", "b"]),
        (4, TemplateErrorKind::UnknownSource("c".to_owned()))
    );
    assert_eq!(
        kind_at(&["%{x/y:z}"], &["a"]),
        (2, TemplateErrorKind::InvalidSourceName("x/y".to_owned()))
    );
}

#[test]
fn a_sourceless_pattern_needs_exactly_one_source() {
    assert!(parse_with(&["%{x}"], &["only"]).is_ok());
    for names in [&[][..], &["a", "b"][..]] {
        assert_eq!(
            kind_at(&["%{x}"], names),
            (
                2,
                TemplateErrorKind::MissingSource {
                    declared: names.len()
                }
            )
        );
    }
}

#[test]
fn pattern_offsets_follow_the_source_prefix() {
    assert_eq!(
        kind_at(&["é%{ab:x//y}"], &["ab"]),
        (
            9,
            TemplateErrorKind::Pattern(PatternErrorKind::EmptySegment)
        )
    );
    assert_eq!(
        kind_at(&["%{ab:x|key}"], &["ab"]),
        (5, TemplateErrorKind::KeyPatternWithoutWildcard)
    );
}

#[test]
fn inline_lists_reject_wildcards_bare_commas_and_keys() {
    for (word, offset, kind) in [
        ("%{lit:{a,*}}", 9, TemplateErrorKind::ListWildcard),
        ("%{lit:a?}", 7, TemplateErrorKind::ListWildcard),
        ("%{lit:[ab]}", 6, TemplateErrorKind::ListWildcard),
        ("%{lit:a,b}", 7, TemplateErrorKind::ListCommaOutsideGroup),
        ("%{lit:{a,b}|key}", 2, TemplateErrorKind::KeyOnList),
    ] {
        assert_eq!(kind_at(&[word], &[]), (offset, kind), "{word}");
    }
    assert!(parse_with(&[r"%{lit:{\*,\[}}"], &[]).is_ok());
}
