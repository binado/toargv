//! The globset behaviour that `Pattern` and lookup rely on.

use globset::{Glob, GlobBuilder, GlobSetBuilder};

fn glob(source: &str) -> Result<Glob, globset::Error> {
    GlobBuilder::new(source)
        .literal_separator(true)
        .backslash_escape(true)
        .build()
}

fn is_match(source: &str, path: &str) -> bool {
    glob(source).unwrap().compile_matcher().is_match(path)
}

#[test]
fn single_segment_wildcards_never_cross_a_separator() {
    for (source, key) in [
        ("a*b", "axyb"),
        ("a?b", "acb"),
        ("a[!x]b", "acb"),
        ("a[^x]b", "acb"),
        ("a[.-0]b", "a.b"),
        ("a{x,*}b", "acb"),
        ("a**b", "acb"),
    ] {
        assert!(!is_match(source, "a/b"), "{source}");
        assert!(is_match(source, key), "{source}");
    }
}

#[test]
fn negated_classes_do_not_match_a_separator_between_literals() {
    let mut set = GlobSetBuilder::new();
    for source in ["a[!x]b", "a[^x]b"] {
        assert!(!is_match(source, "a/b"), "{source}");
        assert!(is_match(source, "acb"), "{source}");
        set.add(glob(source).unwrap());
    }
    let set = set.build().unwrap();
    assert!(set.matches("a/b").is_empty());
    assert_eq!(set.matches("acb"), [0, 1]);
}

#[test]
fn glob_star_spans_zero_or_more_segments() {
    assert!(is_match("a/**/b", "a/b"));
    assert!(is_match("a/**/b", "a/x/y/b"));
    assert!(is_match("**/b", "b"));
    assert!(is_match("**/b", "x/y/b"));
    assert!(is_match("a/**", "a/x/y"));
    assert!(!is_match("a/**", "a"));
}

#[test]
fn a_glob_star_inside_a_segment_stays_in_that_segment() {
    assert!(is_match("a**", "abc"));
    assert!(!is_match("a**", "a/b"));
}

#[test]
fn pieces_of_a_segment_split_on_every_slash_are_rejected() {
    // `{a/b,c}`, `[a/b]` and `a\/b` split into these. A lone `]` is literal,
    // but the piece holding the opener always fails.
    for piece in ["{a", "b,c}", "[a", "[", "a\\"] {
        assert!(glob(piece).is_err(), "{piece}");
    }
}

#[test]
fn escapes_and_dots_are_literal() {
    assert!(is_match(r"\*", "*"));
    assert!(!is_match(r"\*", "x"));
    assert!(is_match("python3.11", "python3.11"));
    assert!(!is_match("python3.11", "python3x11"));
}

#[test]
fn regex_text_is_equal_for_equivalent_sources() {
    assert_eq!(glob("a").unwrap().regex(), glob(r"\a").unwrap().regex());
    assert_ne!(
        glob("{x,y}").unwrap().regex(),
        glob("{y,x}").unwrap().regex()
    );
}
