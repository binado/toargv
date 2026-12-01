use std::ffi::OsString;
use std::fs;
use std::path::Path;
use std::process::Command;

use tempfile::tempdir;
use vai::spec::{CmdConfig, SemanticError};
use vai::{
    Cmd, Error, Format, Invocation, load_cmd_config, load_config, render_command, render_shell,
};

fn arguments(path: &Path) -> Vec<String> {
    load_cmd_config(path, None)
        .unwrap()
        .expand(&[])
        .unwrap()
        .arguments
}

fn shell(arguments: &[&str]) -> String {
    let owned: Vec<String> = arguments.iter().map(|value| value.to_string()).collect();
    render_shell(&owned).unwrap()
}

#[test]
fn loads_a_spec() {
    let directory = tempdir().unwrap();
    let path = directory.path().join("config.toml");
    fs::write(&path, "command = [\"p\"]\n[opts]\nwhen = 2026-08-13\n").unwrap();

    let expansion = load_cmd_config(&path, None).unwrap().expand(&[]).unwrap();

    assert_eq!(expansion.command, ["p"]);
    assert_eq!(expansion.arguments, ["--when", "2026-08-13"]);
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
            arguments(&path),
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

    assert_eq!(arguments(&path), ["--zeta", "1", "--alpha=2", "--mid", "3"]);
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

fn config(source: &str) -> CmdConfig {
    let directory = tempdir().unwrap();
    let path = directory.path().join("config.toml");
    fs::write(&path, source).unwrap();
    load_cmd_config(&path, None).unwrap()
}

fn cmd(config: &CmdConfig, program: Option<&str>, extra: &[&str]) -> Result<Cmd, Error> {
    let extra: Vec<String> = extra.iter().map(|value| value.to_string()).collect();
    Cmd::try_from(Invocation {
        config,
        program: program.map(OsString::from).as_deref(),
        extra: &extra,
    })
}

fn argv(command: &Command) -> Vec<&str> {
    std::iter::once(command.get_program())
        .chain(command.get_args())
        .map(|argument| argument.to_str().unwrap())
        .collect()
}

#[test]
fn loading_checks_the_schema_but_not_the_values() {
    let directory = tempdir().unwrap();
    let path = directory.path().join("config.toml");

    fs::write(&path, "opts = []").unwrap();
    assert!(matches!(
        load_cmd_config(&path, None),
        Err(Error::Schema(_))
    ));

    fs::write(&path, "command = []").unwrap();
    let config = load_cmd_config(&path, None).unwrap();
    assert!(matches!(
        cmd(&config, None, &[]),
        Err(Error::Semantic(SemanticError::InvalidValue { .. }))
    ));
}

#[test]
fn a_command_places_the_program_prefix_arguments_and_extra() {
    let config = config("command = ['p', 'sub']\nargs = ['a b']\n[opts]\nxx = 1\n");

    let cmd = cmd(&config, None, &["-v"]).unwrap();
    assert_eq!(cmd.program().unwrap(), "p");
    assert_eq!(cmd.args(), ["sub", "--xx", "1", "-v", "a b"]);
    assert_eq!(cmd.argv(), ["p", "sub", "--xx", "1", "-v", "a b"]);

    let command = Command::try_from(cmd).unwrap();
    assert_eq!(argv(&command), ["p", "sub", "--xx", "1", "-v", "a b"]);
    assert_eq!(render_command(&command).unwrap(), "p sub --xx 1 -v 'a b'");
}

#[test]
fn a_command_line_program_replaces_a_missing_command() {
    let config = config("args = ['a']");

    let command = Command::try_from(cmd(&config, Some("my program"), &[]).unwrap()).unwrap();

    assert_eq!(argv(&command), ["my program", "a"]);
}

#[test]
fn both_the_file_and_the_command_line_cannot_name_a_program() {
    let config = config("command = ['q']");

    assert!(matches!(
        cmd(&config, Some("p"), &[]),
        Err(Error::CommandConflict)
    ));
}

#[test]
fn without_a_program_a_command_can_be_printed_but_not_run() {
    let config = config("args = ['a b']\n[opts]\nxx = 1\n");

    let cmd = cmd(&config, None, &[]).unwrap();

    assert_eq!(cmd.program(), None);
    assert_eq!(cmd.argv(), ["--xx", "1", "a b"]);
    assert!(matches!(Command::try_from(cmd), Err(Error::MissingCommand)));
}

#[test]
fn a_spread_cannot_absorb_extra() {
    let config = config("command = ['p']\n[opts]\nxx = { value = [1], list = 'spread' }\n");

    assert!(matches!(
        cmd(&config, None, &["extra"]),
        Err(Error::Semantic(SemanticError::AbsorbedExtra { .. }))
    ));
    assert!(cmd(&config, None, &["-v"]).is_ok());
}

#[test]
fn an_invalid_file_is_reported_before_a_program_conflict() {
    let config = config("command = ['q']\nargs = [true]");

    assert!(matches!(
        cmd(&config, Some("p"), &[]),
        Err(Error::Semantic(_))
    ));
}
