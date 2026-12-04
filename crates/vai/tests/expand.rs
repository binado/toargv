use serde_json::json;
use vai::error::{ExpandError, Found, LookupError, LookupErrorKind};
use vai::{Error, SourceName, Strategy, Template, expand};

fn file() -> Vec<SourceName> {
    vec!["file".parse().unwrap()]
}

fn sources(value: &serde_json::Value) -> Vec<(SourceName, serde_json::Value)> {
    vec![("file".parse().unwrap(), value.clone())]
}

fn argv(
    value: serde_json::Value,
    words: &[&str],
    strategy: Option<Strategy>,
) -> Result<Vec<Vec<String>>, Error> {
    let template = Template::parse(words, &file()).unwrap();
    expand(&sources(&value), &template, strategy)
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
            &["%{name}", "%{version}", "%{count}", "%{flag}"]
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
        commands(value.clone(), &["%{target/*}", "%{profile/*}"]),
        expected
    );
    assert_eq!(
        argv(
            value.clone(),
            &["%{target/*}", "%{profile/*}"],
            Some(Strategy::Loop)
        )
        .unwrap(),
        expected
    );
    assert_eq!(
        argv(
            value,
            &["%{target/*}", "%{profile/*}"],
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
            &["%{target/*}", "%{profile/*}"]
        ),
        lines(&[&["wasm", "dev"]])
    );
}

#[test]
fn one_axis_follows_file_order_and_strategies_agree() {
    let value = json!({"target": {"zz": "wasm", "aa": "gnu"}});
    let words = &["cargo", "build", "--target", "%{target/*}"];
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
        commands(value.clone(), &["%{target/*}", "%{target/*}"]),
        expected
    );
    assert_eq!(
        argv(
            value,
            &["%{target/*}", "%{target/*}"],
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
            &["echo", "--target=%{target/*}"]
        ),
        lines(&[&["echo", "--target=wasm"], &["echo", "--target=gnu"]])
    );
}

#[test]
fn a_star_can_change_the_program() {
    let commands = expand(
        &sources(&json!({"cmd": {"zz": "echo", "aa": "printf"}})),
        &Template::parse(["%{cmd/*}", "run"], &file()).unwrap(),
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
        &[],
        &Template::parse(Vec::<&str>::new(), &file()).unwrap(),
        None,
    )
    .unwrap()
    .pop()
    .unwrap();

    assert_eq!(command.program(), None);
    assert_eq!(command.argv(), Vec::<String>::new());
    assert!(matches!(
        std::process::Command::try_from(command),
        Err(vai::error::MissingCommand)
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
            &["%{builds/*/target}"]
        ),
        lines(&[&["wasm"], &["gnu"]])
    );
}

