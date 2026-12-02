use std::fs;
use std::io::Write;
use std::process::{Command, Output, Stdio};

use tempfile::TempDir;

fn command(arguments: &[&str]) -> Command {
    let mut command = Command::new(env!("CARGO_BIN_EXE_vai"));
    command.args(arguments);
    command
}

fn vai(arguments: &[&str]) -> Output {
    command(arguments).output().unwrap()
}

fn vai_stdin(arguments: &[&str], input: &str) -> Output {
    let mut child = command(arguments)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    child
        .stdin
        .take()
        .unwrap()
        .write_all(input.as_bytes())
        .unwrap();
    child.wait_with_output().unwrap()
}

fn fixture(config: &str) -> (TempDir, String) {
    let directory = tempfile::tempdir().unwrap();
    let config_path = directory.path().join("params.toml");
    fs::write(&config_path, config).unwrap();
    (directory, config_path.to_string_lossy().into_owned())
}

#[track_caller]
fn assert_stdout(output: Output, expected: &str) {
    let stderr = String::from_utf8(output.stderr).unwrap();
    assert!(output.status.success(), "{stderr}");
    assert_eq!(String::from_utf8(output.stdout).unwrap(), expected);
}

#[track_caller]
fn assert_failure(output: Output, code: i32, message: &str) {
    let stderr = String::from_utf8(output.stderr).unwrap();
    assert_eq!(output.status.code(), Some(code), "{stderr}");
    assert!(output.stdout.is_empty(), "{stderr}");
    assert!(stderr.contains(message), "{stderr}");
}

const TARGETS: &str = "\
[target]
zz = \"wasm32\"
aa = \"x86_64\"

[profile]
aa = \"release\"
zz = \"dev\"
";

#[test]
fn prints_one_line_per_command() {
    let (_directory, config) = fixture(TARGETS);

    assert_stdout(
        vai(&[&config, "--", "cargo", "build", "--target", "%{target.*}"]),
        "cargo build --target wasm32\ncargo build --target x86_64\n",
    );
}

#[test]
fn prints_a_blank_line_for_an_empty_template() {
    let (_directory, config) = fixture("name = \"x\"\n");

    assert_stdout(vai(&[&config]), "\n");
}

#[test]
fn quotes_values_and_keeps_argument_boundaries() {
    let (_directory, config) = fixture("text = \"a b\"\n");

    assert_stdout(vai(&[&config, "--", "echo", "%{text}"]), "echo 'a b'\n");
}

#[test]
fn a_later_double_dash_is_a_template_word() {
    let (_directory, config) = fixture("");

    assert_stdout(
        vai(&[&config, "--", "echo", "--", "--check"]),
        "echo -- --check\n",
    );
}

#[test]
fn loop_and_matrix_are_selected_with_the_strategy_flag() {
    let (_directory, config) = fixture(TARGETS);
    let words = ["--", "echo", "%{target.*}", "%{profile.*}"];

    let mut looped = vec![config.as_str(), "-s", "loop"];
    looped.extend(words);
    assert_stdout(vai(&looped), "echo wasm32 dev\necho x86_64 release\n");

    let mut crossed = vec![config.as_str(), "-s", "matrix"];
    crossed.extend(words);
    assert_stdout(
        vai(&crossed),
        "echo wasm32 release\necho wasm32 dev\necho x86_64 release\necho x86_64 dev\n",
    );
}

#[test]
fn check_is_silent_and_still_requires_a_strategy() {
    let (_directory, config) = fixture(TARGETS);

    assert_stdout(vai(&[&config, "--check"]), "");
    assert_stdout(
        vai(&[
            &config,
            "--check",
            "-s",
            "loop",
            "--",
            "echo",
            "%{target.*}",
            "%{profile.*}",
        ]),
        "",
    );
    assert_failure(
        vai(&[
            &config,
            "--check",
            "--",
            "echo",
            "%{target.*}",
            "%{profile.*}",
        ]),
        1,
        "-s loop",
    );
}

#[test]
fn invalid_templates_report_the_argument_and_offset() {
    let (_directory, config) = fixture("");

    assert_failure(
        vai(&[&config, "--", "echo", "%{a..b}"]),
        1,
        "argument 1 at byte 4",
    );
}

#[test]
fn invalid_values_report_the_path() {
    let (_directory, config) = fixture("[target.zz]\nname = 1\n");

    for arguments in [
        vec![config.as_str(), "--", "%{target.*}"],
        vec![config.as_str(), "--check", "--", "%{target.*}"],
        vec![config.as_str(), "--exec", "--", "%{target.*}"],
    ] {
        assert_failure(vai(&arguments), 1, "target.zz");
    }
}

#[test]
fn an_invalid_file_is_reported_before_a_bad_template() {
    let (_directory, config) = fixture("not toml");

    assert_failure(vai(&[&config, "--", "%{"]), 1, "failed to parse");
}

