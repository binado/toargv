use serde_json::{Value, json};
use vai::spec::{CmdConfig, SchemaError, SemanticError};

/// The expansion API under the names the tests below read best with.
trait Expand {
    fn command(&self) -> Vec<String>;
    fn arguments(&self, extra: &[String]) -> Result<Vec<String>, SemanticError>;
}

impl Expand for CmdConfig {
    fn command(&self) -> Vec<String> {
        self.expand(&[]).unwrap().command
    }

    fn arguments(&self, extra: &[String]) -> Result<Vec<String>, SemanticError> {
        self.expand(extra).map(|expansion| expansion.arguments)
    }
}

fn strings(values: &[&str]) -> Vec<String> {
    values.iter().map(|value| value.to_string()).collect()
}

fn config(value: &Value) -> CmdConfig {
    CmdConfig::from_value(value).unwrap()
}

fn arguments(value: Value) -> Vec<String> {
    config(&value).arguments(&[]).unwrap()
}

#[track_caller]
fn schema_error(value: Value) -> SchemaError {
    match CmdConfig::from_value(&value) {
        Err(error) => error,
        Ok(config) => panic!("expected a schema error for {value}, got {config:?}"),
    }
}

/// An error from expanding without extra arguments, for a document that fits
/// the schema.
#[track_caller]
fn semantic_error(value: Value) -> SemanticError {
    match config(&value).expand(&[]) {
        Err(error) => error,
        Ok(expansion) => panic!("expected a semantic error for {value}, got {expansion:?}"),
    }
}

/// Returns the configuration path a semantic error carries.
fn semantic_path(error: &SemanticError) -> &str {
    match error {
        SemanticError::MisplacedKey { path, .. }
        | SemanticError::InvalidValue { path, .. }
        | SemanticError::InvalidOption { path, .. }
        | SemanticError::JoinCollision { path, .. }
        | SemanticError::UnboundedSpread { path, .. }
        | SemanticError::AbsorbedExtra { path, .. } => path,
    }
}

#[track_caller]
fn assert_path(actual: &str, expected: &str, message: &str) {
    // Every message contains the empty path; check root errors separately.
    assert!(!expected.is_empty());
    assert_eq!(actual, expected, "{message}");
    assert!(message.contains(expected), "{message}");
}

#[track_caller]
fn assert_schema_path(value: Value, path: &str) {
    let error = schema_error(value);
    assert_path(&error.path, path, &error.to_string());
}

#[track_caller]
fn assert_semantic_path(value: Value, path: &str) {
    let error = semantic_error(value);
    assert_path(semantic_path(&error), path, &error.to_string());
}

/// Expands `opts` under a file-wide style.
fn styled(style: Value, opts: Value) -> Vec<String> {
    arguments(json!({"style": style, "opts": opts}))
}

#[test]
fn expands_the_readme_example() {
    let config = config(&json!({
        "command": ["external-cli", "build"],
        "args": ["in.txt", "out.txt"],
        "opts": {"versions": {"value": [1, 2, 3], "list": {"join": ","}}, "verbose": true},
        "style": {"separator": true},
    }));

    assert_eq!(config.command(), ["external-cli", "build"]);
    assert_eq!(
        config.arguments(&strings(&["-v"])).unwrap(),
        [
            "--versions",
            "1,2,3",
            "--verbose",
            "-v",
            "--",
            "in.txt",
            "out.txt"
        ]
    );
}

#[test]
fn every_top_level_key_is_optional_and_nullable() {
    for value in [
        json!({}),
        json!({"command": null, "opts": null, "args": null, "style": null}),
        json!({"opts": {}, "args": [], "style": {}}),
    ] {
        let config = config(&value);
        assert!(config.command().is_empty());
        assert!(config.arguments(&[]).unwrap().is_empty());
    }
}

#[test]
fn null_style_keys_are_unset() {
    assert_eq!(
        arguments(json!({
            "style": {
                "list": null, "bool": null, "assign": null, "separator": null,
            },
            "opts": {
                "x1": {"value": ["a", "b"], "list": null, "bool": null, "assign": null, "flag": null},
                "none": {"value": null, "assign": "equals"},
                "x2": true,
            },
            "args": ["p"],
        })),
        ["--x1", "a", "--x1", "b", "--x2", "p"]
    );
}