#[test]
fn arrays_expand_by_index() {
    assert_eq!(
        commands(json!({"flags": [true, false]}), &["%{flags/*}"]),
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
            &["%{target/*}", "%{profile/*}"],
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
            &["%{builds/*/target}", "%{builds/*/profile}"],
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
            &["%{target/*}", "%{profile/*}"],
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
            &["%{a/*}", "%{b/*}", "%{c/*}"],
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
            &["%{target/*}-%{profile/*}"],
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
        expand_error(value, &["%{target/*}", "%{profile/*}"], None),
        ExpandError::StrategyRequired {
            patterns: vec!["target/*".to_owned(), "profile/*".to_owned()],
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
        first: "target/*".to_owned(),
        other: "profile/*".to_owned(),
    };
    assert_eq!(
        expand_error(
            mismatched,
            &["%{target/*}", "%{profile/*}"],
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
            &["%{target/*}", "%{profile/*}"],
            Some(Strategy::Loop)
        ),
        expected
    );

    let arrays = json!({"target": ["wasm", "gnu"], "profile": ["dev", "release", "extra"]});
    assert_eq!(
        expand_error(
            arrays,
            &["%{target/*}", "%{profile/*}"],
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
            &["%{target/*}", "%{profile/*}"],
            Some(Strategy::Loop)
        ),
        ExpandError::LoopMismatch {
            first: "target/*".to_owned(),
            other: "profile/*".to_owned(),
        }
    );
    assert_eq!(
        expand_error(
            value,
            &["%{profile/*}", "%{target/*}"],
            Some(Strategy::Loop)
        ),
        ExpandError::LoopMismatch {
            first: "profile/*".to_owned(),
            other: "target/*".to_owned(),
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
            &["%{out/lib-*}", "%{out/bin-*}"],
            Some(Strategy::Loop)
        ),
        ExpandError::LoopMismatch {
            first: "out/lib-*".to_owned(),
            other: "out/bin-*".to_owned(),
        }
    );
    assert_eq!(
        argv(
            value,
            &["%{out/lib-*}", "%{out/bin-*}"],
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
        argv(value, &["%{a/*}", "%{b/*}", "%{c/*}"], Some(Strategy::Loop)).unwrap(),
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
        patterns.push(format!("{key}/*"));
        words.push(format!("%{{{key}/*}}"));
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
        words.push(format!("%{{a{axis}/*}}"));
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
        commands(value, &["%{builds/{gnu,musl}/target}"]),
        lines(&[&["m"], &["g"]])
    );
}

#[test]
fn wildcards_match_within_one_key() {
    let value = json!({"k": {"a1": "1", "a2": "2", "b1": "3", "ab": "4"}});
    assert_eq!(
        commands(value.clone(), &["%{k/a?}"]),
        lines(&[&["1"], &["2"], &["4"]])
    );
    assert_eq!(
        commands(value.clone(), &["%{k/[ab]1}"]),
        lines(&[&["1"], &["3"]])
    );
    assert_eq!(commands(value.clone(), &["%{k/[!a]*}"]), lines(&[&["3"]]));
    assert_eq!(commands(value, &["%{k/[a-b]2}"]), lines(&[&["2"]]));
}

#[test]
fn several_stars_in_one_placeholder_walk_every_level() {
    let value = json!({"a": {"x": {"p": "1", "q": "2"}, "y": {"p": "3"}}});
    assert_eq!(
        commands(value, &["%{a/*/*}"]),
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
        commands(value.clone(), &["%{**/name}"]),
        lines(&[&["root"], &["a"], &["ab"], &["c0"]])
    );

    let value = json!({"a": {"x": {"x": {"y": "once"}}}});
    assert_eq!(commands(value, &["%{**/x/y}"]), lines(&[&["once"]]));
}

#[test]
fn a_globstar_loops_by_spanned_segments() {
    let value = json!({
        "a": {"t": "ta", "p": "pa"},
        "b": {"n": {"t": "tb", "p": "pb"}}
    });
    assert_eq!(
        argv(value, &["%{**/t}", "%{**/p}"], Some(Strategy::Loop)).unwrap(),
        lines(&[&["ta", "pa"], &["tb", "pb"]])
    );
}

#[test]
fn a_single_object_or_array_match_is_a_constant() {
    let value = json!({"one": {"only": "x"}, "arr": ["y"], "many": ["1", "2"]});
    assert_eq!(
        commands(value, &["%{one/*}", "%{arr/*}", "%{many/*}"]),
        lines(&[&["x", "y", "1"], &["x", "y", "2"]])
    );
}

#[test]
fn array_elements_are_segments_named_by_their_index() {
    let value = json!({"items": ["zero", "one", "two"]});
    assert_eq!(commands(value.clone(), &["%{items/1}"]), lines(&[&["one"]]));
    assert_eq!(
        commands(value, &["%{items/[02]}"]),
        lines(&[&["zero"], &["two"]])
    );
}

#[test]
fn keys_are_not_trimmed_and_dots_are_ordinary_characters() {
    let error = lookup_error(json!({"target": {"a": "1"}}), &["%{ target/*}"]);
    assert_eq!(error.kind, LookupErrorKind::NoMatch);

    assert_eq!(
        commands(
            json!({"a.b": {"c": "ok"}, "a": {"b": {"c": "no"}}}),
            &["%{a.b/c}"]
        ),
        lines(&[&["ok"]])
    );
    assert_eq!(
        commands(json!({"python3.11": {"x": "1"}}), &["%{python3.*/x}"]),
        lines(&[&["1"]])
    );
    assert_eq!(commands(json!({"a b": 1}), &["%{a b}"]), lines(&[&["1"]]));
}

#[test]
fn paths_that_do_not_match_are_skipped() {
    let value = json!({"items": [{"name": "ok"}, {"other": 1}, "text", []]});
    assert_eq!(commands(value, &["%{items/*/name}"]), lines(&[&["ok"]]));
}

#[test]
fn a_pattern_that_matches_nothing_is_an_error_at_the_root() {
    for (value, word) in [
        (json!({}), "%{name}"),
        (json!({"t": {}}), "%{t/*}"),
        (json!({"t": []}), "%{t/*}"),
        (json!({"t": "w"}), "%{t/*}"),
        (json!("w"), "%{*}"),
        (json!({"a": {"b": {"c": 1}}}), "%{**/zzz}"),
    ] {
        let error = lookup_error(value, &[word]);
        assert_eq!(
            (error.kind.clone(), loc(&error)),
            (LookupErrorKind::NoMatch, String::new()),
            "{word}"
        );
    }
    assert_eq!(
        lookup_error(json!({}), &["%{name}"]).to_string(),
        "invalid value for `%{name}` in `file`: no match"
    );
}

#[test]
fn the_first_pattern_without_matches_is_reported() {
    let error = lookup_error(json!({"a": "1"}), &["%{a}", "%{b}", "%{c}"]);
    assert_eq!(error.pattern, "b");
}

#[test]
fn a_match_on_null_or_a_container_is_an_error_at_its_location() {
    for (value, word, at) in [
        (json!({"name": null}), "%{name}", "name"),
        (json!({"name": {"a": 1}}), "%{name}", "name"),
        (
            json!({"items": [{"name": "ok"}, {"name": null}]}),
            "%{items/*/name}",
            "items/1/name",
        ),
        (json!({"a": {"name": {"x": 1}}}), "%{**/name}", "a/name"),
        (json!({"a": {"b.c": {"x": 1}}}), "%{a/*}", "a/b.c"),
        (json!({"a": {"b c": {"x": 1}}}), "%{a/*}", "a/\"b c\""),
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
        lookup_error(json!({"a": [null]}), &["%{a/*}"]).to_string(),
        "invalid value at `file:a/0` for `%{a/*}`: found null, expected a string, number, or boolean"
    );
}

#[test]
fn a_matched_path_through_a_key_with_a_slash_is_an_error() {
    let value = json!({"files": {"src/main.rs": "x", "lib": "y"}});
    let error = lookup_error(value.clone(), &["%{files/*/*}"]);
    assert_eq!(error.kind, LookupErrorKind::SeparatorInKey);
    assert_eq!(loc(&error), "files/\"src/main.rs\"");

    // The key is fine where no match passes through it.
    assert_eq!(commands(value, &["%{files/lib}"]), lines(&[&["y"]]));
}

#[test]
fn a_globstar_capture_is_the_spanned_path() {
    let value = json!({
        "a": {"t": "ta", "x": {"t": "tax"}},
        "b": {"t": "tb"}
    });
    assert_eq!(
        commands(value.clone(), &["%{**/t}"]),
        lines(&[&["ta"], &["tax"], &["tb"]])
    );
    // Loop pairs by the spanned path, so `a/x` only pairs with `a/x`.
    let value = json!({
        "a": {"t": "ta", "p": "pa"},
        "b": {"n": {"p": "pb", "t": "tb"}}
    });
    assert_eq!(
        argv(value, &["%{**/t}", "%{**/p}"], Some(Strategy::Loop)).unwrap(),
        lines(&[&["ta", "pa"], &["tb", "pb"]])
    );
}

#[test]
fn a_root_star_uses_file_order() {
    assert_eq!(
        commands(json!({"zz": "1", "aa": "2"}), &["%{*}"]),
        lines(&[&["1"], &["2"]])
    );
}

#[test]
fn a_placeholder_ends_at_its_balanced_brace() {
    assert_eq!(
        commands(json!({"a": {"b": "1"}}), &["%{a/{b,c}}d}"]),
        lines(&[&["1d}"]])
    );
}

#[test]
fn a_globstar_keeps_file_order_when_a_nested_match_comes_first() {
    let value = json!({"a": {"name": "first"}, "name": "second"});
    assert_eq!(
        commands(value, &["%{**/name}"]),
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
        "%{builds/*/target|key}=%{builds/*/target}",
        "%{builds/*/target}",
    ];
    assert_eq!(
        commands(value.clone(), &builds),
        lines(&[&["musl=arm", "arm"], &["gnu=x86", "x86"]])
    );

    let words = [builds[0], builds[1], "%{profiles/*}"];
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
            &["%{items/*|key}:%{items/*}", "%{labels/{only,other}|key}"]
        ),
        lines(&[&["0:apple", "only"], &["1:pear", "only"]])
    );
}

