use serde_json::json;
use vai::error::{ExpandError, LookupError};
use vai::{Error, Strategy, Template, expand};

fn argv(
    value: serde_json::Value,
    words: &[&str],
    strategy: Option<Strategy>,
) -> Result<Vec<Vec<String>>, Error> {
    let template = Template::parse(words).unwrap();
    expand(&value, &template, strategy)
        .map(|commands| commands.into_iter().map(|command| command.argv()).collect())
}

fn commands(value: serde_json::Value, words: &[&str]) -> Vec<Vec<String>> {
    argv(value, words, None).unwrap()
}

fn lines(rows: &[&[&str]]) -> Vec<Vec<String>> {
    rows.iter()
        .map(|row| row.iter().map(|word| (*word).to_owned()).collect())
        .collect()
}

fn expand_error(
    value: serde_json::Value,
    words: &[&str],
    strategy: Option<Strategy>,
) -> ExpandError {
    match argv(value, words, strategy) {
        Err(Error::Expand(error)) => error,
        Err(error) => panic!("expected an expand error, got {error}"),
        Ok(commands) => panic!("expected an expand error, got {commands:?}"),
    }
}

fn lookup_error(value: serde_json::Value, words: &[&str]) -> LookupError {
    match argv(value, words, None) {
        Err(Error::Lookup(error)) => error,
        Err(error) => panic!("expected a lookup error, got {error}"),
        Ok(commands) => panic!("expected a lookup error, got {commands:?}"),
    }
}

#[test]
fn literals_and_escaped_braces_stay_one_command() {
    assert_eq!(
        commands(json!({}), &["echo", "say {{hi}}", "a}}b", "{{name}}"]),
        lines(&[&["echo", "say {hi}", "a}b", "{name}"]])
    );
}

#[test]
fn scalars_are_repeated_and_rendered_as_text() {
    assert_eq!(
        commands(
            json!({"version": 1.10, "count": 2, "flag": true, "name": "a b"}),
            &["{name}", "{version}", "{count}", "{flag}"]
        ),
        lines(&[&["a b", "1.1", "2", "true"]])
    );
}

#[test]
fn a_single_match_is_repeated_across_the_varying_axis() {
    let value = json!({
        "target": {"zz": "wasm", "aa": "gnu"},
        "profile": {"only": "dev"}
    });

    let expected = lines(&[&["wasm", "dev"], &["gnu", "dev"]]);
    assert_eq!(
        commands(value.clone(), &["{target.*}", "{profile.*}"]),
        expected
    );
    assert_eq!(
        argv(
            value.clone(),
            &["{target.*}", "{profile.*}"],
            Some(Strategy::Loop)
        )
        .unwrap(),
        expected
    );
    assert_eq!(
        argv(
            value,
            &["{target.*}", "{profile.*}"],
            Some(Strategy::Matrix)
        )
        .unwrap(),
        expected
    );
}

#[test]
fn two_single_matches_are_constants() {
    assert_eq!(
        commands(
            json!({"target": {"only": "wasm"}, "profile": {"only": "dev"}}),
            &["{target.*}", "{profile.*}"]
        ),
        lines(&[&["wasm", "dev"]])
    );
}

#[test]
fn one_axis_follows_file_order_and_strategies_agree() {
    let value = json!({"target": {"zz": "wasm", "aa": "gnu"}});
    let words = &["cargo", "build", "--target", "{target.*}"];
    let expected = lines(&[
        &["cargo", "build", "--target", "wasm"],
        &["cargo", "build", "--target", "gnu"],
    ]);

    assert_eq!(commands(value.clone(), words), expected);
    assert_eq!(
        argv(value.clone(), words, Some(Strategy::Loop)).unwrap(),
        expected
    );
    assert_eq!(
        argv(value, words, Some(Strategy::Matrix)).unwrap(),
        expected
    );
}

#[test]
fn the_same_path_twice_is_one_axis() {
    let value = json!({"target": {"zz": "wasm", "aa": "gnu"}});
    let expected = lines(&[&["wasm", "wasm"], &["gnu", "gnu"]]);

    assert_eq!(
        commands(value.clone(), &["{target.*}", "{target.*}"]),
        expected
    );
    assert_eq!(
        argv(value, &["{target.*}", "{target.*}"], Some(Strategy::Matrix)).unwrap(),
        expected
    );
}

#[test]
fn a_prefixed_placeholder_stays_one_argument() {
    assert_eq!(
        commands(
            json!({"target": {"zz": "wasm", "aa": "gnu"}}),
            &["echo", "--target={target.*}"]
        ),
        lines(&[&["echo", "--target=wasm"], &["echo", "--target=gnu"]])
    );
}