#[test]
fn null_option_style_keys_inherit_the_file_style() {
    assert_eq!(
        styled(
            json!({"assign": "equals"}),
            json!({"xx": {"value": 1, "assign": null}})
        ),
        ["--xx=1"]
    );
}

#[test]
fn options_keep_document_order() {
    assert_eq!(
        arguments(json!({"opts": {"zeta": 1, "alpha": 2, "mid": 3}})),
        ["--zeta", "1", "--alpha", "2", "--mid", "3"]
    );
}

#[test]
fn derives_flags_from_keys() {
    assert_eq!(
        arguments(json!({"opts": {"k": 1, "dry_run": 2, "dry-run": 3, "é": 4}})),
        ["-k", "1", "--dry_run", "2", "--dry-run", "3", "-é", "4"]
    );
}

#[test]
fn scalars_are_written_as_text() {
    assert_eq!(
        arguments(json!({"opts": {"empty": "", "float": 1.5, "whole": 1.0, "neg": -2}})),
        [
            "--empty", "", "--float", "1.5", "--whole", "1.0", "--neg", "-2"
        ]
    );
}

#[test]
fn null_empty_and_false_options_are_omitted() {
    for list in [json!("repeat"), json!("spread"), json!({"join": ","})] {
        assert!(
            styled(
                json!({"list": list}),
                json!({"none": null, "empty": [], "off": false})
            )
            .is_empty()
        );
    }
}

#[test]
fn list_styles() {
    let opts = json!({"xx": ["a", 1, true, ""]});
    assert_eq!(
        styled(json!({}), opts.clone()),
        ["--xx", "a", "--xx", "1", "--xx", "true", "--xx", ""]
    );
    assert_eq!(
        styled(json!({"list": "repeat"}), opts.clone()),
        styled(json!({}), opts.clone())
    );
    assert_eq!(
        styled(json!({"list": "spread"}), opts.clone()),
        ["--xx", "a", "1", "true", ""]
    );
    assert_eq!(
        styled(json!({"list": {"join": "::"}}), opts),
        ["--xx", "a::1::true::"]
    );
}

#[test]
fn bool_styles() {
    let opts = json!({"on": true, "off": false});
    assert_eq!(styled(json!({"bool": "flag"}), opts.clone()), ["--on"]);
    assert_eq!(
        styled(json!({"bool": "negate"}), opts.clone()),
        ["--on", "--no-off"]
    );
    assert_eq!(
        styled(json!({"bool": "value"}), opts),
        ["--on", "true", "--off", "false"]
    );
}

#[test]
fn bool_style_does_not_apply_inside_lists() {
    assert_eq!(
        styled(json!({"bool": "negate"}), json!({"xx": [true, false]})),
        ["--xx", "true", "--xx", "false"]
    );
}

#[test]
fn assign_styles() {
    let opts = json!({"xx": "a", "k": 1, "ll": ["a", "b"], "on": true});
    assert_eq!(
        styled(json!({"assign": "space"}), opts.clone()),
        ["--xx", "a", "-k", "1", "--ll", "a", "--ll", "b", "--on"]
    );
    assert_eq!(
        styled(json!({"assign": "equals"}), opts),
        ["--xx=a", "-k=1", "--ll=a", "--ll=b", "--on"]
    );
    assert_eq!(
        styled(
            json!({"assign": "equals", "list": {"join": ","}, "bool": "value"}),
            json!({"ll": ["a", "b"], "off": false, "empty": ""})
        ),
        ["--ll=a,b", "--off=false", "--empty="]
    );
}

#[test]
fn spread_ignores_assign() {
    assert_eq!(
        styled(
            json!({"assign": "equals", "list": "spread"}),
            json!({"xx": ["a", "b"]})
        ),
        ["--xx", "a", "b"]
    );
}

#[test]
fn option_style_overrides_file_style() {
    assert_eq!(
        styled(
            json!({
                "list": "spread", "bool": "negate", "assign": "equals",
            }),
            json!({
                "l1": {"value": ["a"], "list": "repeat"},
                "l2": ["b", "c"],
                "b1": {"value": false, "bool": "flag"},
                "b2": false,
                "a1": {"value": 1, "assign": "space"},
                "a2": 2,
                "f1": {"value": 3, "flag": "-Force"},
            })
        ),
        [
            "--l1=a", "--l2", "b", "c", "--no-b2", "--a1", "1", "--a2=2", "-Force=3"
        ]
    );
}

