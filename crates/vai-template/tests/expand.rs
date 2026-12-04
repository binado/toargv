use serde_json::json;
use vai_template::error::{ExpandError, Found, LookupError, LookupErrorKind};
use vai_template::{Error, Expander, Strategy, Template};

fn argv(
    value: serde_json::Value,
    words: &[&str],
    strategy: Option<Strategy>,
) -> Result<Vec<Vec<String>>, Error> {
    let template = Template::parse(words).unwrap();
    Expander::new(&template)
        .source(&value)
        .strategy(strategy)
        .expand()
        .map(|commands| {
            commands
                .into_iter()
                .map(|command| command.words().to_vec())
                .collect()
        })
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
fn literals_and_bare_braces_stay_one_command() {
    assert_eq!(
        commands(json!({}), &["echo", "say {hi}", "a}b", "{name}", "%%{x}"]),
        lines(&[&["echo", "say {hi}", "a}b", "{name}", "%{x}"]])
    );
}

#[test]
fn scalars_are_repeated_and_rendered_as_text() {
    assert_eq!(
        commands(
            json!({"version": 1.10, "count": 2, "flag": true, "name": "a b"}),
            &[
                "%{file:name}",
                "%{file:version}",
                "%{file:count}",
                "%{file:flag}"
            ]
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
        commands(value.clone(), &["%{file:target/*}", "%{file:profile/*}"]),
        expected
    );
    assert_eq!(
        argv(
            value.clone(),
            &["%{file:target/*}", "%{file:profile/*}"],
            Some(Strategy::Loop)
        )
        .unwrap(),
        expected
    );
    assert_eq!(
        argv(
            value,
            &["%{file:target/*}", "%{file:profile/*}"],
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
            &["%{file:target/*}", "%{file:profile/*}"]
        ),
        lines(&[&["wasm", "dev"]])
    );
}

#[test]
fn one_axis_follows_file_order_and_strategies_agree() {
    let value = json!({"target": {"zz": "wasm", "aa": "gnu"}});
    let words = &["cargo", "build", "--target", "%{file:target/*}"];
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
        commands(value.clone(), &["%{file:target/*}", "%{file:target/*}"]),
        expected
    );
    assert_eq!(
        argv(
            value,
            &["%{file:target/*}", "%{file:target/*}"],
            Some(Strategy::Matrix)
        )
        .unwrap(),
        expected
    );
}

#[test]
fn a_prefixed_placeholder_stays_one_argument() {
    assert_eq!(
        commands(
            json!({"target": {"zz": "wasm", "aa": "gnu"}}),
            &["echo", "--target=%{file:target/*}"]
        ),
        lines(&[&["echo", "--target=wasm"], &["echo", "--target=gnu"]])
    );
}

#[test]
fn a_star_can_change_the_program() {
    let commands = Expander::new(&Template::parse(["%{file:cmd/*}", "run"]).unwrap())
        .source(&json!({"cmd": {"zz": "echo", "aa": "printf"}}))
        .expand()
        .unwrap();

    assert_eq!(commands[0].words(), ["echo", "run"]);
    assert_eq!(commands[1].words(), ["printf", "run"]);
}

#[test]
fn an_empty_template_has_no_words() {
    let command = Expander::new(&Template::parse(Vec::<&str>::new()).unwrap())
        .expand()
        .unwrap()
        .pop()
        .unwrap();

    assert!(command.words().is_empty());
    assert!(command.varying().is_empty());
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
            &["%{file:builds/*/target}"]
        ),
        lines(&[&["wasm"], &["gnu"]])
    );
}