#[test]
fn an_escaped_bar_is_a_literal_key() {
    assert_eq!(
        commands(
            json!({"a|key": "bar", "k:name": "colon"}),
            &[r"%{a\|key}", r"%{k\:name}"]
        ),
        lines(&[&["bar", "colon"]])
    );
}

#[test]
fn key_selectors_require_scalar_terminal_values() {
    assert_eq!(
        lookup_error(json!({"items": {"a": {}}}), &["%{items/*|key}"]).kind,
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
            "%{hello}",
            "invalid value at `file:hello` for `%{hello}`: found an array of 2 elements, expected a string, number, or boolean\n  help: use `%{hello/*}` for each element, or `%{hello/0}` for the first",
        ),
        (
            json!({"server": {"host": "h", "port": 1}}),
            "%{server}",
            "invalid value at `file:server` for `%{server}`: found an object with 2 keys, expected a string, number, or boolean\n  help: use `%{server/*}` for each value, or `%{server/host}` for the first",
        ),
        (
            json!({"server": {"a*": 1}}),
            "%{server}",
            "invalid value at `file:server` for `%{server}`: found an object with 1 key, expected a string, number, or boolean\n  help: use `%{server/*}` for each value",
        ),
        (
            json!({"list": []}),
            "%{list}",
            "invalid value at `file:list` for `%{list}`: found an array of 0 elements, expected a string, number, or boolean",
        ),
    ] {
        assert_eq!(lookup_error(value, &[word]).to_string(), expected, "{word}");
    }
}