#[test]
fn a_star_can_change_the_program() {
    let commands = expand(
        &json!({"cmd": {"zz": "echo", "aa": "printf"}}),
        &Template::parse(["{cmd.*}", "run"]).unwrap(),
        None,
    )
    .unwrap();

    assert_eq!(commands[0].program(), Some("echo"));
    assert_eq!(commands[1].program(), Some("printf"));
    assert_eq!(commands[0].args(), ["run"]);
}

#[test]
fn an_empty_template_has_no_program() {
    let command = expand(
        &json!({}),
        &Template::parse(Vec::<&str>::new()).unwrap(),
        None,
    )
    .unwrap()
    .pop()
    .unwrap();

    assert_eq!(command.program(), None);
    assert_eq!(command.argv(), Vec::<String>::new());
    assert!(matches!(
        std::process::Command::try_from(command),
        Err(Error::MissingCommand)
    ));
}

#[test]
fn nested_stars_read_the_terminal_scalar_and_ignore_unused_keys() {
    assert_eq!(
        commands(
            json!({
                "builds": {
                    "zz": {"target": "wasm", "extra": 1},
                    "aa": {"target": "gnu"}
                }
            }),
            &["{builds.*.target}"]
        ),
        lines(&[&["wasm"], &["gnu"]])
    );
}

#[test]
fn arrays_expand_by_index() {
    assert_eq!(
        commands(json!({"flags": [true, false]}), &["{flags.*}"]),
        lines(&[&["true"], &["false"]])
    );
}

#[test]
fn loop_pairs_objects_by_key_in_first_axis_order() {
    let value = json!({
        "target": {"zz": "wasm", "aa": "gnu"},
        "profile": {"aa": "release", "zz": "dev"}
    });

    assert_eq!(
        argv(value, &["{target.*}", "{profile.*}"], Some(Strategy::Loop)).unwrap(),
        lines(&[&["wasm", "dev"], &["gnu", "release"]])
    );
}

#[test]
fn loop_pairs_nested_fields_of_one_object_by_key() {
    let value = json!({
        "builds": {
            "zz": {"target": "wasm", "profile": "dev"},
            "aa": {"target": "gnu", "profile": "release"}
        }
    });

    assert_eq!(
        argv(
            value,
            &["{builds.*.target}", "{builds.*.profile}"],
            Some(Strategy::Loop)
        )
        .unwrap(),
        lines(&[&["wasm", "dev"], &["gnu", "release"]])
    );
}

#[test]
fn loop_pairs_arrays_by_index() {
    assert_eq!(
        argv(
            json!({"target": ["a", "b"], "profile": ["b", "a"]}),
            &["{target.*}", "{profile.*}"],
            Some(Strategy::Loop)
        )
        .unwrap(),
        lines(&[&["a", "b"], &["b", "a"]])
    );
}

#[test]
fn matrix_crosses_in_template_order_with_the_last_axis_fastest() {
    assert_eq!(
        argv(
            json!({
                "a": ["a1", "a2"],
                "b": ["b1", "b2"],
                "c": ["c1", "c2"]
            }),
            &["{a.*}", "{b.*}", "{c.*}"],
            Some(Strategy::Matrix)
        )
        .unwrap(),
        lines(&[
            &["a1", "b1", "c1"],
            &["a1", "b1", "c2"],
            &["a1", "b2", "c1"],
            &["a1", "b2", "c2"],
            &["a2", "b1", "c1"],
            &["a2", "b1", "c2"],
            &["a2", "b2", "c1"],
            &["a2", "b2", "c2"],
        ])
    );
}

#[test]
fn matrix_rejects_a_product_that_does_not_fit() {
    let width = usize::BITS as usize;
    let mut object = serde_json::Map::new();
    let mut words = Vec::with_capacity(width);
    let mut paths = Vec::with_capacity(width);
    for index in 0..width {
        let key = format!("k{index}");
        paths.push(format!("{key}.*"));
        words.push(format!("{{{key}.*}}"));
        object.insert(key, json!(["x", "y"]));
    }
    let word_refs: Vec<&str> = words.iter().map(String::as_str).collect();

    assert_eq!(
        expand_error(
            serde_json::Value::Object(object),
            &word_refs,
            Some(Strategy::Matrix)
        ),
        ExpandError::MatrixTooLarge { paths }
    );
}

#[test]
fn matrix_ignores_keys_and_can_mix_objects_with_arrays() {
    assert_eq!(
        argv(
            json!({
                "target": {"zz": "wasm", "aa": "gnu"},
                "profile": ["dev", "release"]
            }),
            &["{target.*}-{profile.*}"],
            Some(Strategy::Matrix)
        )
        .unwrap(),
        lines(&[
            &["wasm-dev"],
            &["wasm-release"],
            &["gnu-dev"],
            &["gnu-release"],
        ])
    );
}

#[test]
fn two_varying_axes_require_a_strategy() {
    let value = json!({
        "target": {"zz": "wasm", "aa": "gnu"},
        "profile": {"zz": "dev", "aa": "release"}
    });

    assert_eq!(
        expand_error(value, &["{target.*}", "{profile.*}"], None),
        ExpandError::StrategyRequired {
            paths: vec!["target.*".to_owned(), "profile.*".to_owned()],
        }
    );
}