#[test]
fn arrays_expand_by_index() {
    assert_eq!(
        commands(json!({"flags": [true, false]}), &["%{file:flags/*}"]),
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
        argv(
            value,
            &["%{file:target/*}", "%{file:profile/*}"],
            Some(Strategy::Loop)
        )
        .unwrap(),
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
            &["%{file:builds/*/target}", "%{file:builds/*/profile}"],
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
            &["%{file:target/*}", "%{file:profile/*}"],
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
            &["%{file:a/*}", "%{file:b/*}", "%{file:c/*}"],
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
fn matrix_ignores_keys_and_can_mix_objects_with_arrays() {
    assert_eq!(
        argv(
            json!({
                "target": {"zz": "wasm", "aa": "gnu"},
                "profile": ["dev", "release"]
            }),
            &["%{file:target/*}-%{file:profile/*}"],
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

fn loc(error: &LookupError) -> String {
    error.location.to_string()
}

fn many(count: usize) -> serde_json::Value {
    let mut object = serde_json::Map::new();
    for index in 0..count {
        object.insert(format!("k{index}"), json!("x"));
    }
    serde_json::Value::Object(object)
}

#[test]
fn two_varying_axes_require_a_strategy() {
    let value = json!({
        "target": {"zz": "wasm", "aa": "gnu"},
        "profile": {"zz": "dev", "aa": "release"}
    });

    assert_eq!(
        expand_error(value, &["%{file:target/*}", "%{file:profile/*}"], None),
        ExpandError::StrategyRequired {
            patterns: vec!["file:target/*".to_owned(), "file:profile/*".to_owned()],
        }
    );
}

#[test]
fn loop_rejects_axes_that_capture_different_keys() {
    let mismatched = json!({
        "target": {"zz": "wasm", "aa": "gnu"},
        "profile": {"zz": "dev", "bb": "release"}
    });
    let expected = ExpandError::LoopMismatch {
        first: "file:target/*".to_owned(),
        other: "file:profile/*".to_owned(),
    };
    assert_eq!(
        expand_error(
            mismatched,
            &["%{file:target/*}", "%{file:profile/*}"],
            Some(Strategy::Loop)
        ),
        expected
    );

    let longer = json!({
        "target": {"zz": "wasm", "aa": "gnu"},
        "profile": {"zz": "dev", "aa": "release", "mm": "extra"}
    });
    assert_eq!(
        expand_error(
            longer,
            &["%{file:target/*}", "%{file:profile/*}"],
            Some(Strategy::Loop)
        ),
        expected
    );

    let arrays = json!({"target": ["wasm", "gnu"], "profile": ["dev", "release", "extra"]});
    assert_eq!(
        expand_error(
            arrays,
            &["%{file:target/*}", "%{file:profile/*}"],
            Some(Strategy::Loop)
        ),
        expected
    );
}

#[test]
fn loop_rejects_mixing_an_object_with_an_array_in_either_order() {
    let value = json!({
        "target": {"zz": "wasm", "aa": "gnu"},
        "profile": ["dev", "release"]
    });

    assert_eq!(
        expand_error(
            value.clone(),
            &["%{file:target/*}", "%{file:profile/*}"],
            Some(Strategy::Loop)
        ),
        ExpandError::LoopMismatch {
            first: "file:target/*".to_owned(),
            other: "file:profile/*".to_owned(),
        }
    );
    assert_eq!(
        expand_error(
            value,
            &["%{file:profile/*}", "%{file:target/*}"],
            Some(Strategy::Loop)
        ),
        ExpandError::LoopMismatch {
            first: "file:profile/*".to_owned(),
            other: "file:target/*".to_owned(),
        }
    );
}

#[test]
fn loop_pairs_segment_granular_captures() {
    let value =
        json!({"out": {"lib-a": "liba", "bin-a": "bina", "lib-b": "libb", "bin-b": "binb"}});

    assert_eq!(
        expand_error(
            value.clone(),
            &["%{file:out/lib-*}", "%{file:out/bin-*}"],
            Some(Strategy::Loop)
        ),
        ExpandError::LoopMismatch {
            first: "file:out/lib-*".to_owned(),
            other: "file:out/bin-*".to_owned(),
        }
    );
    assert_eq!(
        argv(
            value,
            &["%{file:out/lib-*}", "%{file:out/bin-*}"],
            Some(Strategy::Matrix)
        )
        .unwrap(),
        lines(&[
            &["liba", "bina"],
            &["liba", "binb"],
            &["libb", "bina"],
            &["libb", "binb"],
        ])
    );
}

#[test]
fn a_loop_of_three_axes_pairs_by_key() {
    let value = json!({
        "a": {"x": "a1", "y": "a2"},
        "b": {"y": "b2", "x": "b1"},
        "c": {"x": "c1", "y": "c2"}
    });
    assert_eq!(
        argv(
            value,
            &["%{file:a/*}", "%{file:b/*}", "%{file:c/*}"],
            Some(Strategy::Loop)
        )
        .unwrap(),
        lines(&[&["a1", "b1", "c1"], &["a2", "b2", "c2"]])
    );
}

#[test]
fn matrix_rejects_a_product_that_does_not_fit() {
    let width = usize::BITS as usize;
    let mut object = serde_json::Map::new();
    let mut words = Vec::with_capacity(width);
    let mut patterns = Vec::with_capacity(width);
    for index in 0..width {
        let key = format!("k{index}");
        patterns.push(format!("file:{key}/*"));
        words.push(format!("%{{file:{key}/*}}"));
        object.insert(key, json!(["x", "y"]));
    }
    let word_refs: Vec<&str> = words.iter().map(String::as_str).collect();

    assert_eq!(
        expand_error(
            serde_json::Value::Object(object),
            &word_refs,
            Some(Strategy::Matrix)
        ),
        ExpandError::MatrixTooLarge { patterns }
    );
}

#[test]
fn matrix_rejects_a_product_that_fits_usize_but_not_memory() {
    let mut value = serde_json::Map::new();
    let mut words = Vec::new();
    for axis in 0..9 {
        value.insert(format!("a{axis}"), many(100));
        words.push(format!("%{{file:a{axis}/*}}"));
    }
    let word_refs: Vec<&str> = words.iter().map(String::as_str).collect();

    assert!(matches!(
        expand_error(
            serde_json::Value::Object(value),
            &word_refs,
            Some(Strategy::Matrix)
        ),
        ExpandError::MatrixTooLarge { .. }
    ));
}

#[test]
fn alternation_selects_named_keys_in_file_order() {
    let value = json!({"builds": {
        "musl": {"target": "m"}, "msvc": {"target": "v"}, "gnu": {"target": "g"}
    }});
    assert_eq!(
        commands(value, &["%{file:builds/{gnu,musl}/target}"]),
        lines(&[&["m"], &["g"]])
    );
}

#[test]
fn wildcards_match_within_one_key() {
    let value = json!({"k": {"a1": "1", "a2": "2", "b1": "3", "ab": "4"}});
    assert_eq!(
        commands(value.clone(), &["%{file:k/a?}"]),
        lines(&[&["1"], &["2"], &["4"]])
    );
    assert_eq!(
        commands(value.clone(), &["%{file:k/[ab]1}"]),
        lines(&[&["1"], &["3"]])
    );
    assert_eq!(
        commands(value.clone(), &["%{file:k/[!a]*}"]),
        lines(&[&["3"]])
    );
    assert_eq!(commands(value, &["%{file:k/[a-b]2}"]), lines(&[&["2"]]));
}

#[test]
fn several_stars_in_one_placeholder_walk_every_level() {
    let value = json!({"a": {"x": {"p": "1", "q": "2"}, "y": {"p": "3"}}});
    assert_eq!(
        commands(value, &["%{file:a/*/*}"]),
        lines(&[&["1"], &["2"], &["3"]])
    );
}

#[test]
fn a_globstar_spans_levels_and_each_value_appears_once() {
    let value = json!({
        "name": "root",
        "a": {"name": "a", "b": {"name": "ab"}},
        "c": [{"name": "c0"}]
    });
    assert_eq!(
        commands(value.clone(), &["%{file:**/name}"]),
        lines(&[&["root"], &["a"], &["ab"], &["c0"]])
    );

    let value = json!({"a": {"x": {"x": {"y": "once"}}}});
    assert_eq!(commands(value, &["%{file:**/x/y}"]), lines(&[&["once"]]));
}

#[test]
fn a_globstar_loops_by_spanned_segments() {
    let value = json!({
        "a": {"t": "ta", "p": "pa"},
        "b": {"n": {"t": "tb", "p": "pb"}}
    });
    assert_eq!(
        argv(
            value,
            &["%{file:**/t}", "%{file:**/p}"],
            Some(Strategy::Loop)
        )
        .unwrap(),
        lines(&[&["ta", "pa"], &["tb", "pb"]])
    );
}

#[test]
fn a_single_object_or_array_match_is_a_constant() {
    let value = json!({"one": {"only": "x"}, "arr": ["y"], "many": ["1", "2"]});
    assert_eq!(
        commands(value, &["%{file:one/*}", "%{file:arr/*}", "%{file:many/*}"]),
        lines(&[&["x", "y", "1"], &["x", "y", "2"]])
    );
}

#[test]
fn array_elements_are_segments_named_by_their_index() {
    let value = json!({"items": ["zero", "one", "two"]});
    assert_eq!(
        commands(value.clone(), &["%{file:items/1}"]),
        lines(&[&["one"]])
    );
    assert_eq!(
        commands(value, &["%{file:items/[02]}"]),
        lines(&[&["zero"], &["two"]])
    );
}

#[test]
fn keys_are_not_trimmed_and_dots_are_ordinary_characters() {
    let error = lookup_error(json!({"target": {"a": "1"}}), &["%{file: target/*}"]);
    assert_eq!(error.kind, LookupErrorKind::NoMatch);

    assert_eq!(
        commands(
            json!({"a.b": {"c": "ok"}, "a": {"b": {"c": "no"}}}),
            &["%{file:a.b/c}"]
        ),
        lines(&[&["ok"]])
    );
    assert_eq!(
        commands(json!({"python3.11": {"x": "1"}}), &["%{file:python3.*/x}"]),
        lines(&[&["1"]])
    );
    assert_eq!(
        commands(json!({"a b": 1}), &["%{file:a b}"]),
        lines(&[&["1"]])
    );
}

#[test]
fn paths_that_do_not_match_are_skipped() {
    let value = json!({"items": [{"name": "ok"}, {"other": 1}, "text", []]});
    assert_eq!(
        commands(value, &["%{file:items/*/name}"]),
        lines(&[&["ok"]])
    );
}

#[test]
fn a_pattern_that_matches_nothing_is_an_error_at_the_root() {
    for (value, word) in [
        (json!({}), "%{file:name}"),
        (json!({"t": {}}), "%{file:t/*}"),
        (json!({"t": []}), "%{file:t/*}"),
        (json!({"t": "w"}), "%{file:t/*}"),
        (json!("w"), "%{file:*}"),
        (json!({"a": {"b": {"c": 1}}}), "%{file:**/zzz}"),
    ] {
        let error = lookup_error(value, &[word]);
        assert_eq!(
            (error.kind.clone(), loc(&error)),
            (LookupErrorKind::NoMatch, String::new()),
            "{word}"
        );
    }
    assert_eq!(
        lookup_error(json!({}), &["%{file:name}"]).to_string(),
        "invalid value for `%{file:name}`: no match"
    );
}

#[test]
fn the_first_pattern_without_matches_is_reported() {
    let error = lookup_error(json!({"a": "1"}), &["%{file:a}", "%{file:b}", "%{file:c}"]);
    assert_eq!(error.pattern, "file:b");
}

#[test]
fn a_match_on_null_or_a_container_is_an_error_at_its_location() {
    for (value, word, at) in [
        (json!({"name": null}), "%{file:name}", "name"),
        (json!({"name": {"a": 1}}), "%{file:name}", "name"),
        (
            json!({"items": [{"name": "ok"}, {"name": null}]}),
            "%{file:items/*/name}",
            "items/1/name",
        ),
        (
            json!({"a": {"name": {"x": 1}}}),
            "%{file:**/name}",
            "a/name",
        ),
        (json!({"a": {"b.c": {"x": 1}}}), "%{file:a/*}", "a/b.c"),
        (json!({"a": {"b c": {"x": 1}}}), "%{file:a/*}", "a/\"b c\""),
    ] {
        let error = lookup_error(value, &[word]);
        assert_eq!(
            (
                matches!(error.kind, LookupErrorKind::NotScalar(_)),
                loc(&error)
            ),
            (true, at.to_owned()),
            "{word}"
        );
    }
    assert_eq!(
        lookup_error(json!({"a": [null]}), &["%{file:a/*}"]).to_string(),
        "invalid value at `a/0` for `%{file:a/*}`: found null, expected a string, number, or boolean"
    );
}

#[test]
fn a_matched_path_through_a_key_with_a_slash_is_an_error() {
    let value = json!({"files": {"src/main.rs": "x", "lib": "y"}});
    let error = lookup_error(value.clone(), &["%{file:files/*/*}"]);
    assert_eq!(error.kind, LookupErrorKind::SeparatorInKey);
    assert_eq!(loc(&error), "files/\"src/main.rs\"");

    // The key is fine where no match passes through it.
    assert_eq!(commands(value, &["%{file:files/lib}"]), lines(&[&["y"]]));
}

#[test]
fn a_globstar_capture_is_the_spanned_path() {
    let value = json!({
        "a": {"t": "ta", "x": {"t": "tax"}},
        "b": {"t": "tb"}
    });
    assert_eq!(
        commands(value.clone(), &["%{file:**/t}"]),
        lines(&[&["ta"], &["tax"], &["tb"]])
    );
    // Loop pairs by the spanned path, so `a/x` only pairs with `a/x`.
    let value = json!({
        "a": {"t": "ta", "p": "pa"},
        "b": {"n": {"p": "pb", "t": "tb"}}
    });
    assert_eq!(
        argv(
            value,
            &["%{file:**/t}", "%{file:**/p}"],
            Some(Strategy::Loop)
        )
        .unwrap(),
        lines(&[&["ta", "pa"], &["tb", "pb"]])
    );
}

#[test]
fn a_root_star_uses_file_order() {
    assert_eq!(
        commands(json!({"zz": "1", "aa": "2"}), &["%{file:*}"]),
        lines(&[&["1"], &["2"]])
    );
}

#[test]
fn a_placeholder_ends_at_its_balanced_brace() {
    assert_eq!(
        commands(json!({"a": {"b": "1"}}), &["%{file:a/{b,c}}d}"]),
        lines(&[&["1d}"]])
    );
}

#[test]
fn a_globstar_keeps_file_order_when_a_nested_match_comes_first() {
    let value = json!({"a": {"name": "first"}, "name": "second"});
    assert_eq!(
        commands(value, &["%{file:**/name}"]),
        lines(&[&["first"], &["second"]])
    );
}

#[test]
fn key_and_value_selectors_share_an_axis_in_file_order() {
    let value = json!({
        "builds": {"musl": {"target": "arm"}, "gnu": {"target": "x86"}},
        "profiles": {"gnu": "dev", "musl": "release"}
    });
    let builds = [
        "%{file:builds/*/target|key}=%{file:builds/*/target}",
        "%{file:builds/*/target}",
    ];
    assert_eq!(
        commands(value.clone(), &builds),
        lines(&[&["musl=arm", "arm"], &["gnu=x86", "x86"]])
    );

    let words = [builds[0], builds[1], "%{file:profiles/*}"];
    assert_eq!(
        argv(value.clone(), &words, Some(Strategy::Loop)).unwrap(),
        lines(&[&["musl=arm", "arm", "release"], &["gnu=x86", "x86", "dev"]])
    );
    assert_eq!(
        argv(value, &words, Some(Strategy::Matrix)).unwrap(),
        lines(&[
            &["musl=arm", "arm", "dev"],
            &["musl=arm", "arm", "release"],
            &["gnu=x86", "x86", "dev"],
            &["gnu=x86", "x86", "release"],
        ])
    );
}

#[test]
fn key_selectors_render_array_indices_and_constant_object_keys() {
    assert_eq!(
        commands(
            json!({"items": ["apple", "pear"], "labels": {"only": true}}),
            &[
                "%{file:items/*|key}:%{file:items/*}",
                "%{file:labels/{only,other}|key}"
            ]
        ),
        lines(&[&["0:apple", "only"], &["1:pear", "only"]])
    );
}

#[test]
fn an_escaped_bar_is_a_literal_key() {
    assert_eq!(
        commands(
            json!({"a|key": "bar", "k:name": "colon"}),
            &[r"%{file:a\|key}", "%{file:k:name}"]
        ),
        lines(&[&["bar", "colon"]])
    );
}

#[test]
fn key_selectors_require_scalar_terminal_values() {
    assert_eq!(
        lookup_error(json!({"items": {"a": {}}}), &["%{file:items/*|key}"]).kind,
        LookupErrorKind::NotScalar(Found::Object {
            len: 0,
            first_key: None
        })
    );
}

#[test]
fn matching_a_container_says_what_was_found_and_how_to_select_inside_it() {
    for (value, word, expected) in [
        (
            json!({"hello": ["World", "Brazil"]}),
            "%{file:hello}",
            "invalid value at `hello` for `%{file:hello}`: found an array of 2 elements, expected a string, number, or boolean\n  help: use `%{file:hello/*}` for each element, or `%{file:hello/0}` for the first",
        ),
        (
            json!({"server": {"host": "h", "port": 1}}),
            "%{file:server}",
            "invalid value at `server` for `%{file:server}`: found an object with 2 keys, expected a string, number, or boolean\n  help: use `%{file:server/*}` for each value, or `%{file:server/host}` for the first",
        ),
        (
            json!({"server": {"a*": 1}}),
            "%{file:server}",
            "invalid value at `server` for `%{file:server}`: found an object with 1 key, expected a string, number, or boolean\n  help: use `%{file:server/*}` for each value",
        ),
        (
            json!({"list": []}),
            "%{file:list}",
            "invalid value at `list` for `%{file:list}`: found an array of 0 elements, expected a string, number, or boolean",
        ),
    ] {
        assert_eq!(lookup_error(value, &[word]).to_string(), expected, "{word}");
    }
}

#[test]
fn other_colons_are_ordinary_key_characters() {
    assert_eq!(
        commands(
            json!({"a:b": "x", "K:x": "y", "key": {"c": "z"}}),
            &["%{file:a:b}", "%{file:K:x}", "%{file:key/c}"]
        ),
        lines(&[&["x", "y", "z"]])
    );
}

#[test]
fn value_selectors_keep_globstar_and_many_wildcards() {
    let value = json!({"a": {"b": {"target": "t1"}}});
    assert_eq!(
        commands(value.clone(), &["%{file:**/target}"]),
        lines(&[&["t1"]])
    );
    assert_eq!(commands(value, &["%{file:*/*/target}"]), lines(&[&["t1"]]));
}

#[test]
fn key_selectors_render_the_whole_matched_key() {
    let value = json!({"out": {"lib-b": 1, "bin-a": 2, "lib-a": 3}});
    assert_eq!(
        commands(value.clone(), &["%{file:out/lib-*|key}"]),
        lines(&[&["lib-b"], &["lib-a"]])
    );
    assert_eq!(
        commands(value.clone(), &["%{file:out/?ib-b|key}"]),
        lines(&[&["lib-b"]])
    );
    assert_eq!(
        commands(value, &["%{file:out/[bl]*-a|key}"]),
        lines(&[&["bin-a"], &["lib-a"]])
    );
}

#[test]
fn key_alternations_follow_file_order() {
    let value = json!({"builds": {
        "musl": {"target": "arm"},
        "gnu": {"target": "x86"}
    }});
    assert_eq!(
        commands(value, &["%{file:builds/{gnu,musl}/target|key}"]),
        lines(&[&["musl"], &["gnu"]])
    );
}

#[test]
fn key_selectors_do_not_form_their_own_axis() {
    let value = json!({"a": {"x": "1", "y": "2"}, "b": {"x": "3", "z": "4"}});
    assert!(matches!(
        expand_error(
            value,
            &["%{file:a/*|key}", "%{file:b/*}"],
            Some(Strategy::Loop)
        ),
        ExpandError::LoopMismatch { .. }
    ));
}

#[test]
fn keys_with_dots_and_spaces_are_one_argument() {
    assert_eq!(
        commands(json!({"m": {"a.b c": "v", "d": "w"}}), &["%{file:m/*|key}"]),
        lines(&[&["a.b c"], &["d"]])
    );
}

#[test]
fn patterns_with_the_same_segments_share_one_slot() {
    let document = json!({"a": {"x": "1", "y": "2"}});
    let words = ["echo", "%{file:a/*}", r"%{file:\a/*}"];
    let expected = lines(&[&["echo", "1", "1"], &["echo", "2", "2"]]);

    assert_eq!(commands(document.clone(), &words), expected);
    for strategy in [Strategy::Loop, Strategy::Matrix] {
        assert_eq!(
            argv(document.clone(), &words, Some(strategy)).unwrap(),
            expected
        );
    }
}

#[test]
fn an_escaped_star_selects_the_key_named_star_and_is_its_own_slot() {
    let document = json!({"a": {"*": "star", "x": "1"}});

    assert_eq!(
        commands(document.clone(), &["echo", r"%{file:a/\*}"]),
        lines(&[&["echo", "star"]])
    );
    // `a.\*` matches once, so it is a constant beside the varying `a.*`.
    assert_eq!(
        commands(document, &["echo", "%{file:a/*}", r"%{file:a/\*}"]),
        lines(&[&["echo", "star", "star"], &["echo", "1", "star"]])
    );
}

#[test]
fn loop_pairs_an_array_with_an_object_keyed_by_the_same_indices() {
    let value = json!({"target": {"1": "b", "0": "a"}, "profile": ["dev", "release"]});
    assert_eq!(
        argv(
            value,
            &["%{file:target/*}", "%{file:profile/*}"],
            Some(Strategy::Loop)
        )
        .unwrap(),
        lines(&[&["b", "release"], &["a", "dev"]])
    );
}

#[test]
fn a_zero_level_globstar_and_an_empty_key_are_different_captures() {
    let value = json!({
        "a": {"t": 1, "": {"t": 2}},
        "b": {"t": 3, "": {"t": 4}}
    });
    assert_eq!(
        argv(
            value,
            &["%{file:a/**/t}", "%{file:b/**/t}"],
            Some(Strategy::Loop)
        )
        .unwrap(),
        lines(&[&["1", "3"], &["2", "4"]])
    );
}

#[test]
fn a_key_selector_renders_an_empty_key() {
    assert_eq!(
        commands(json!({"": "x", "y": "z"}), &["%{file:*|key}"]),
        lines(&[&[""], &["y"]])
    );
}

#[test]
fn a_negated_class_stays_inside_one_key() {
    let value = json!({"a": {"b": "nested"}, "acb": "ok"});
    assert_eq!(commands(value, &["%{file:a[!x]b}"]), lines(&[&["ok"]]));
}

/// Distinct patterns that each compile alone but are too large to match
/// together, each short enough to be one command-line argument.
fn oversized_words() -> Vec<String> {
    (0..8)
        .map(|index| format!("%{{file:k{index}/{}}}", "[!a]".repeat(30_000)))
        .collect()
}

#[test]
fn patterns_too_large_to_match_together_are_an_expand_error() {
    let words = oversized_words();
    let words: Vec<&str> = words.iter().map(String::as_str).collect();
    let ExpandError::PatternsTooLarge { patterns } = expand_error(json!({}), &words, None) else {
        panic!("expected PatternsTooLarge");
    };
    assert_eq!(patterns.len(), 8);
    assert!(patterns[0].starts_with("file:k0/[!a]"));
}

fn varying(
    value: serde_json::Value,
    words: &[&str],
    strategy: Option<Strategy>,
) -> Vec<Vec<Vec<String>>> {
    let template = Template::parse(words).unwrap();
    Expander::new(&template)
        .source(&value)
        .strategy(strategy)
        .expand()
        .unwrap()
        .iter()
        .map(|expansion| expansion.varying().to_vec())
        .collect()
}

fn axes(rows: &[&[&[&str]]]) -> Vec<Vec<Vec<String>>> {
    rows.iter()
        .map(|row| {
            row.iter()
                .map(|axis| axis.iter().map(|part| (*part).to_owned()).collect())
                .collect()
        })
        .collect()
}

#[test]
fn varying_is_the_capture_of_a_single_axis() {
    let value = json!({"hello": {"zz": "World", "aa": "Brazil"}});

    assert_eq!(
        varying(value, &["echo", "%{file:hello/*}"], None),
        axes(&[&[&["zz"]], &[&["aa"]]])
    );
}

#[test]
fn varying_is_empty_without_a_varying_axis() {
    assert_eq!(
        varying(json!({"a": "x"}), &["echo", "%{file:a}"], None),
        axes(&[&[]])
    );
    assert_eq!(varying(json!({"a": "x"}), &["echo"], None), axes(&[&[]]));
}

#[test]
fn varying_of_a_loop_has_one_entry_for_each_axis() {
    let value = json!({"a": {"gnu": "x", "msvc": "y"}, "b": {"gnu": "p", "msvc": "q"}});

    assert_eq!(
        varying(value, &["%{file:a/*}", "%{file:b/*}"], Some(Strategy::Loop)),
        axes(&[&[&["gnu"], &["gnu"]], &[&["msvc"], &["msvc"]]])
    );
}

#[test]
fn varying_of_a_matrix_follows_template_order() {
    let value = json!({"a": {"x": "1", "y": "2"}, "b": {"p": "3", "q": "4"}});

    assert_eq!(
        varying(
            value,
            &["%{file:a/*}", "%{file:b/*}"],
            Some(Strategy::Matrix)
        ),
        axes(&[
            &[&["x"], &["p"]],
            &[&["x"], &["q"]],
            &[&["y"], &["p"]],
            &[&["y"], &["q"]],
        ])
    );
}

#[test]
fn varying_keeps_each_capture_of_a_multi_wildcard_pattern() {
    let value = json!({"a": {"x": {"p": "1", "q": "2"}}});

    assert_eq!(
        varying(value, &["%{file:a/*/*}"], None),
        axes(&[&[&["x", "p"]], &[&["x", "q"]]])
    );
}

fn without_file(words: &[&str], strategy: Option<Strategy>) -> Result<Vec<Vec<String>>, Error> {
    let template = Template::parse(words).unwrap();
    Expander::new(&template)
        .strategy(strategy)
        .expand()
        .map(|commands| {
            commands
                .into_iter()
                .map(|command| command.words().to_vec())
                .collect()
        })
}

#[test]
fn an_inline_list_needs_no_file() {
    assert_eq!(
        without_file(&["cargo", "%{fmt,clippy}"], None).unwrap(),
        lines(&[&["cargo", "fmt"], &["cargo", "clippy"]])
    );
}

#[test]
fn a_file_placeholder_without_a_file_is_an_error() {
    assert!(matches!(
        without_file(&["%{a,b}", "%{file:x}"], None),
        Err(Error::Expand(ExpandError::MissingSource { pattern })) if pattern == "file:x"
    ));
}

#[test]
fn equal_inline_lists_share_an_axis() {
    assert_eq!(
        without_file(&["echo", "%{fmt,clippy}", "%{fmt,clippy}.log"], None).unwrap(),
        lines(&[
            &["echo", "fmt", "fmt.log"],
            &["echo", "clippy", "clippy.log"]
        ])
    );
    assert!(matches!(
        without_file(&["%{a,b}", "%{b,a}"], None),
        Err(Error::Expand(ExpandError::StrategyRequired { .. }))
    ));
}

#[test]
fn an_inline_list_expands_like_shell_braces() {
    assert_eq!(
        without_file(&[r"%{a-{x,{y,z\,}},b}"], None).unwrap(),
        lines(&[&["a-x"], &["a-y"], &["a-z,"], &["b"]])
    );
    assert_eq!(
        without_file(&["%{{a,b}-{x,y}}"], None).unwrap(),
        lines(&[&["a-x"], &["a-y"], &["b-x"], &["b-y"]])
    );
}

#[test]
fn loop_pairs_file_axes_by_key_and_lists_by_position() {
    let value = json!({
        "a": {"linux": "a-linux", "mac": "a-mac"},
        "b": {"mac": "b-mac", "linux": "b-linux"}
    });
    assert_eq!(
        argv(
            value.clone(),
            &["%{fast,slow}", "%{file:a/*}", "%{file:b/*}"],
            Some(Strategy::Loop)
        )
        .unwrap(),
        lines(&[&["fast", "a-linux", "b-linux"], &["slow", "a-mac", "b-mac"]])
    );
    assert_eq!(
        expand_error(
            value,
            &["%{fast,slow,extra}", "%{file:a/*}"],
            Some(Strategy::Loop)
        ),
        ExpandError::LoopMismatch {
            first: "file:a/*".to_owned(),
            other: "fast,slow,extra".to_owned(),
        }
    );
}

#[test]
fn loop_pairs_lists_by_position_without_a_file_axis() {
    assert_eq!(
        without_file(&["%{a,b}", "%{x,y}"], Some(Strategy::Loop)).unwrap(),
        lines(&[&["a", "x"], &["b", "y"]])
    );
    assert_eq!(
        without_file(&["%{a,b}", "%{x,y}"], Some(Strategy::Matrix)).unwrap(),
        lines(&[&["a", "x"], &["a", "y"], &["b", "x"], &["b", "y"]])
    );
}

#[test]
fn a_list_value_is_its_own_varying_entry() {
    assert_eq!(
        varying(
            json!({"t": {"linux": 1, "mac": 2}}),
            &["%{fast,slow}", "%{file:t/*}"],
            Some(Strategy::Loop)
        ),
        axes(&[&[&["fast"], &["linux"]], &[&["slow"], &["mac"]]])
    );
}