#[test]
fn escaped_colons_are_ordinary_key_characters() {
    assert_eq!(
        commands(
            json!({"a:b": "x", "K:x": "y", "key": {"c": "z"}}),
            &[r"%{a\:b}", r"%{file:K\:x}", "%{file:key/c}"]
        ),
        lines(&[&["x", "y", "z"]])
    );
}

#[test]
fn value_selectors_keep_globstar_and_many_wildcards() {
    let value = json!({"a": {"b": {"target": "t1"}}});
    assert_eq!(
        commands(value.clone(), &["%{**/target}"]),
        lines(&[&["t1"]])
    );
    assert_eq!(commands(value, &["%{*/*/target}"]), lines(&[&["t1"]]));
}

#[test]
fn key_selectors_render_the_whole_matched_key() {
    let value = json!({"out": {"lib-b": 1, "bin-a": 2, "lib-a": 3}});
    assert_eq!(
        commands(value.clone(), &["%{out/lib-*|key}"]),
        lines(&[&["lib-b"], &["lib-a"]])
    );
    assert_eq!(
        commands(value.clone(), &["%{out/?ib-b|key}"]),
        lines(&[&["lib-b"]])
    );
    assert_eq!(
        commands(value, &["%{out/[bl]*-a|key}"]),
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
        commands(value, &["%{builds/{gnu,musl}/target|key}"]),
        lines(&[&["musl"], &["gnu"]])
    );
}

#[test]
fn key_selectors_do_not_form_their_own_axis() {
    let value = json!({"a": {"x": "1", "y": "2"}, "b": {"x": "3", "z": "4"}});
    assert!(matches!(
        expand_error(value, &["%{a/*|key}", "%{b/*}"], Some(Strategy::Loop)),
        ExpandError::LoopMismatch { .. }
    ));
}

#[test]
fn keys_with_dots_and_spaces_are_one_argument() {
    assert_eq!(
        commands(json!({"m": {"a.b c": "v", "d": "w"}}), &["%{m/*|key}"]),
        lines(&[&["a.b c"], &["d"]])
    );
}

#[test]
fn patterns_with_the_same_segments_share_one_slot() {
    let document = json!({"a": {"x": "1", "y": "2"}});
    let words = ["echo", "%{a/*}", r"%{\a/*}"];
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
        commands(document.clone(), &["echo", r"%{a/\*}"]),
        lines(&[&["echo", "star"]])
    );
    // `a.\*` matches once, so it is a constant beside the varying `a.*`.
    assert_eq!(
        commands(document, &["echo", "%{a/*}", r"%{a/\*}"]),
        lines(&[&["echo", "star", "star"], &["echo", "1", "star"]])
    );
}

