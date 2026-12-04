use std::fs;
use std::path::Path;
use std::process::Command;

use tempfile::tempdir;
use vai::{
    Cmd, Error, SourceName, Strategy, Template, expand, load_config, render_command, render_shell,
};

fn file() -> Vec<SourceName> {
    vec!["file".parse().unwrap()]
}

fn sources(value: &serde_json::Value) -> Vec<(SourceName, serde_json::Value)> {
    vec![("file".parse().unwrap(), value.clone())]
}

fn shell(arguments: &[&str]) -> String {
    let owned: Vec<String> = arguments.iter().map(|value| value.to_string()).collect();
    render_shell(&owned).unwrap()
}

fn expand_file(path: &Path, words: &[&str]) -> Vec<Cmd> {
    let value = load_config(path).unwrap();
    let template = Template::parse(words, &file()).unwrap();
    expand(&sources(&value), &template, None).unwrap()
}

#[test]
fn loads_a_datetime_into_a_command() {
    let directory = tempdir().unwrap();
    let path = directory.path().join("params.toml");
    fs::write(&path, "when = 2026-08-13\n").unwrap();

    let command = expand_file(&path, &["echo", "%{when}"]);

    assert_eq!(command[0].argv(), ["echo", "2026-08-13"]);
}

#[test]
fn preserves_key_order_in_both_formats() {
    let directory = tempdir().unwrap();
    let toml_path = directory.path().join("params.toml");
    let json_path = directory.path().join("params.json");
    fs::write(&toml_path, "[opts]\nzeta = 1\nalpha = 2\nmid = 3\n").unwrap();
    fs::write(&json_path, r#"{"opts":{"zeta":1,"alpha":2,"mid":3}}"#).unwrap();

    for path in [toml_path, json_path] {
        let commands = expand_file(&path, &["%{opts/*}"]);
        let values: Vec<_> = commands.into_iter().map(|command| command.argv()).collect();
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

    let commands = expand_file(&path, &["%{target/*/name}"]);
    let values: Vec<_> = commands.into_iter().map(|command| command.argv()).collect();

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
fn shell_rendering_leaves_safe_tokens_unquoted() {
    assert_eq!(
        shell(&["--seed", "42", "path/to/file.txt"]),
        "--seed 42 path/to/file.txt"
    );
}

#[test]
fn shell_rendering_quotes_empty_and_unsafe_arguments() {
    assert_eq!(shell(&[""]), "''");
    assert_eq!(shell(&["two words"]), "'two words'");
    assert_eq!(shell(&["$HOME"]), "'$HOME'");
    assert_eq!(shell(&["it's"]), r#""it's""#);
    assert_eq!(shell(&["line\nbreak"]), "'line\nbreak'");
}

/// An argument needing both quoting styles is spliced, relying on adjacent
/// quoted segments concatenating into one shell word.
#[test]
fn shell_rendering_splices_mixed_quoting_styles() {
    assert_eq!(shell(&["it's $HOME"]), r#""it's "'$HOME'"#);
}

#[test]
fn shell_rendering_rejects_an_embedded_nul() {
    let arguments = vec!["safe".to_string(), "with\0nul".to_string()];

    let error = render_shell(&arguments).unwrap_err();

    assert!(matches!(&error, Error::Unquotable(argument) if argument == "with\0nul"));
    assert!(error.to_string().contains(r"with\0nul"));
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

#[test]
fn a_command_splits_off_the_program_and_renders_what_it_would_run() {
    let value = load_config_from("name = \"a b\"\n");
    let command = expand(
        &sources(&value),
        &Template::parse(["prog", "sub", "%{name}"], &file()).unwrap(),
        Some(Strategy::Loop),
    )
    .unwrap()
    .pop()
    .unwrap();

    assert_eq!(command.program(), Some("prog"));
    assert_eq!(command.args(), ["sub", "a b"]);
    assert_eq!(command.argv(), ["prog", "sub", "a b"]);

    let process = Command::try_from(&command).unwrap();
    assert_eq!(argv(&process), ["prog", "sub", "a b"]);
    assert_eq!(render_command(&process).unwrap(), "prog sub 'a b'");
}

fn load_config_from(source: &str) -> serde_json::Value {
    let directory = tempdir().unwrap();
    let path = directory.path().join("params.toml");
    fs::write(&path, source).unwrap();
    load_config(&path).unwrap()
}

fn argv(command: &Command) -> Vec<&str> {
    std::iter::once(command.get_program())
        .chain(command.get_args())
        .map(|argument| argument.to_str().unwrap())
        .collect()
}
