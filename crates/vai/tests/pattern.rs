use vai::pattern::{Pattern, PatternErrorKind};

fn at(source: &str, offset: usize, kind: PatternErrorKind) {
    let error = Pattern::parse(source).unwrap_err();
    assert_eq!((error.offset, error.kind), (offset, kind), "{source}");
}

#[test]
fn every_piece_parses_and_displays_as_written() {
    for source in [
        "a",
        "a.b.c",
        "*",
        "lib-*",
        "?",
        "a?c",
        "[abc]",
        "[!abc]",
        "[a-z0-9]",
        "[a-]",
        "{a,b}",
        "{a,{b,c}d}e",
        "{a,}",
        "**.name",
        "a.**.b",
        r"a\.b",
        r"\*\?\[\{\}\,\\",
        "[}]",
        "a,b",
        "é.ü",
    ] {
        assert_eq!(Pattern::parse(source).unwrap().to_string(), source);
    }
}

#[test]
fn equal_patterns_compare_equal() {
    assert_eq!(
        Pattern::parse("a.*").unwrap(),
        Pattern::parse("a.*").unwrap()
    );
    assert_ne!(
        Pattern::parse("a.*").unwrap(),
        Pattern::parse("a.?").unwrap()
    );
}

#[test]
fn empty_patterns_and_segments_are_rejected() {
    at("", 0, PatternErrorKind::EmptyPattern);
    at(".a", 0, PatternErrorKind::EmptySegment);
    at("a.", 2, PatternErrorKind::EmptySegment);
    at("a..b", 2, PatternErrorKind::EmptySegment);
}

#[test]
fn a_dot_inside_an_alternation_is_rejected() {
    at("{a.b,c}", 2, PatternErrorKind::DotInAlternation);
    at("{a,{b.c}}", 5, PatternErrorKind::DotInAlternation);
    Pattern::parse(r"{a\.b,c}").unwrap();
}

#[test]
fn unbalanced_braces_and_classes_are_rejected() {
    at("a{b", 1, PatternErrorKind::UnclosedAlternation);
    at("a}", 1, PatternErrorKind::UnmatchedBrace);
    at("{a,b", 0, PatternErrorKind::UnclosedAlternation);
    at("[abc", 0, PatternErrorKind::UnclosedClass);
    at("x[a-", 1, PatternErrorKind::UnclosedClass);
    at("[]", 0, PatternErrorKind::EmptyClass);
    at("[!]", 0, PatternErrorKind::EmptyClass);
    at("[z-a]", 1, PatternErrorKind::ReversedRange);
}

#[test]
fn a_trailing_backslash_is_rejected() {
    at(r"ab\", 2, PatternErrorKind::DanglingEscape);
}

#[test]
fn a_globstar_needs_a_following_segment_and_cannot_repeat() {
    at("a.**", 2, PatternErrorKind::TrailingGlobStar);
    at("**", 0, PatternErrorKind::TrailingGlobStar);
    at("**.**.a", 3, PatternErrorKind::AdjacentGlobStar);
    Pattern::parse("**.a.**.b").unwrap();
    Pattern::parse(r"a.\*\*").unwrap();
    Pattern::parse("a**").unwrap();
}

#[test]
fn offsets_count_bytes_after_multibyte_characters() {
    at("é.[", 3, PatternErrorKind::UnclosedClass);
    at("éé{", 4, PatternErrorKind::UnclosedAlternation);
}

#[test]
fn patterns_that_parse_to_the_same_segments_are_equal() {
    use std::collections::HashSet;
    let first = Pattern::parse("ab").unwrap();
    for source in ["ab", r"\a\b", r"a\b", r"\ab"] {
        assert_eq!(Pattern::parse(source).unwrap(), first, "{source}");
    }
    let set: HashSet<Pattern> = ["a.*", r"\a.*"]
        .iter()
        .map(|source| Pattern::parse(source).unwrap())
        .collect();
    assert_eq!(set.len(), 1);
    assert_eq!(Pattern::parse(r"\a.*").unwrap().to_string(), r"\a.*");
}

#[test]
fn escaped_wildcards_and_different_globs_stay_distinct() {
    for (left, right) in [
        (r"a.\*", "a.*"),
        (r"\*", "*"),
        (r"\?", "?"),
        ("{x,y}", "{y,x}"),
        ("a**", "*"),
    ] {
        assert_ne!(
            Pattern::parse(left).unwrap(),
            Pattern::parse(right).unwrap(),
            "{left} vs {right}"
        );
    }
}
