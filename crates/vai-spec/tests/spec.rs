use serde_json::{Value, json};
use vai_spec::{Cmd, Error};

fn strings(values: &[&str]) -> Vec<String> {
    values.iter().map(|value| value.to_string()).collect()
}

fn arguments(value: Value) -> Vec<String> {
    Cmd::from_value(&value).unwrap().arguments(&[]).unwrap()
}

fn error(value: Value) -> Error {
    Cmd::from_value(&value)
        .and_then(|cmd| cmd.arguments(&[]))
        .unwrap_err()
}

/// Returns the configuration path an error carries.
fn error_path(error: &Error) -> &str {
    match error {
        Error::NotATable => "",
        Error::UnknownKey { path, .. }
        | Error::MisplacedKey { path, .. }
        | Error::InvalidValue { path, .. }
        | Error::InvalidOption { path, .. }
        | Error::JoinCollision { path, .. }
        | Error::UnboundedSpread { path, .. } => path,
    }
}

#[track_caller]
fn assert_error_path(value: Value, path: &str) {
    let error = error(value);
    assert_eq!(error_path(&error), path, "{error}");
    assert!(error.to_string().contains(path), "{error}");
}

/// Expands `opts` under a file-wide style.
fn styled(style: Value, opts: Value) -> Vec<String> {
    arguments(json!({"style": style, "opts": opts}))
}