#[test]
fn flag_overrides_allow_reserved_and_unwritable_keys() {
    assert_eq!(
        styled(
            json!({}),
            json!({
                "child_args": {"value": 1, "flag": "--args"},
                "two words": {"value": 2, "flag": "-t"},
            })
        ),
        ["--args", "1", "-t", "2"]
    );
}

#[test]
fn separator_requires_args() {
    let style = json!({"separator": true});
    assert_eq!(
        arguments(json!({"style": style, "args": ["p", 1, 2.5, ""]})),
        ["--", "p", "1", "2.5", ""]
    );
    assert!(arguments(json!({"style": style, "args": []})).is_empty());
    assert_eq!(
        arguments(json!({"style": {"separator": false}, "args": ["p"]})),
        ["p"]
    );
}

#[test]
fn extra_goes_between_options_and_separator() {
    let cmd = config(&json!({
        "opts": {"xx": 1}, "args": ["p"], "style": {"separator": true},
    }));
    assert_eq!(
        cmd.arguments(&strings(&["extra", "-v"])).unwrap(),
        ["--xx", "1", "extra", "-v", "--", "p"]
    );
}

#[test]
fn unknown_keys_are_errors_at_every_level() {
    assert_schema_path(json!({"option": {}}), "option");
    assert_schema_path(json!({"option": null}), "option");
    assert_schema_path(json!({"style": {"flag": "-x"}}), "style.flag");
    assert_schema_path(
        json!({"opts": {"two words": {"value": 1, "separator": true}}}),
        "opts.\"two words\".separator",
    );
    let message = schema_error(json!({"option": {}})).to_string();
    assert!(
        message.contains("expected one of `command`, `opts`, `args`, `style`"),
        "{message}"
    );
}

#[test]
fn the_document_must_be_a_table() {
    // An array must not be read as the fields in declaration order.
    for value in [json!([]), json!([null, null, null, null]), json!(null)] {
        let error = schema_error(value);
        assert_eq!(error.path, "");
        let message = error.to_string();
        assert!(message.starts_with("invalid configuration: "), "{message}");
        assert!(message.contains("expected a table"), "{message}");
    }
}

#[test]
fn containers_must_have_the_right_type() {
    for (value, path, expected) in [
        (json!({"opts": []}), "opts", "a map"),
        (json!({"opts": [{"xx": 1}]}), "opts", "a map"),
        (json!({"style": true}), "style", "a table"),
        (json!({"style": ["x"]}), "style", "a table"),
        (
            json!({"style": [null, null, null, null]}),
            "style",
            "a table",
        ),
        (json!({"args": "x"}), "args", "a sequence"),
        (json!({"command": "x"}), "command", "a sequence"),
    ] {
        let error = schema_error(value);
        assert_eq!(error.path, path, "{error}");
        assert!(
            error.message.contains(&format!("expected {expected}")),
            "{error}"
        );
    }
}

#[test]
fn schema_messages_hide_serde_internals() {
    for value in [
        json!({"args": [null]}),
        json!({"opts": {"xx": [null]}}),
        json!({"opts": {"xx": [[1]]}}),
        json!({"opts": {"xx": {"value": [{}]}}}),
    ] {
        let message = schema_error(value).to_string();
        assert!(
            message.contains("expected a string, number, or boolean"),
            "{message}"
        );
        assert!(!message.contains("untagged"), "{message}");
    }
}

#[test]
fn schema_errors_come_before_semantic_errors() {
    assert_schema_path(json!({"command": [], "opts": {"xx": [null]}}), "opts.xx[0]");
    assert_schema_path(json!({"opts": {"command": {"xx": 1}}}), "opts.command.xx");
}

#[test]
fn command_errors() {
    assert_semantic_path(json!({"command": []}), "command");
    assert_semantic_path(json!({"command": [""]}), "command[0]");
    assert_schema_path(json!({"command": ["x", 1]}), "command[1]");
    assert_schema_path(json!({"command": ["x", null]}), "command[1]");

    assert_eq!(config(&json!({"command": ["x", ""]})).command(), ["x", ""]);
}

