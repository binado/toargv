use vai_template::pattern::{Pattern, PatternErrorKind};

fn at(source: &str, offset: usize, kind: PatternErrorKind) {
    let error = Pattern::parse(source).unwrap_err();
    assert_eq!((error.offset, error.kind), (offset, kind), "{source}");
}

/// The segment at `offset` is not a valid glob.
fn invalid_glob(source: &str, offset: usize) {
    let error = Pattern::parse(source).unwrap_err();
    assert_eq!(error.offset, offset, "{source}");
    assert!(
        matches!(error.kind, PatternErrorKind::Glob(_)),
        "{source}: {:?}",
        error.kind
    );
}

#[test]
fn every_piece_parses_and_displays_as_written() {
    for source in [
        "a",
        "a/b/c",
        "*",
        "lib-*",
        "?",
        "a?c",
        "[abc]",
        "[!abc]",
        "[^abc]",
        "[a-z0-9]",
        "[[:alpha:]]",
        "[a-]",
        "{a,b}",
        "{a,{b,c}d}e",
        "{a,}",
        "**/name",
        "a/**/b",
        "python3.11",
        r"\*\?\[\{\}\,\\",
        "[}]",
        "a,b",
        "é/ü",
    ] {
        assert_eq!(Pattern::parse(source).unwrap().to_string(), source);
    }
}

#[test]
fn equal_patterns_compare_equal() {
    assert_eq!(
        Pattern::parse("a/*").unwrap(),
        Pattern::parse("a/*").unwrap()
    );
    assert_ne!(
        Pattern::parse("a/*").unwrap(),
        Pattern::parse("a/?").unwrap()
    );
}

#[test]
fn empty_patterns_and_segments_are_rejected() {
    at("", 0, PatternErrorKind::EmptyPattern);
    at("/a", 0, PatternErrorKind::EmptySegment);
    at("a/", 2, PatternErrorKind::EmptySegment);
    at("a//b", 2, PatternErrorKind::EmptySegment);
}

#[test]
fn a_slash_always_separates_segments() {
    invalid_glob("{a/b,c}", 0);
    invalid_glob("x/{a,{b/c}}", 2);
    invalid_glob("[a/b]", 0);
    invalid_glob(r"a\/b", 0);
    Pattern::parse("{a,b}/c").unwrap();
}

#[test]
fn unbalanced_braces_and_classes_are_rejected() {
    for (source, offset) in [
        ("a{b", 0),
        ("a}", 0),
        ("{a,b", 0),
        ("x/[abc", 2),
        ("x/y/[a-", 4),
        ("[]", 0),
        ("[!]", 0),
        ("a/[z-a]", 2),
    ] {
        invalid_glob(source, offset);
    }
}

#[test]
fn a_trailing_backslash_is_rejected() {
    invalid_glob(r"a/b\", 2);
}

#[test]
fn a_pattern_holds_at_most_one_globstar() {
    at("**/a/**", 5, PatternErrorKind::ManyGlobStars);
    at("**/**/a", 3, PatternErrorKind::ManyGlobStars);
    Pattern::parse(r"\*\*/**/a").unwrap();
    Pattern::parse("a**/**/b").unwrap();
}

#[test]
fn a_globstar_needs_a_following_segment() {
    at("a/**", 2, PatternErrorKind::TrailingGlobStar);
    at("**", 0, PatternErrorKind::TrailingGlobStar);
    Pattern::parse(r"a/\*\*").unwrap();
}

#[test]
fn offsets_count_bytes_after_multibyte_characters() {
    invalid_glob("é/[", 3);
    at("éé/**/**", 8, PatternErrorKind::ManyGlobStars);
}

#[test]
fn patterns_that_compile_to_the_same_matcher_are_equal() {
    use std::collections::HashSet;
    let first = Pattern::parse("ab").unwrap();
    for source in ["ab", r"\a\b", r"a\b", r"\ab"] {
        assert_eq!(Pattern::parse(source).unwrap(), first, "{source}");
    }
    let set: HashSet<Pattern> = ["a/*", r"\a/*"]
        .iter()
        .map(|source| Pattern::parse(source).unwrap())
        .collect();
    assert_eq!(set.len(), 1);
    assert_eq!(Pattern::parse(r"\a/*").unwrap().to_string(), r"\a/*");
}

#[test]
fn escaped_wildcards_and_different_globs_stay_distinct() {
    for (left, right) in [
        (r"a/\*", "a/*"),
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