#[test]
fn loop_pairs_an_array_with_an_object_keyed_by_the_same_indices() {
    let value = json!({"target": {"1": "b", "0": "a"}, "profile": ["dev", "release"]});
    assert_eq!(
        argv(
            value,
            &["%{target/*}", "%{profile/*}"],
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
        argv(value, &["%{a/**/t}", "%{b/**/t}"], Some(Strategy::Loop)).unwrap(),
        lines(&[&["1", "3"], &["2", "4"]])
    );
}

#[test]
fn a_key_selector_renders_an_empty_key() {
    assert_eq!(
        commands(json!({"": "x", "y": "z"}), &["%{*|key}"]),
        lines(&[&[""], &["y"]])
    );
}

#[test]
fn a_negated_class_stays_inside_one_key() {
    let value = json!({"a": {"b": "nested"}, "acb": "ok"});
    assert_eq!(commands(value, &["%{a[!x]b}"]), lines(&[&["ok"]]));
}

/// Distinct patterns that each compile alone but are too large to match
/// together, each short enough to be one command-line argument.
fn oversized_words() -> Vec<String> {
    (0..8)
        .map(|index| format!("%{{k{index}/{}}}", "[!a]".repeat(30_000)))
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
    assert!(patterns[0].starts_with("k0/[!a]"));
}

fn labels(
    value: serde_json::Value,
    words: &[&str],
    strategy: Option<Strategy>,
) -> Vec<Option<String>> {
    let template = Template::parse(words, &file()).unwrap();
    expand(&sources(&value), &template, strategy)
        .unwrap()
        .iter()
        .map(|command| command.label().map(str::to_owned))
        .collect()
}

#[test]
fn label_is_the_capture_of_a_single_axis() {
    let value = json!({"hello": {"zz": "World", "aa": "Brazil"}});

    assert_eq!(
        labels(value, &["echo", "%{hello/*}"], None),
        [Some("zz".to_owned()), Some("aa".to_owned())]
    );
}

#[test]
fn label_is_absent_without_a_varying_axis() {
    assert_eq!(labels(json!({"a": "x"}), &["echo", "%{a}"], None), [None]);
    assert_eq!(labels(json!({"a": "x"}), &["echo"], None), [None]);
}

#[test]
fn label_of_a_loop_drops_repeated_captures() {
    let value = json!({"a": {"gnu": "x", "msvc": "y"}, "b": {"gnu": "p", "msvc": "q"}});

    assert_eq!(
        labels(value, &["%{a/*}", "%{b/*}"], Some(Strategy::Loop)),
        [Some("gnu".to_owned()), Some("msvc".to_owned())]
    );
}

#[test]
fn label_of_a_matrix_joins_the_axes_with_commas() {
    let value = json!({"a": {"x": "1", "y": "2"}, "b": {"p": "3", "q": "4"}});

    assert_eq!(
        labels(value, &["%{a/*}", "%{b/*}"], Some(Strategy::Matrix)),
        ["x,p", "x,q", "y,p", "y,q"].map(|label| Some(label.to_owned()))
    );
}

fn named(
    documents: &[(&str, serde_json::Value)],
    words: &[&str],
    strategy: Option<Strategy>,
) -> Result<Vec<Vec<String>>, Error> {
    let sources: Vec<(SourceName, serde_json::Value)> = documents
        .iter()
        .map(|(name, value)| (name.parse().unwrap(), value.clone()))
        .collect();
    let names: Vec<SourceName> = sources.iter().map(|(name, _)| name.clone()).collect();
    let template = Template::parse(words, &names).unwrap();
    expand(&sources, &template, strategy)
        .map(|commands| commands.into_iter().map(|command| command.argv()).collect())
}

#[test]
fn an_inline_list_needs_no_source() {
    assert_eq!(
        named(&[], &["cargo", "%{lit:{fmt,clippy}}"], None).unwrap(),
        lines(&[&["cargo", "fmt"], &["cargo", "clippy"]])
    );
}

#[test]
fn equal_inline_lists_share_an_axis() {
    assert_eq!(
        named(
            &[],
            &["echo", "%{lit:{fmt,clippy}}", "%{lit:{fmt,clippy}}.log"],
            None
        )
        .unwrap(),
        lines(&[
            &["echo", "fmt", "fmt.log"],
            &["echo", "clippy", "clippy.log"]
        ])
    );
    assert!(matches!(
        named(&[], &["%{lit:{a,b}}", "%{lit:{b,a}}"], None),
        Err(Error::Expand(ExpandError::StrategyRequired { .. }))
    ));
}

#[test]
fn an_inline_list_expands_groups_like_shell_braces() {
    assert_eq!(
        named(&[], &[r"%{lit:{a,b}-{x,{y,z\,}}}"], None).unwrap(),
        lines(&[&["a-x"], &["a-y"], &["a-z,"], &["b-x"], &["b-y"], &["b-z,"]])
    );
    assert_eq!(
        named(&[], &["%{lit:only}", "%{lit:}"], None).unwrap(),
        lines(&[&["only", ""]])
    );
}

#[test]
fn the_same_pattern_on_two_sources_is_two_axes() {
    let a = json!({"t": {"x": "a1", "y": "a2"}});
    let b = json!({"t": {"x": "b1", "y": "b2"}});
    let documents = [("a", a), ("b", b)];
    let words = ["%{a:t/*}", "%{b:t/*}"];

    assert!(matches!(
        named(&documents, &words, None),
        Err(Error::Expand(ExpandError::StrategyRequired { .. }))
    ));
    assert_eq!(
        named(&documents, &words, Some(Strategy::Loop)).unwrap(),
        lines(&[&["a1", "b1"], &["a2", "b2"]])
    );
}

#[test]
fn loop_pairs_documents_by_key_and_lists_by_position() {
    let a = json!({"targets": {"linux": "a-linux", "mac": "a-mac"}});
    let b = json!({"targets": {"mac": "b-mac", "linux": "b-linux"}});
    let documents = [("a", a), ("b", b)];

    assert_eq!(
        named(
            &documents,
            &["%{lit:{fast,slow}}", "%{a:targets/*}", "%{b:targets/*}"],
            Some(Strategy::Loop)
        )
        .unwrap(),
        lines(&[&["fast", "a-linux", "b-linux"], &["slow", "a-mac", "b-mac"]])
    );
    match named(
        &documents,
        &["%{lit:{fast,slow,extra}}", "%{a:targets/*}"],
        Some(Strategy::Loop),
    ) {
        Err(Error::Expand(ExpandError::LoopMismatch { first, other })) => {
            assert_eq!(
                (first.as_str(), other.as_str()),
                ("a:targets/*", "lit:{fast,slow,extra}")
            );
        }
        other => panic!("expected a loop mismatch, got {other:?}"),
    }
}

#[test]
fn loop_pairs_lists_by_position_without_a_document() {
    assert_eq!(
        named(&[], &["%{lit:{a,b}}", "%{lit:{x,y}}"], Some(Strategy::Loop)).unwrap(),
        lines(&[&["a", "x"], &["b", "y"]])
    );
    assert_eq!(
        named(
            &[],
            &["%{lit:{a,b}}", "%{lit:{x,y}}"],
            Some(Strategy::Matrix)
        )
        .unwrap(),
        lines(&[&["a", "x"], &["a", "y"], &["b", "x"], &["b", "y"]])
    );
}

#[test]
fn a_list_value_is_its_own_label() {
    let sources: Vec<(SourceName, serde_json::Value)> =
        vec![("a".parse().unwrap(), json!({"t": {"linux": 1, "mac": 2}}))];
    let names = ["a".parse().unwrap()];
    let template = Template::parse(["%{lit:{fast,slow}}", "%{t/*}"], &names).unwrap();
    let labels: Vec<_> = expand(&sources, &template, Some(Strategy::Loop))
        .unwrap()
        .iter()
        .map(|command| command.label().map(str::to_owned))
        .collect();
    assert_eq!(
        labels,
        [Some("fast,linux".to_owned()), Some("slow,mac".to_owned())]
    );
}

#[test]
fn lookup_errors_name_the_source() {
    let error = named(
        &[("a", json!({"x": 1})), ("b", json!({"y": {}}))],
        &["%{a:x}", "%{b:y}"],
        None,
    )
    .unwrap_err();
    assert_eq!(
        error.to_string(),
        "invalid value at `b:y` for `%{b:y}`: found an object with 0 keys, expected a string, number, or boolean"
    );
}

#[test]
fn a_source_missing_from_expand_is_an_error() {
    let names = ["a".parse().unwrap()];
    let template = Template::parse(["%{a:x}"], &names).unwrap();
    assert!(matches!(
        expand(&[], &template, None),
        Err(Error::Expand(ExpandError::UnknownSource(name))) if name == "a"
    ));
}
