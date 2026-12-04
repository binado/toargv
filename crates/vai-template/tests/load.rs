#![cfg(feature = "load")]

use std::fs;
use std::path::Path;

use tempfile::tempdir;
use vai_template::{Error, Expander, Expansion, Template, load_config};

fn expand_file(path: &Path, words: &[&str]) -> Vec<Expansion> {
    let value = load_config(path).unwrap();
    let template = Template::parse(words).unwrap();
    Expander::new(&template).source(&value).expand().unwrap()
}

#[test]
fn loads_a_datetime_into_a_command() {
    let directory = tempdir().unwrap();
    let path = directory.path().join("params.toml");
    fs::write(&path, "when = 2026-08-13\n").unwrap();

    let command = expand_file(&path, &["echo", "%{file:when}"]);

    assert_eq!(command[0].words(), ["echo", "2026-08-13"]);
}

#[test]
fn preserves_key_order_in_both_formats() {
    let directory = tempdir().unwrap();
    let toml_path = directory.path().join("params.toml");
    let json_path = directory.path().join("params.json");
    fs::write(&toml_path, "[opts]\nzeta = 1\nalpha = 2\nmid = 3\n").unwrap();
    fs::write(&json_path, r#"{"opts":{"zeta":1,"alpha":2,"mid":3}}"#).unwrap();

    for path in [toml_path, json_path] {
        let commands = expand_file(&path, &["%{file:opts/*}"]);
        let values: Vec<_> = commands
            .into_iter()
            .map(|command| command.words().to_vec())
            .collect();
        assert_eq!(values, [["1"], ["2"], ["3"]]);
    }
}

#[test]
fn nested_toml_tables_keep_file_order() {
    let directory = tempdir().unwrap();
    let path = directory.path().join("params.toml");
    fs::write(
        &path,
        "[target.zeta]\nname = \"wasm\"\n[target.alpha]\nname = \"gnu\"\n[target.mid]\nname = \"msvc\"\n",
    )
    .unwrap();

    let commands = expand_file(&path, &["%{file:target/*/name}"]);
    let values: Vec<_> = commands
        .into_iter()
        .map(|command| command.words().to_vec())
        .collect();

    assert_eq!(values, [["wasm"], ["gnu"], ["msvc"]]);
}

#[test]
fn the_extension_names_the_format() {
    let directory = tempdir().unwrap();
    let path = directory.path().join("config.toml");
    fs::write(&path, r#"{"value":1}"#).unwrap();
    assert!(matches!(
        load_config(&path).unwrap_err(),
        Error::ParseConfig { format: "TOML", .. }
    ));

    let path = directory.path().join("config.yaml");
    fs::write(&path, "value = 1").unwrap();
    assert!(matches!(
        load_config(&path).unwrap_err(),
        Error::UnsupportedConfigFormat(_)
    ));
}

#[test]
fn an_extensionless_path_is_read_by_content() {
    let directory = tempdir().unwrap();
    let path = directory.path().join("config");
    let cases = [
        ("{\"zz\":1,\"aa\":2}", serde_json::json!({"zz": 1, "aa": 2})),
        ("  [1, 2]", serde_json::json!([1, 2])),
        ("[1]", serde_json::json!([1])),
        (
            "[table]\nkey = 1\n",
            serde_json::json!({"table": {"key": 1}}),
        ),
        (
            "[[bin]]\nname = \"a\"\n",
            serde_json::json!({"bin": [{"name": "a"}]}),
        ),
        ("value = 1\n", serde_json::json!({"value": 1})),
        ("", serde_json::json!({})),
    ];
    for (contents, expected) in cases {
        fs::write(&path, contents).unwrap();
        assert_eq!(load_config(&path).unwrap(), expected, "{contents:?}");
    }
}

#[test]
fn a_bracketed_document_reports_the_likelier_parser() {
    let directory = tempdir().unwrap();
    let path = directory.path().join("config");
    for (contents, expected) in [("[table]\nkey = \n", "TOML"), ("[1, 2,", "JSON")] {
        fs::write(&path, contents).unwrap();
        match load_config(&path).unwrap_err() {
            Error::ParseConfig { format, .. } => assert_eq!(format, expected, "{contents:?}"),
            other => panic!("{other:?}"),
        }
    }
}

#[test]
fn loads_json_and_normalizes_toml_datetimes() {
    let directory = tempdir().unwrap();
    let json_path = directory.path().join("config.json");
    let toml_path = directory.path().join("config.toml");
    fs::write(&json_path, r#"{"nested":{"value":3}}"#).unwrap();
    fs::write(
        &toml_path,
        "date = 2026-08-13\ntime = 10:30:00\nwhen = 2026-08-13T10:30:00Z\n",
    )
    .unwrap();

    assert_eq!(load_config(&json_path).unwrap()["nested"]["value"], 3);
    assert_eq!(load_config(&toml_path).unwrap()["date"], "2026-08-13");
    assert_eq!(load_config(&toml_path).unwrap()["time"], "10:30:00");
    assert_eq!(
        load_config(&toml_path).unwrap()["when"],
        "2026-08-13T10:30:00Z"
    );
}

#[test]
fn rejects_unknown_config_extensions() {
    let directory = tempdir().unwrap();
    let path = directory.path().join("config.yaml");
    fs::write(&path, "value: 1").unwrap();

    assert!(
        load_config(&path)
            .unwrap_err()
            .to_string()
            .contains(".toml")
    );
}