#[test]
fn args_errors() {
    assert_semantic_path(json!({"args": ["x", true]}), "args[1]");
    for value in [json!(null), json!([]), json!({})] {
        assert_schema_path(json!({"args": ["x", value]}), "args[1]");
    }
}

#[test]
fn option_value_errors() {
    let missing = schema_error(json!({"opts": {"xx": {"assign": "equals"}}}));
    assert_eq!(missing.path, "opts.xx");
    assert!(
        missing.message.contains("missing field `value`"),
        "{missing}"
    );
    assert_schema_path(
        json!({"opts": {"versions": {"value": [1, {}]}}}),
        "opts.versions.value[1]",
    );
    assert_schema_path(
        json!({"opts": {"group": {"child": {"value": 1}}}}),
        "opts.group.child",
    );
    assert_schema_path(
        json!({"opts": {"group": {"value": {"child": 1}}}}),
        "opts.group.value",
    );
    assert_schema_path(json!({"opts": {"xx": [1, []]}}), "opts.xx[1]");
    assert_schema_path(json!({"opts": {"xx": [1, null]}}), "opts.xx[1]");
    assert_schema_path(json!({"opts": {"xx": [{}]}}), "opts.xx[0]");
}

#[test]
fn error_paths_quote_keys_and_skip_enum_variants() {
    assert_schema_path(
        json!({"opts": {"two words": [1, {}]}}),
        "opts.\"two words\"[1]",
    );
    assert_schema_path(
        json!({"opts": {"two words": {"value": [1, {}]}}}),
        "opts.\"two words\".value[1]",
    );
    assert_schema_path(
        json!({"opts": {"a.b": {"value": 1, "list": {"join": 1}}}}),
        "opts.\"a.b\".list",
    );
    assert_schema_path(
        json!({"opts": {"two words": {"assign": "equals"}}}),
        "opts.\"two words\"",
    );
}

#[test]
fn option_key_errors() {
    assert_semantic_path(json!({"opts": {"": 1}}), "opts.\"\"");
    assert_semantic_path(json!({"opts": {"-x": 1}}), "opts.-x");
    assert_semantic_path(json!({"opts": {"two words": 1}}), "opts.\"two words\"");
    assert_semantic_path(json!({"opts": {"a=b": 1}}), "opts.\"a=b\"");
    assert_semantic_path(json!({"opts": {"a\0b": 1}}), "opts.\"a\\0b\"");
}

#[test]
fn options_that_emit_nothing_are_still_validated() {
    assert_semantic_path(json!({"opts": {"-x": null}}), "opts.-x");
    assert_semantic_path(json!({"opts": {"two words": null}}), "opts.\"two words\"");
    for value in [json!(null), json!(false), json!([])] {
        assert_semantic_path(
            json!({"opts": {"xx": {"value": value, "flag": "x"}}}),
            "opts.xx.flag",
        );
        assert_semantic_path(
            json!({"opts": {"xx": {"value": value, "list": {"join": ""}}}}),
            "opts.xx.list",
        );
    }
}

#[test]
fn the_file_style_is_validated_even_if_unused() {
    assert_semantic_path(json!({"style": {"list": {"join": ""}}}), "style.list");
}

#[test]
fn a_flag_override_does_not_excuse_a_dashed_key() {
    assert_semantic_path(
        json!({"opts": {"-x": {"value": 1, "flag": "-x"}}}),
        "opts.-x",
    );
}

#[test]
fn top_level_keys_inside_opts_explain_the_fix() {
    for key in ["args", "command"] {
        for value in [json!(["x"]), json!(null)] {
            let error = semantic_error(json!({"opts": {key: value}}));
            assert!(matches!(&error, SemanticError::MisplacedKey { .. }));
            assert_eq!(semantic_path(&error), format!("opts.{key}"));
            let message = error.to_string();
            assert!(message.contains("move above `[opts]`"), "{message}");
            assert!(message.contains(&format!("--{key}")), "{message}");
            assert!(message.contains("in the option's table"), "{message}");
        }
    }
}