#[test]
fn expands_the_readme_example() {
    let cmd = Cmd::from_value(&json!({
        "command": ["external-cli", "build"],
        "args": ["in.txt", "out.txt"],
        "opts": {"versions": {"value": [1, 2, 3], "list": {"join": ","}}, "verbose": true},
        "style": {"separator": true},
    }))
    .unwrap();

    assert_eq!(cmd.command(), ["external-cli", "build"]);
    assert_eq!(
        cmd.to_argv(&strings(&["-v"])).unwrap(),
        [
            "external-cli",
            "build",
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
        let cmd = Cmd::from_value(&value).unwrap();
        assert!(cmd.command().is_empty());
        assert!(cmd.arguments(&[]).unwrap().is_empty());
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
    let cmd = Cmd::from_value(&json!({
        "opts": {"xx": 1}, "args": ["p"], "style": {"separator": true},
    }))
    .unwrap();
    assert_eq!(
        cmd.arguments(&strings(&["extra", "-v"])).unwrap(),
        ["--xx", "1", "extra", "-v", "--", "p"]
    );
}

#[test]
fn unknown_keys_are_errors_at_every_level() {
    assert_error_path(json!({"option": {}}), "option");
    assert_error_path(json!({"option": null}), "option");
    assert_error_path(json!({"style": {"flag": "-x"}}), "style.flag");
    assert_error_path(
        json!({"opts": {"two words": {"value": 1, "separator": true}}}),
        "opts.\"two words\".separator",
    );
    assert!(
        error(json!({"option": {}}))
            .to_string()
            .contains("command, opts, args, style")
    );
}

#[test]
fn the_document_must_be_a_table() {
    assert_eq!(error(json!([])), Error::NotATable);
    assert_eq!(error(json!(null)), Error::NotATable);
}

#[test]
fn containers_must_have_the_right_type() {
    assert_error_path(json!({"opts": []}), "opts");
    assert_error_path(json!({"args": "x"}), "args");
    assert_error_path(json!({"command": "x"}), "command");
    assert_error_path(json!({"style": true}), "style");
    assert_error_path(json!({"style": [null, null, null, null]}), "style");
}

#[test]
fn command_errors() {
    assert_error_path(json!({"command": []}), "command");
    assert_error_path(json!({"command": [""]}), "command[0]");
    assert_error_path(json!({"command": ["x", 1]}), "command[1]");
    assert_error_path(json!({"command": ["x", null]}), "command[1]");

    let cmd = Cmd::from_value(&json!({"command": ["x", ""]})).unwrap();
    assert_eq!(cmd.command(), ["x", ""]);
}

#[test]
fn args_errors() {
    for value in [json!(true), json!(null), json!([]), json!({})] {
        assert_error_path(json!({"args": ["x", value]}), "args[1]");
    }
}

#[test]
fn option_value_errors() {
    let missing = error(json!({"opts": {"xx": {"assign": "equals"}}}));
    assert_eq!(error_path(&missing), "opts.xx");
    assert!(
        missing.to_string().contains("missing field `value`"),
        "{missing}"
    );
    assert_error_path(
        json!({"opts": {"versions": {"value": [1, {}]}}}),
        "opts.versions.value[1]",
    );
    assert_error_path(
        json!({"opts": {"group": {"child": {"value": 1}}}}),
        "opts.group.child",
    );
    assert_error_path(
        json!({"opts": {"group": {"value": {"child": 1}}}}),
        "opts.group.value",
    );
    assert_error_path(json!({"opts": {"xx": [1, []]}}), "opts.xx[1]");
    assert_error_path(json!({"opts": {"xx": [1, null]}}), "opts.xx[1]");
    assert_error_path(json!({"opts": {"xx": [{}]}}), "opts.xx[0]");
}

#[test]
fn option_key_errors() {
    assert_error_path(json!({"opts": {"": 1}}), "opts.\"\"");
    assert_error_path(json!({"opts": {"-x": 1}}), "opts.-x");
    assert_error_path(json!({"opts": {"two words": 1}}), "opts.\"two words\"");
    assert_error_path(json!({"opts": {"a=b": 1}}), "opts.\"a=b\"");
    assert_error_path(json!({"opts": {"a\0b": 1}}), "opts.\"a\\0b\"");
    // Keys are validated even when the option emits nothing.
    assert_error_path(json!({"opts": {"-x": null}}), "opts.-x");
}

#[test]
fn a_flag_override_does_not_excuse_a_dashed_key() {
    assert_error_path(
        json!({"opts": {"-x": {"value": 1, "flag": "-x"}}}),
        "opts.-x",
    );
}

#[test]
fn top_level_keys_inside_opts_explain_the_fix() {
    for key in ["args", "command"] {
        for value in [json!(["x"]), json!(null)] {
            let error = error(json!({"opts": {key: value}}));
            assert!(matches!(&error, Error::MisplacedKey { .. }));
            assert_eq!(error_path(&error), format!("opts.{key}"));
            let message = error.to_string();
            assert!(message.contains("move above `[opts]`"), "{message}");
            assert!(message.contains(&format!("--{key}")), "{message}");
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
                json!({"join": ""}),
                json!({"join": 1}),
                json!({"join": ",", "extra": 1}),
                json!(1),
            ],
        ),
        ("bool", vec![json!("other"), json!(true)]),
        ("assign", vec![json!("="), json!(true)]),
    ] {
        for value in values {
            assert_error_path(
                json!({"style": {key: value.clone()}}),
                &format!("style.{key}"),
            );
            assert_error_path(
                json!({"opts": {"xx": {"value": null, key: value}}}),
                &format!("opts.xx.{key}"),
            );
        }
    }
    assert_error_path(json!({"style": {"separator": "--"}}), "style.separator");
}

#[test]
fn flag_override_errors() {
    for flag in ["", "x", "-", "--", "--a=b", "--a b", "--a\tb", "--a\0b"] {
        assert_error_path(
            json!({"opts": {"xx": {"value": true, "flag": flag}}}),
            "opts.xx.flag",
        );
    }
    assert_error_path(
        json!({"opts": {"xx": {"value": true, "flag": 1}}}),
        "opts.xx.flag",
    );
}

#[test]
fn legacy_option_styles_are_rejected() {
    for value in [json!({"xx": {"list": "spread"}}), Value::Null] {
        assert!(matches!(
            Cmd::from_value(&json!({"style": {"opts": value}})),
            Err(Error::UnknownKey { path, .. }) if path == "style.opts"
        ));
    }
}

#[test]
fn join_rejects_elements_containing_the_separator() {
    let value = json!({
        "opts": {"xx": ["a", "b,c"]}, "style": {"list": {"join": ","}},
    });
    assert!(matches!(error(value.clone()), Error::JoinCollision { .. }));
    assert_error_path(value, "opts.xx[1]");

    let cmd = Cmd::from_value(&json!({
        "opts": {"versions": {"value": [1, "2,3"], "list": {"join": ","}}},
    }))
    .unwrap();
    assert!(matches!(
        cmd.arguments(&[]),
        Err(Error::JoinCollision { path, .. }) if path == "opts.versions.value[1]"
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
        assert_error_path(json!({"style": style, "opts": {"j": value}}), "opts.j");
        assert_error_path(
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

fn spread_spec(opts: Value, args: Value, separator: bool) -> Cmd {
    Cmd::from_value(&json!({
        "opts": opts, "args": args,
        "style": {"list": "spread", "separator": separator},
    }))
    .unwrap()
}

#[test]
fn a_trailing_spread_cannot_absorb_args_or_extra() {
    let cmd = spread_spec(json!({"xx": ["a"]}), json!(["p"]), false);
    let error = cmd.arguments(&[]).unwrap_err();
    assert_eq!(
        error,
        Error::UnboundedSpread {
            path: "opts.xx".to_owned(),
            next: "p".to_owned(),
        }
    );
    // EXTRA cannot stand in for the separator.
    for extra in [&["extra"][..], &["-v"], &["-v", "extra"], &["--"]] {
        assert!(cmd.arguments(&strings(extra)).is_err(), "{extra:?}");
    }
}

#[test]
fn dashed_args_do_not_bound_a_trailing_spread() {
    for first in ["-p", "--"] {
        let cmd = spread_spec(json!({"xx": ["a"]}), json!([first]), false);
        assert!(cmd.arguments(&[]).is_err(), "{first}");
    }
}

#[test]
fn an_option_style_can_make_a_spread() {
    let cmd = Cmd::from_value(&json!({
        "opts": {"xx": {"value": ["a"], "list": "spread"}}, "args": ["p"],
    }))
    .unwrap();
    assert!(matches!(
        cmd.arguments(&[]),
        Err(Error::UnboundedSpread { path, .. }) if path == "opts.xx"
    ));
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
fn a_separator_bounds_a_trailing_spread_only_without_extra() {
    let cmd = spread_spec(json!({"xx": ["a"]}), json!(["p"]), true);
    assert_eq!(cmd.arguments(&[]).unwrap(), ["--xx", "a", "--", "p"]);
    assert!(cmd.arguments(&strings(&["extra"])).is_err());
    assert_eq!(
        cmd.arguments(&strings(&["-v"])).unwrap(),
        ["--xx", "a", "-v", "--", "p"]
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
        followed.arguments(&[]).unwrap(),
        ["--xx", "a", "--yy", "1", "p"]
    );

    let empty_last = spread_spec(json!({"yy": 1, "xx": []}), json!(["p"]), false);
    assert_eq!(empty_last.arguments(&[]).unwrap(), ["--yy", "1", "p"]);

    // Options that emit nothing do not bound an earlier spread.
    for value in [json!([]), json!(null), json!(false), json!({"value": null})] {
        let omitted = spread_spec(json!({"xx": ["a"], "yy": value}), json!(["p"]), false);
        assert!(omitted.arguments(&[]).is_err());
    }
}