#[test]
fn an_unquotable_value_prints_nothing() {
    let directory = tempfile::tempdir().unwrap();
    let config = directory.path().join("params.json");
    fs::write(&config, r#"{"text":{"zz":"ok","aa":"a\u0000b"}}"#).unwrap();

    assert_failure(
        vai(&[config.to_str().unwrap(), "--", "echo", "%{text.*}"]),
        1,
        "shell syntax",
    );
}

#[test]
fn conflicting_modes_are_usage_errors() {
    let (_directory, config) = fixture("");

    for flags in [
        &["--check", "--exec"][..],
        &["--check", "-n"],
        &["--check", "-n", "--exec"],
        &["--exec=true"],
        &["-n"],
        &["-s", "diagonal"],
        &["--keep-going"],
        &["--check", "--keep-going"],
        &["--check", "--exec", "--keep-going"],
    ] {
        let mut arguments = vec![config.as_str()];
        arguments.extend(flags);
        assert_eq!(vai(&arguments).status.code(), Some(2), "{flags:?}");
    }
}

#[test]
fn exec_and_dry_run_reject_an_empty_template() {
    let (_directory, config) = fixture("name = \"x\"\n");

    assert_failure(vai(&[&config, "--exec"]), 1, "the template is empty");
    assert_failure(vai(&[&config, "--exec", "-n"]), 1, "the template is empty");
}

#[cfg(unix)]
#[test]
fn exec_preserves_argument_boundaries() {
    let (_directory, config) = fixture("text = \"a;b\"\n");

    assert_stdout(
        vai(&[
            &config,
            "--exec",
            "--",
            "sh",
            "-c",
            r#"printf '<%s>\n' "$@""#,
            "argv",
            "--",
            "%{text}",
            "two words",
            "$HOME",
        ]),
        "<-->\n<a;b>\n<two words>\n<$HOME>\n",
    );
}

#[cfg(unix)]
#[test]
fn exec_propagates_exit_codes_and_signals() {
    let (_directory, config) = fixture("");

    assert_eq!(
        vai(&[&config, "--exec", "--", "sh", "-c", "exit 7"])
            .status
            .code(),
        Some(7)
    );
    assert_eq!(
        vai(&[&config, "--exec", "--", "sh", "-c", "kill -TERM $$"])
            .status
            .code(),
        Some(128 + 15)
    );
}

#[cfg(unix)]
#[test]
fn exec_stops_at_the_first_nonzero_status() {
    let directory = tempfile::tempdir().unwrap();
    let first = directory.path().join("first");
    let second = directory.path().join("second");
    let config = directory.path().join("params.toml");
    fs::write(
        &config,
        format!(
            "script = [\n  \"touch {}; exit 2\",\n  \"touch {}\",\n]\n",
            first.display(),
            second.display()
        ),
    )
    .unwrap();

    let output = vai(&[
        config.to_str().unwrap(),
        "--exec",
        "--",
        "sh",
        "-c",
        "%{script.*}",
    ]);

    assert_eq!(output.status.code(), Some(2), "{output:?}");
    assert!(first.exists());
    assert!(!second.exists());
}

#[cfg(unix)]
#[test]
fn keep_going_runs_every_command_and_exits_with_the_first_failure() {
    let directory = tempfile::tempdir().unwrap();
    let markers: Vec<_> = ["a", "b", "c"]
        .iter()
        .map(|name| directory.path().join(name))
        .collect();
    let config = directory.path().join("params.toml");
    fs::write(
        &config,
        format!(
            "script = [\n  \"touch {}; exit 0\",\n  \"touch {}; exit 3\",\n  \"touch {}; exit 5\",\n]\n",
            markers[0].display(),
            markers[1].display(),
            markers[2].display()
        ),
    )
    .unwrap();

    let output = vai(&[
        config.to_str().unwrap(),
        "--exec",
        "--keep-going",
        "--",
        "sh",
        "-c",
        "%{script.*}",
    ]);

    assert_eq!(output.status.code(), Some(3), "{output:?}");
    for marker in &markers {
        assert!(marker.exists(), "{}", marker.display());
    }
}

#[cfg(unix)]
#[test]
fn keep_going_continues_after_a_command_that_cannot_be_spawned() {
    let directory = tempfile::tempdir().unwrap();
    let marker = directory.path().join("ran");
    let config = directory.path().join("params.toml");
    fs::write(
        &config,
        format!(
            "program = [\"/nonexistent/vai-test-program\", \"touch\"]\narg = \"{}\"\n",
            marker.display()
        ),
    )
    .unwrap();

    let output = vai(&[
        config.to_str().unwrap(),
        "--exec",
        "--keep-going",
        "--",
        "%{program.*}",
        "%{arg}",
    ]);

    assert_eq!(output.status.code(), Some(1), "{output:?}");
    assert!(marker.exists());
}

#[test]
fn exec_echoes_each_command_to_stderr_before_running_it() {
    let (_directory, config) = fixture(TARGETS);

    let output = vai(&[&config, "--exec", "--", "echo", "%{target.*}"]);

    assert!(output.status.success(), "{output:?}");
    assert_eq!(
        String::from_utf8(output.stdout).unwrap(),
        "wasm32\nx86_64\n"
    );
    assert_eq!(
        String::from_utf8(output.stderr).unwrap(),
        "echo wasm32\necho x86_64\n"
    );
}

#[test]
fn the_echo_matches_dry_run() {
    let (_directory, config) = fixture("text = [\"a b\", \"$HOME\", \"it's\"]\n");
    let words = ["--", "echo", "%{text.*}"];

    let mut exec = vec![config.as_str(), "--exec"];
    exec.extend(words);
    let mut dry_run = vec![config.as_str(), "--exec", "-n"];
    dry_run.extend(words);

    let exec = vai(&exec);
    let dry_run = vai(&dry_run);
    assert!(exec.status.success(), "{exec:?}");
    assert!(dry_run.status.success(), "{dry_run:?}");
    assert_eq!(exec.stderr, dry_run.stdout);
}

#[test]
fn exec_reports_a_missing_program() {
    let (_directory, config) = fixture("");

    assert_failure(
        vai(&[&config, "--exec", "--", "vai-no-such-program"]),
        1,
        "failed to execute `vai-no-such-program`",
    );
}

#[test]
fn dry_run_prints_the_exec_commands() {
    let (_directory, config) = fixture(TARGETS);
    let words = ["--", "echo", "%{target.*}"];

    let mut printed = vec![config.as_str()];
    printed.extend(words);
    let mut dry_run = vec![config.as_str(), "--exec", "-n"];
    dry_run.extend(words);

    let printed = vai(&printed);
    let dry_run = vai(&dry_run);
    assert!(printed.status.success());
    assert_eq!(printed.stdout, dry_run.stdout);
    assert_eq!(
        String::from_utf8(dry_run.stdout).unwrap(),
        "echo wasm32\necho x86_64\n"
    );
}

#[test]
fn reads_standard_input() {
    assert_stdout(
        vai_stdin(
            &["-", "--format", "toml", "--", "echo", "%{name}"],
            "name = \"a b\"\n",
        ),
        "echo 'a b'\n",
    );
    assert_stdout(
        vai_stdin(
            &["-", "--format", "json", "--", "echo", "%{*}"],
            r#"{"zz":1,"aa":2}"#,
        ),
        "echo 1\necho 2\n",
    );
    assert_failure(vai(&["-"]), 1, "--format");
}

#[test]
fn extensionless_paths_require_a_format() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("params");
    fs::write(&path, "name = \"a b\"\n").unwrap();
    let path = path.to_str().unwrap();

    assert_failure(vai(&[path]), 1, "--format");
    assert_stdout(
        vai(&[path, "--format", "toml", "--", "echo", "%{name}"]),
        "echo 'a b'\n",
    );
}

