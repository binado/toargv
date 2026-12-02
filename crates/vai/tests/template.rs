use vai::Template;
use vai::error::TemplateError;

fn parse_error(words: &[&str]) -> TemplateError {
    Template::parse(words).unwrap_err()
}

fn invalid(argument: usize, offset: usize, message: &str) -> TemplateError {
    TemplateError {
        argument,
        offset,
        message: message.to_owned(),
    }
}

#[test]
fn a_well_formed_template_parses() {
    Template::parse(["echo", "{target.*}", "{{ok}}", "a}}b", "{*}", ""]).unwrap();
}

#[test]
fn a_star_must_be_its_own_segment() {
    assert_eq!(
        parse_error(&["{target*}"]),
        invalid(0, 1, "a `*` must be its own segment")
    );
    assert_eq!(
        parse_error(&["pre", "{a.b*c}"]),
        invalid(1, 3, "a `*` must be its own segment")
    );
}

#[test]
fn a_placeholder_can_contain_only_one_star() {
    assert_eq!(
        parse_error(&["{a.*.b.*}"]),
        invalid(0, 7, "a placeholder can contain only one `*`")
    );
    assert_eq!(
        parse_error(&["{a.*.*}"]),
        invalid(0, 5, "a placeholder can contain only one `*`")
    );
}

#[test]
fn braces_must_form_a_path() {
    assert_eq!(
        parse_error(&["pre{abc"]),
        invalid(0, 3, "unclosed placeholder")
    );
    assert_eq!(parse_error(&["pre}"]), invalid(0, 3, "unexpected `}`"));
    assert_eq!(parse_error(&["{}"]), invalid(0, 0, "expected a path"));
    assert_eq!(
        parse_error(&["{a..b}"]),
        invalid(0, 3, "empty path segment")
    );
    assert_eq!(parse_error(&["{.a}"]), invalid(0, 1, "empty path segment"));
    assert_eq!(parse_error(&["{a.}"]), invalid(0, 3, "empty path segment"));
}

#[test]
fn an_empty_word_list_is_an_empty_template() {
    assert!(Template::parse(Vec::<String>::new()).is_ok());
}
