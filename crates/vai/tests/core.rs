use std::fs;
use std::path::Path;

use std::ffi::OsString;
use tempfile::tempdir;

use vai::{Error, Format, load_cmd, load_config, render_command, render_shell, to_command};

fn shell(arguments: &[&str]) -> String {
    let owned: Vec<String> = arguments.iter().map(|value| value.to_string()).collect();
    render_shell(&owned).unwrap()
}

#[test]
fn loads_a_spec() {
    let directory = tempdir().unwrap();
    let path = directory.path().join("config.toml");
    fs::write(&path, "command = [\"p\"]\n[opts]\nwhen = 2026-08-13\n").unwrap();

    let cmd = load_cmd(&path, None).unwrap();

    assert_eq!(cmd.command(), ["p"]);
    assert_eq!(cmd.arguments(&[]).unwrap(), ["--when", "2026-08-13"]);
}

#[test]
fn preserves_key_order_in_both_formats() {
    let directory = tempdir().unwrap();
    let toml_path = directory.path().join("config.toml");
    let json_path = directory.path().join("config.json");
    fs::write(&toml_path, "[opts]\nzeta = 1\nalpha = 2\nmid = 3\n").unwrap();
    fs::write(&json_path, r#"{"opts":{"zeta":1,"alpha":2,"mid":3}}"#).unwrap();

    for path in [toml_path, json_path] {
        assert_eq!(
            load_cmd(&path, None).unwrap().arguments(&[]).unwrap(),
            ["--zeta", "1", "--alpha", "2", "--mid", "3"]
        );
    }
}

#[test]
fn styled_toml_subtables_keep_file_order() {
    let directory = tempdir().unwrap();
    let path = directory.path().join("config.toml");
    fs::write(
        &path,
        "[opts.zeta]\nvalue = 1\n[opts.alpha]\nvalue = 2\nassign = 'equals'\n[opts.mid]\nvalue = 3\n",
    )
    .unwrap();

    assert_eq!(
        load_cmd(&path, None).unwrap().arguments(&[]).unwrap(),
        ["--zeta", "1", "--alpha=2", "--mid", "3"]
    );
}

#[test]
fn format_overrides_the_extension() {
    let directory = tempdir().unwrap();
    for name in ["config", "config.yaml", "config.toml"] {
        let path = directory.path().join(name);
        fs::write(&path, r#"{"value":1}"#).unwrap();
        assert_eq!(load_config(&path, Some(Format::Json)).unwrap()["value"], 1);
    }
}

#[test]
fn a_missing_format_is_an_error() {
    let directory = tempdir().unwrap();
    let path = directory.path().join("config");
    fs::write(&path, "value = 1").unwrap();

    for source in [path.as_path(), Path::new("-")] {
        assert!(matches!(
            load_config(source, None).unwrap_err(),
            Error::MissingFormat(_)
        ));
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

    assert_eq!(load_config(&json_path, None).unwrap()["nested"]["value"], 3);
    assert_eq!(load_config(&toml_path, None).unwrap()["date"], "2026-08-13");
    assert_eq!(load_config(&toml_path, None).unwrap()["time"], "10:30:00");
    assert_eq!(
        load_config(&toml_path, None).unwrap()["when"],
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
        load_config(&path, None)
            .unwrap_err()
            .to_string()
            .contains(".toml")
    );
}

fn cmd(config: &str) -> vai::Cmd {
    let directory = tempdir().unwrap();
    let path = directory.path().join("config.toml");
    fs::write(&path, config).unwrap();
    load_cmd(&path, None).unwrap()
}

fn argv(command: &std::process::Command) -> Vec<&str> {
    std::iter::once(command.get_program())
        .chain(command.get_args())
        .map(|argument| argument.to_str().unwrap())
        .collect()
}

#[test]
fn to_command_places_the_program_prefix_arguments_and_extra() {
    let cmd = cmd("command = ['p', 'sub']\nargs = ['a b']\n[opts]\nxx = 1\n");

    let command = to_command(&cmd, None, &["-v".to_owned()]).unwrap();

    assert_eq!(argv(&command), ["p", "sub", "--xx", "1", "-v", "a b"]);
    assert_eq!(render_command(&command).unwrap(), "p sub --xx 1 -v 'a b'");
}

#[test]
fn to_command_uses_the_given_program_when_the_file_has_none() {
    let program = OsString::from("my program");
    let command = to_command(&cmd("args = ['a']"), Some(&program), &[]).unwrap();

    assert_eq!(argv(&command), ["my program", "a"]);
}

#[test]
fn to_command_needs_exactly_one_program() {
    let program = OsString::from("p");

    assert!(matches!(
        to_command(&cmd("command = ['q']"), Some(&program), &[]),
        Err(Error::CommandConflict)
    ));
    assert!(matches!(
        to_command(&cmd(""), None, &[]),
        Err(Error::MissingCommand)
    ));
}

#[test]
fn to_command_rejects_extra_a_spread_would_absorb() {
    let cmd = cmd("command = ['p']\n[opts]\nxx = { value = [1], list = 'spread' }\n");

    assert!(matches!(
        to_command(&cmd, None, &["extra".to_owned()]),
        Err(Error::AbsorbedExtra(_))
    ));
}