#[test]
fn config_is_required() {
    assert_eq!(vai(&[]).status.code(), Some(2));
    assert_eq!(vai(&["--exec"]).status.code(), Some(2));
}

#[cfg(unix)]
#[test]
fn exec_does_not_consume_the_config() {
    let (_directory, config) = fixture("");

    assert_stdout(vai(&["--exec", &config, "--", "echo", "ok"]), "ok\n");
}

#[cfg(unix)]
#[test]
fn nothing_runs_when_a_later_placeholder_fails_to_expand() {
    let directory = tempfile::tempdir().unwrap();
    let marker = directory.path().join("ran");
    let config = directory.path().join("params.toml");
    fs::write(&config, "script = [\"a\", \"b\"]\n").unwrap();
    let touch = format!("touch {}", marker.display());

    assert_failure(
        vai(&[
            config.to_str().unwrap(),
            "--exec",
            "--",
            "sh",
            "-c",
            &touch,
            "%{script.*}",
            "%{missing}",
        ]),
        1,
        "missing key",
    );
    assert!(!marker.exists());
}

#[test]
fn a_strategy_applies_to_exec_and_dry_run() {
    let (_directory, config) = fixture(
        "[target]\nzz = \"wasm\"\naa = \"gnu\"\n[profile]\naa = \"release\"\nzz = \"dev\"\n",
    );
    let words = ["--", "echo", "%{target.*}", "%{profile.*}"];

    for (flags, expected) in [
        (
            &["-s", "loop", "--exec", "-n"][..],
            "echo wasm dev\necho gnu release\n",
        ),
        (
            &["-s", "matrix", "--exec", "-n"][..],
            "echo wasm release\necho wasm dev\necho gnu release\necho gnu dev\n",
        ),
    ] {
        let mut arguments = vec![config.as_str()];
        arguments.extend(flags);
        arguments.extend(words);
        assert_stdout(vai(&arguments), expected);
    }
}

#[test]
fn an_escaped_dot_names_a_key_that_contains_one() {
    let directory = tempfile::tempdir().unwrap();
    let config = directory.path().join("params.json");
    fs::write(&config, r#"{"a.b":{"c":"hit"},"a":{"b":"miss"}}"#).unwrap();

    assert_stdout(
        vai(&[config.to_str().unwrap(), "--", "echo", r"%{a\.b.c}"]),
        "echo hit\n",
    );
}

#[test]
fn json_arguments_pass_through_without_escaping() {
    let (_directory, config) = fixture("");

    assert_stdout(
        vai(&[&config, "--", "echo", r#"{"a":1}"#]),
        "echo '{\"a\":1}'\n",
    );
}