#[test]
fn loop_rejects_different_key_sets() {
    let mismatched = json!({
        "target": {"zz": "wasm", "aa": "gnu"},
        "profile": {"zz": "dev", "bb": "release"}
    });
    assert_eq!(
        expand_error(
            mismatched,
            &["{target.*}", "{profile.*}"],
            Some(Strategy::Loop)
        ),
        ExpandError::LoopKeys {
            first: "target.*".to_owned(),
            other: "profile.*".to_owned(),
        }
    );

    let longer = json!({
        "target": {"zz": "wasm", "aa": "gnu"},
        "profile": {"zz": "dev", "aa": "release", "mm": "extra"}
    });
    assert!(matches!(
        expand_error(longer, &["{target.*}", "{profile.*}"], Some(Strategy::Loop)),
        ExpandError::LoopKeys { .. }
    ));
}

#[test]
fn loop_rejects_different_array_lengths() {
    assert_eq!(
        expand_error(
            json!({"target": ["wasm", "gnu"], "profile": ["dev", "release", "extra"]}),
            &["{target.*}", "{profile.*}"],
            Some(Strategy::Loop)
        ),
        ExpandError::LoopLength {
            first: "target.*".to_owned(),
            other: "profile.*".to_owned(),
            first_len: 2,
            other_len: 3,
        }
    );
}

#[test]
fn loop_rejects_mixing_an_object_with_an_array() {
    let value = json!({
        "target": {"zz": "wasm", "aa": "gnu"},
        "profile": ["dev", "release"]
    });

    assert_eq!(
        expand_error(
            value.clone(),
            &["{target.*}", "{profile.*}"],
            Some(Strategy::Loop)
        ),
        ExpandError::LoopKind {
            object: "target.*".to_owned(),
            array: "profile.*".to_owned(),
        }
    );
    assert_eq!(
        expand_error(value, &["{profile.*}", "{target.*}"], Some(Strategy::Loop)),
        ExpandError::LoopKind {
            object: "target.*".to_owned(),
            array: "profile.*".to_owned(),
        }
    );
}

#[test]
fn paths_are_not_trimmed_or_treated_as_indexes() {
    assert_eq!(
        lookup_error(json!({"target": {"a": "1"}}), &["{ target.*}"]),
        LookupError {
            path: "\" target\"".to_owned(),
            message: "missing key".to_owned(),
        }
    );
    assert_eq!(
        lookup_error(json!({"items": ["zero", "one"]}), &["{items.0}"]),
        LookupError {
            path: "items".to_owned(),
            message: "expected an object".to_owned(),
        }
    );
}

#[test]
fn lookup_errors_name_the_concrete_path() {
    assert_eq!(
        lookup_error(json!({}), &["{name}"]),
        LookupError {
            path: "name".to_owned(),
            message: "missing key".to_owned(),
        }
    );
    assert_eq!(
        lookup_error(json!({"name": null}), &["{name}"]),
        LookupError {
            path: "name".to_owned(),
            message: "expected a string, number, or boolean".to_owned(),
        }
    );
    assert_eq!(
        lookup_error(json!({"target": {}}), &["{target.*}"]),
        LookupError {
            path: "target".to_owned(),
            message: "expected a non-empty object or array".to_owned(),
        }
    );
    assert_eq!(
        lookup_error(json!({"target": []}), &["{target.*}"]),
        LookupError {
            path: "target".to_owned(),
            message: "expected a non-empty object or array".to_owned(),
        }
    );
    assert_eq!(
        lookup_error(json!({"target": "wasm"}), &["{target.*}"]),
        LookupError {
            path: "target".to_owned(),
            message: "expected an object or array".to_owned(),
        }
    );
    assert_eq!(
        lookup_error(json!("wasm"), &["{*}"]),
        LookupError {
            path: String::new(),
            message: "expected an object or array".to_owned(),
        }
    );
    assert_eq!(
        lookup_error(
            json!({"items": [{"name": "ok"}, {"name": null}]}),
            &["{items.*.name}"]
        ),
        LookupError {
            path: "items[1].name".to_owned(),
            message: "expected a string, number, or boolean".to_owned(),
        }
    );
    assert_eq!(
        lookup_error(json!({"a": "text"}), &["{a.b}"]),
        LookupError {
            path: "a".to_owned(),
            message: "expected an object".to_owned(),
        }
    );
    assert_eq!(commands(json!({"a b": 1}), &["{a b}"]), lines(&[&["1"]]));
}

#[test]
fn a_root_star_uses_file_order() {
    assert_eq!(
        commands(json!({"zz": "1", "aa": "2"}), &["{*}"]),
        lines(&[&["1"], &["2"]])
    );
}
