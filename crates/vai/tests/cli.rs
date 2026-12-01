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
    let config_path = directory.path().join("config.toml");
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
    assert!(output.stdout.is_empty());
    assert!(stderr.contains(message), "{stderr}");
}

const README: &str = "\
command = [\"external-cli\", \"build\"]
args = [\"in.txt\", \"out.txt\"]

[opts]
versions = { value = [1, 2, 3], list = { join = \",\" } }
verbose = true

[style]
separator = true
";

const OPTS: &str = "args = [\"two words\"]\n[opts]\nname = \"a b\"\n";

#[cfg(unix)]
const PRINT_ARGV: &str = r#"
command = ["sh", "-c", 'printf "<%s>\n" "$@"', "argv"]
args = ["two words", "$HOME"]
[opts]
name = "a;b"
empty = ""
"#;

#[test]
fn prints_the_full_command() {
    let (_directory, config) = fixture(README);

    assert_stdout(
        vai(&[&config]),
        "external-cli build --versions '1,2,3' --verbose -- in.txt out.txt\n",
    );
}

#[test]
fn prints_only_arguments_without_a_command() {
    let (_directory, config) = fixture(OPTS);

    assert_stdout(vai(&[&config]), "--name 'a b' 'two words'\n");
}

#[test]
fn an_empty_config_prints_an_empty_line() {
    let (_directory, config) = fixture("");

    assert_stdout(vai(&[&config]), "\n");
}

#[test]
fn extra_goes_before_the_separator_and_is_not_consumed() {
    let (_directory, config) = fixture(README);

    assert_stdout(
        vai(&[&config, "--", "--check", "-n", "--exec", "{x}"]),
        "external-cli build --versions '1,2,3' --verbose --check -n --exec '{x}' -- in.txt out.txt\n",
    );
}

#[test]
fn invalid_specs_report_the_path() {
    let (_directory, config) = fixture("[opts]\nversions = { value = [1, {}] }\n");

    for arguments in [
        vec![&*config],
        vec![&*config, "--check"],
        vec![&*config, "--exec"],
    ] {
        assert_failure(vai(&arguments), 1, "opts.versions.value[1]");
    }
}

#[test]
fn check_is_silent_and_validates_extra() {
    let (_directory, config) =
        fixture("command = [\"missing-program\"]\n[style]\nlist = \"spread\"\n[opts]\nxx = [1]\n");

    assert_stdout(vai(&[&config, "--check"]), "");
    assert_stdout(vai(&[&config, "--check", "--", "-v"]), "");
    assert_failure(vai(&[&config, "--check", "--", "extra"]), 1, "`opts.xx`");
}

#[test]
fn check_rejects_a_spread_followed_by_args() {
    let (_directory, config) =
        fixture("args = [\"p\"]\n[opts]\nxx = { value = [1], list = 'spread' }\n");

    assert_failure(vai(&[&config, "--check"]), 1, "set `style.separator`");
}

#[test]
fn a_spread_rejects_positional_extra_in_every_mode() {
    let (_directory, config) =
        fixture("command = [\"missing-program\"]\n[opts]\nxx = { value = [1], list = 'spread' }\n");

    for flags in [&[][..], &["--exec"], &["--exec", "-n"]] {
        let mut arguments = vec![&*config];
        arguments.extend(flags);
        arguments.extend(["--", "extra"]);
        assert_failure(vai(&arguments), 1, "start the extra arguments with a flag");
    }
}

#[test]
fn check_rejects_invalid_values() {
    for (config, path) in [
        ("command = []", "command"),
        ("[opts]\n\"two words\" = 1", "opts.\"two words\""),
        (
            "[opts]\nversions = { value = [1, '2,3'], list = { join = ',' } }",
            "opts.versions.value[1]",
        ),
    ] {
        let (_directory, path_to_config) = fixture(config);
        assert_failure(vai(&[&path_to_config, "--check"]), 1, path);
    }
}

#[test]
fn conflicting_modes_are_usage_errors() {
    let (_directory, config) = fixture("");

    for flags in [
        &["--check", "--exec=true"][..],
        &["--check", "-n", "--exec=true"],
        &["--check", "--exec"],
        &["--check", "-n"],
        &["--exec="],
        // PROGRAM must be attached to --exec.
        &["--exec", "true"],
        &["-n", "--exec", "true"],
        &["-n"],
    ] {
        let mut arguments = vec![&*config];
        arguments.extend(flags);
        assert_eq!(vai(&arguments).status.code(), Some(2), "{flags:?}");
    }
}

#[test]
fn exec_requires_a_command() {
    let (_directory, config) = fixture(OPTS);

    assert_failure(vai(&[&config, "--exec"]), 1, "set `command`");
}

#[cfg(unix)]
#[test]
fn exec_preserves_argument_boundaries() {
    let (_directory, config) = fixture(PRINT_ARGV);

    assert_stdout(
        vai(&[&config, "--exec", "--", "ex tra"]),
        "<--name>\n<a;b>\n<--empty>\n<>\n<ex tra>\n<two words>\n<$HOME>\n",
    );
}

#[cfg(unix)]
#[test]
fn exec_propagates_exit_codes_and_signals() {
    let (_directory, exit) = fixture("command = [\"sh\", \"-c\", \"exit 7\"]");
    let (_directory, signal) = fixture("command = [\"sh\", \"-c\", \"kill -TERM $$\"]");

    assert_eq!(vai(&[&exit, "--exec"]).status.code(), Some(7));
    assert_eq!(vai(&[&signal, "--exec"]).status.code(), Some(128 + 15));
}

#[test]
fn exec_reports_a_missing_program() {
    let (_directory, config) = fixture("command = [\"vai-no-such-program\"]");

    assert_failure(
        vai(&[&config, "--exec"]),
        1,
        "failed to execute `vai-no-such-program`",
    );
}

#[cfg(unix)]
#[test]
fn exec_program_preserves_argument_boundaries() {
    let (_directory, config) = fixture("args = [\"two words\", \"$HOME\"]");

    assert_stdout(
        vai(&[&config, "--exec=printf", "--", "<%s>\n"]),
        "<two words>\n<$HOME>\n",
    );
}

#[cfg(unix)]
#[test]
fn exec_program_propagates_the_child_exit_code() {
    let (_directory, config) = fixture("[opts]\nc = \"exit 7\"\n");

    assert_eq!(vai(&[&config, "--exec=sh"]).status.code(), Some(7));
}

#[test]
fn dry_run_prints_the_exec_command() {
    let (_directory, config) = fixture(OPTS);

    assert_stdout(
        vai(&[&config, "-n", "--exec=my program"]),
        "'my program' --name 'a b' 'two words'\n",
    );
}

#[test]
fn exec_program_conflicts_with_a_configured_command() {
    let (_directory, config) = fixture(README);

    for arguments in [
        vec![&*config, "--exec=true"],
        vec![&*config, "-n", "--exec=true"],
    ] {
        assert_failure(vai(&arguments), 1, "--exec=PROGRAM cannot be used");
    }
}

#[test]
fn reads_standard_input() {
    assert_stdout(
        vai_stdin(&["-", "--format", "toml"], OPTS),
        "--name 'a b' 'two words'\n",
    );
    assert_stdout(
        vai_stdin(
            &["-", "--format", "json"],
            r#"{"style":{"assign":"equals"},"opts":{"zz":{"value":1},"aa":{"value":2,"assign":"space"}}}"#,
        ),
        "'--zz=1' --aa 2\n",
    );
    assert_failure(vai(&["-"]), 1, "--format");
}

#[test]
fn extensionless_paths_require_a_format() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("config");
    fs::write(&path, OPTS).unwrap();
    let path = path.to_str().unwrap();

    assert_failure(vai(&[path]), 1, "--format");
    assert_stdout(
        vai(&[path, "--format", "toml"]),
        "--name 'a b' 'two words'\n",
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
    let (_directory, config) = fixture("command = [\"echo\", \"ok\"]");

    assert_stdout(vai(&["--exec", &config]), "ok\n");
}

#[test]
fn dry_run_prints_the_configured_command() {
    let (_directory, config) = fixture("command = [\"missing-program\"]\nargs = [\"a b\"]");

    assert_stdout(vai(&[&config, "--exec", "-n"]), "missing-program 'a b'\n");
}

#[test]
fn dry_run_requires_a_command() {
    let (_directory, config) = fixture(OPTS);

    assert_failure(vai(&[&config, "--exec", "-n"]), 1, "set `command`");
}