#[test]
fn style_value_errors() {
    for (key, values) in [
        (
            "list",
            vec![
                json!("join"),
                json!("other"),
                json!({"join": 1}),
                json!({"join": ",", "extra": 1}),
                json!(1),
            ],
        ),
        ("bool", vec![json!("other"), json!(true)]),
        ("assign", vec![json!("="), json!(true)]),
    ] {
        for value in values {
            assert_schema_path(
                json!({"style": {key: value.clone()}}),
                &format!("style.{key}"),
            );
            assert_schema_path(
                json!({"opts": {"xx": {"value": null, key: value}}}),
                &format!("opts.xx.{key}"),
            );
        }
    }
    assert_schema_path(json!({"style": {"separator": "--"}}), "style.separator");
    assert_semantic_path(json!({"style": {"list": {"join": ""}}}), "style.list");
    assert_semantic_path(
        json!({"opts": {"xx": {"value": null, "list": {"join": ""}}}}),
        "opts.xx.list",
    );
}

#[test]
fn flag_override_errors() {
    for flag in ["", "x", "-", "--", "--a=b", "--a b", "--a\tb", "--a\0b"] {
        assert_semantic_path(
            json!({"opts": {"xx": {"value": true, "flag": flag}}}),
            "opts.xx.flag",
        );
    }
    assert_schema_path(
        json!({"opts": {"xx": {"value": true, "flag": 1}}}),
        "opts.xx.flag",
    );
}

#[test]
fn legacy_option_styles_are_rejected() {
    for value in [json!({"xx": {"list": "spread"}}), Value::Null] {
        assert_schema_path(json!({"style": {"opts": value}}), "style.opts");
    }
}

#[test]
fn join_rejects_elements_containing_the_separator() {
    let value = json!({
        "opts": {"xx": ["a", "b,c"]}, "style": {"list": {"join": ","}},
    });
    assert!(matches!(
        semantic_error(value.clone()),
        SemanticError::JoinCollision { .. }
    ));
    assert_semantic_path(value, "opts.xx[1]");

    assert!(matches!(
        semantic_error(json!({
            "opts": {"versions": {"value": [1, "2,3"], "list": {"join": ","}}},
        })),
        SemanticError::JoinCollision { path, .. } if path == "opts.versions.value[1]"
    ));
}

#[test]
fn negate_needs_a_long_flag_for_booleans_only() {
    let style = json!({"bool": "negate"});
    assert_eq!(
        styled(style.clone(), json!({"j": 4, "k": [true]})),
        ["-j", "4", "-k", "true"]
    );
    for value in [true, false] {
        assert_semantic_path(json!({"style": style, "opts": {"j": value}}), "opts.j");
        assert_semantic_path(
            json!({
                "style": {"bool": "negate"},
                "opts": {"long": {"value": value, "flag": "-long"}},
            }),
            "opts.long",
        );
    }
    assert_eq!(
        styled(
            json!({"bool": "negate"}),
            json!({"j": {"value": false, "flag": "--jobs"}})
        ),
        ["--no-jobs"]
    );
}

fn spread_document(opts: Value, args: Value, separator: bool) -> Value {
    json!({
        "opts": opts, "args": args,
        "style": {"list": "spread", "separator": separator},
    })
}

fn spread_spec(opts: Value, args: Value, separator: bool) -> CmdConfig {
    config(&spread_document(opts, args, separator))
}

fn unbounded(next: &str) -> SemanticError {
    SemanticError::UnboundedSpread {
        path: "opts.xx".to_owned(),
        next: next.to_owned(),
    }
}

fn absorbed(next: &str) -> SemanticError {
    SemanticError::AbsorbedExtra {
        path: "opts.xx".to_owned(),
        next: next.to_owned(),
    }
}

#[test]
fn a_trailing_spread_cannot_be_followed_by_unseparated_args() {
    assert_eq!(
        semantic_error(spread_document(json!({"xx": ["a"]}), json!(["p"]), false)),
        unbounded("p")
    );
}

#[test]
fn dashed_args_do_not_bound_a_trailing_spread() {
    for first in ["-p", "--"] {
        assert_eq!(
            semantic_error(spread_document(json!({"xx": ["a"]}), json!([first]), false)),
            unbounded(first)
        );
    }
    let separated = spread_spec(json!({"xx": ["a"]}), json!(["--"]), true);
    assert_eq!(separated.arguments(&[]).unwrap(), ["--xx", "a", "--", "--"]);
}

#[test]
fn an_option_style_can_make_a_spread() {
    let value = json!({
        "opts": {"xx": {"value": ["a"], "list": "spread"}}, "args": ["p"],
    });
    assert_eq!(semantic_error(value), unbounded("p"));
}

#[test]
fn a_flag_override_does_not_bound_a_spread() {
    let opts = json!({"xx": {"value": ["a"], "flag": "-X"}});
    assert_eq!(
        semantic_error(spread_document(opts.clone(), json!(["p"]), false)),
        unbounded("p")
    );
    assert_eq!(
        spread_spec(opts, json!([]), false).arguments(&strings(&["extra"])),
        Err(absorbed("extra"))
    );
}

#[test]
fn an_option_style_can_override_a_file_wide_spread() {
    for list in [json!("repeat"), json!({"join": ","})] {
        let cmd = spread_spec(
            json!({"xx": {"value": ["a"], "list": list}}),
            json!(["p"]),
            false,
        );
        assert_eq!(
            cmd.arguments(&strings(&["extra"])).unwrap(),
            ["--xx", "a", "extra", "p"]
        );
    }
}

#[test]
fn extra_after_a_trailing_spread_must_start_with_a_dash() {
    // The separator comes after EXTRA, so it does not bound the spread here.
    for (args, separator) in [(json!(["p"]), true), (json!([]), false)] {
        let cmd = spread_spec(json!({"xx": ["a"]}), args, separator);
        for first in ["extra", ""] {
            assert_eq!(
                cmd.arguments(&strings(&[first, "-v"])),
                Err(absorbed(first))
            );
            assert_eq!(cmd.arguments(&strings(&[first])), Err(absorbed(first)));
        }
        for extra in [&["-v"][..], &["-v", "extra"], &["--"]] {
            assert!(cmd.arguments(&strings(extra)).is_ok(), "{extra:?}");
        }
    }

    let cmd = spread_spec(json!({"xx": ["a"]}), json!(["p"]), true);
    assert_eq!(cmd.arguments(&[]).unwrap(), ["--xx", "a", "--", "p"]);
    assert_eq!(
        cmd.arguments(&strings(&["-v"])).unwrap(),
        ["--xx", "a", "-v", "--", "p"]
    );
}

#[test]
fn unseparated_args_are_reported_before_extra() {
    let config = spread_spec(json!({"xx": ["a"]}), json!(["p"]), false);

    assert_eq!(config.arguments(&strings(&["extra"])), Err(unbounded("p")));
}

#[test]
fn the_two_spread_errors_give_different_advice() {
    let load = unbounded("p").to_string();
    assert!(load.contains("set `style.separator`"), "{load}");
    assert!(load.contains("move an option after the spread"), "{load}");

    let run = absorbed("extra").to_string();
    assert!(!run.contains("style.separator"), "{run}");
    assert!(run.contains("move an option after the spread"), "{run}");
    assert!(
        run.contains("start the extra arguments with a flag"),
        "{run}"
    );
}

#[test]
fn a_spread_is_fine_when_nothing_follows_it() {
    let cmd = spread_spec(json!({"xx": ["a"]}), json!([]), false);
    assert_eq!(cmd.arguments(&[]).unwrap(), ["--xx", "a"]);
}

#[test]
fn only_the_last_emitted_option_can_absorb_arguments() {
    let followed = spread_spec(json!({"xx": ["a"], "yy": 1}), json!(["p"]), false);
    assert_eq!(
        followed.arguments(&strings(&["extra"])).unwrap(),
        ["--xx", "a", "--yy", "1", "extra", "p"]
    );

    let empty_last = spread_spec(json!({"yy": 1, "xx": []}), json!(["p"]), false);
    assert_eq!(empty_last.arguments(&[]).unwrap(), ["--yy", "1", "p"]);

    // Options that emit nothing do not bound an earlier spread.
    for value in [json!([]), json!(null), json!(false), json!({"value": null})] {
        let document = spread_document(json!({"xx": ["a"], "yy": value}), json!(["p"]), false);
        assert_eq!(semantic_error(document), unbounded("p"));
    }
}
