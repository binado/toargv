use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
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
        vai(&[
            &config,
            "--",
            "cargo",
            "build",
            "--target",
            "%{file:target/*}",
        ]),
        "cargo build --target wasm32\ncargo build --target x86_64\n",
    );
}

#[test]
fn key_placeholders_print_as_one_quoted_argument() {
    let (_directory, config) = fixture("[m]\n\"a b\" = \"1\"\nc = \"2\"\n");

    assert_stdout(
        vai(&[&config, "--", "echo", "%{file:m/*|key}=%{file:m/*}"]),
        "echo 'a b=1'\necho 'c=2'\n",
    );
}

#[test]
fn prints_a_blank_line_for_an_empty_template() {
    let (_directory, config) = fixture("name = \"x\"\n");

    assert_stdout(vai(&[&config]), "\n");
}

#[test]
fn json_prints_expanded_argv_in_order() {
    let output = vai_stdin(
        &[
            "-",
            "--json",
            "--",
            "%{file:program/*}",
            "%{file:text}",
            "",
            "--json",
        ],
        r#"{"program":{"zz":"first","aa":"second"},"text":"a b\n\u0000\""}"#,
    );
    assert!(output.status.success(), "{output:?}");
    let argv: Vec<Vec<String>> = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(
        argv,
        [
            ["first", "a b\n\0\"", "", "--json"],
            ["second", "a b\n\0\"", "", "--json"],
        ],
    );
}

#[test]
fn json_prints_one_empty_argv_for_an_empty_template() {
    let (_directory, config) = fixture("");

    assert_stdout(vai(&[&config, "--json"]), "[[]]\n");
}

#[test]
fn quotes_values_and_keeps_argument_boundaries() {
    let (_directory, config) = fixture("text = \"a b\"\n");

    assert_stdout(
        vai(&[&config, "--", "echo", "%{file:text}"]),
        "echo 'a b'\n",
    );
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
    let words = ["--", "echo", "%{file:target/*}", "%{file:profile/*}"];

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
            "%{file:target/*}",
            "%{file:profile/*}",
        ]),
        "",
    );
    assert_failure(
        vai(&[
            &config,
            "--check",
            "--",
            "echo",
            "%{file:target/*}",
            "%{file:profile/*}",
        ]),
        1,
        "-s loop",
    );
}

#[test]
fn invalid_templates_report_the_argument_and_offset() {
    let (_directory, config) = fixture("");

    assert_failure(
        vai(&[&config, "--", "echo", "%{file:a//b}"]),
        1,
        "argument 1 at byte 9",
    );
}

#[test]
fn invalid_values_report_the_path() {
    let (_directory, config) = fixture("[target.zz]\nname = 1\n");

    for arguments in [
        vec![config.as_str(), "--", "%{file:target/*}"],
        vec![config.as_str(), "--check", "--", "%{file:target/*}"],
        vec![config.as_str(), "-j", "1", "--", "%{file:target/*}"],
        vec![config.as_str(), "--json", "--", "%{file:target/*}"],
    ] {
        assert_failure(vai(&arguments), 1, "target/zz");
    }
}

#[test]
fn an_invalid_file_is_reported_before_a_bad_template() {
    let (_directory, config) = fixture("not toml");

    assert_failure(vai(&[&config, "--", "%{file:"]), 1, "failed to parse");
}

#[test]
fn an_unquotable_value_prints_nothing() {
    let directory = tempfile::tempdir().unwrap();
    let config = directory.path().join("params.json");
    fs::write(&config, r#"{"text":{"zz":"ok","aa":"a\u0000b"}}"#).unwrap();

    assert_failure(
        vai(&[config.to_str().unwrap(), "--", "echo", "%{file:text/*}"]),
        1,
        "shell syntax",
    );
}

#[test]
fn an_unquotable_value_runs_and_prints_nothing() {
    let directory = tempfile::tempdir().unwrap();
    let config = directory.path().join("params.json");
    fs::write(&config, r#"{"text":{"zz":"ok","aa":"a\u0000b"}}"#).unwrap();
    let config = config.to_str().unwrap();

    for flags in [
        &["-n"][..],
        &["-j", "1"],
        &["-j", "1", "--keep-going"],
        &["-j", "2"],
    ] {
        let mut args = vec![config];
        args.extend_from_slice(flags);
        args.extend(["--", "echo", "%{file:text/*}"]);
        let output = vai(&args);

        let stderr = String::from_utf8_lossy(&output.stderr).into_owned();
        assert!(!stderr.contains("echo"), "{flags:?}: {stderr}");
        assert_failure(output, 1, "shell syntax");
    }
}

#[test]
fn conflicting_modes_are_usage_errors() {
    let (_directory, config) = fixture("");

    for flags in [
        &["--check", "-j", "1"][..],
        &["--check", "-n"],
        &["--check", "-n", "-j", "1"],
        &["--json", "--check"],
        &["--json", "-j", "1"],
        &["--json", "-n"],
        &["--json", "-n"],
        &["--json", "--keep-going"],
        &["--json", "--jobs", "2"],
        &["--exec=true"],
        &["-s", "diagonal"],
        &["--keep-going"],
        &["--check", "--keep-going"],
        &["--check", "-j", "1", "--keep-going"],
        &["--check", "--jobs", "2"],
        &["--jobs", "0"],
        &["--jobs", "x"],
    ] {
        let mut arguments = vec![config.as_str()];
        arguments.extend(flags);
        assert_eq!(vai(&arguments).status.code(), Some(2), "{flags:?}");
    }
}

#[test]
fn exec_and_dry_run_reject_an_empty_template() {
    let (_directory, config) = fixture("name = \"x\"\n");

    assert_failure(vai(&[&config, "-j", "1"]), 1, "the template is empty");
    assert_failure(vai(&[&config, "-n"]), 1, "the template is empty");
}

#[cfg(unix)]
#[test]
fn exec_preserves_argument_boundaries() {
    let (_directory, config) = fixture("text = \"a;b\"\n");

    assert_stdout(
        vai(&[
            &config,
            "-j",
            "1",
            "--",
            "sh",
            "-c",
            r#"printf '<%s>\n' "$@""#,
            "argv",
            "--",
            "%{file:text}",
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
        vai(&[&config, "-j", "1", "--", "sh", "-c", "exit 7"])
            .status
            .code(),
        Some(7)
    );
    assert_eq!(
        vai(&[&config, "-j", "1", "--", "sh", "-c", "kill -TERM $$"])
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
        "-j",
        "1",
        "--",
        "sh",
        "-c",
        "%{file:script/*}",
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
        "-j",
        "1",
        "--keep-going",
        "--",
        "sh",
        "-c",
        "%{file:script/*}",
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
        "-j",
        "1",
        "--keep-going",
        "--",
        "%{file:program/*}",
        "%{file:arg}",
    ]);

    assert_eq!(output.status.code(), Some(1), "{output:?}");
    assert!(marker.exists());
}

#[test]
fn exec_reports_a_missing_program() {
    let (_directory, config) = fixture("");

    assert_failure(
        vai(&[&config, "-j", "1", "--", "vai-no-such-program"]),
        1,
        "failed to execute `vai-no-such-program`",
    );
}

#[test]
fn dry_run_prints_the_exec_commands() {
    let (_directory, config) = fixture(TARGETS);
    let words = ["--", "echo", "%{file:target/*}"];

    let mut printed = vec![config.as_str()];
    printed.extend(words);
    let mut dry_run = vec![config.as_str(), "-n"];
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
fn reads_standard_input_by_content() {
    assert_stdout(
        vai_stdin(&["-", "--", "echo", "%{file:name}"], "name = \"a b\"\n"),
        "echo 'a b'\n",
    );
    assert_stdout(
        vai_stdin(&["-", "--", "echo", "%{file:*}"], r#"{"zz":1,"aa":2}"#),
        "echo 1\necho 2\n",
    );
    assert_stdout(
        vai_stdin(&["-", "--", "echo", "%{file:a/*}"], "[a]\nzz = 1\naa = 2\n"),
        "echo 1\necho 2\n",
    );
    assert_failure(
        vai_stdin(&["-", "--", "echo", "%{file:*}"], "[1, 2,"),
        1,
        "failed to parse JSON configuration `-`",
    );
}

#[test]
fn reads_an_extensionless_path_by_content() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("params");
    fs::write(&path, "name = \"a b\"\n").unwrap();
    let path = path.to_str().unwrap();

    assert_stdout(vai(&[path, "--", "echo", "%{file:name}"]), "echo 'a b'\n");
}

#[test]
fn format_is_not_an_option() {
    let (_directory, config) = fixture("name = \"x\"\n");

    assert_eq!(vai(&[&config, "--format", "toml"]).status.code(), Some(2));
}

#[test]
fn config_is_optional() {
    assert_stdout(vai(&[]), "\n");
    assert_failure(vai(&["-j", "1"]), 1, "no command to run");
    assert_failure(
        vai(&["--", "echo", "%{file:x}"]),
        1,
        "`%{file:x}` selects from the file, but no file was given",
    );
    assert_stdout(
        vai(&["--", "cargo", "%{fmt,clippy}"]),
        "cargo fmt\ncargo clippy\n",
    );
}

#[test]
fn inline_lists_and_the_file_combine() {
    let (_directory, config) = fixture("[t]\nlinux = \"l\"\nmac = \"m\"\n");

    assert_stdout(
        vai(&[
            &config,
            "-s",
            "loop",
            "--",
            "echo",
            "%{fast,slow}",
            "%{file:t/*}",
        ]),
        "echo fast l\necho slow m\n",
    );
    assert_failure(
        vai(&[&config, "--", "echo", "%{t/*}"]),
        1,
        "start the placeholder with `file:`",
    );
}

#[cfg(unix)]
#[test]
fn exec_does_not_consume_the_config() {
    let (_directory, config) = fixture("");

    assert_stdout(vai(&["-j", "1", &config, "--", "echo", "ok"]), "ok\n");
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
            "-j",
            "1",
            "--",
            "sh",
            "-c",
            &touch,
            "%{file:script/*}",
            "%{file:missing}",
        ]),
        1,
        "no match",
    );
    assert!(!marker.exists());
}

#[test]
fn a_strategy_applies_to_exec_and_dry_run() {
    let (_directory, config) = fixture(
        "[target]\nzz = \"wasm\"\naa = \"gnu\"\n[profile]\naa = \"release\"\nzz = \"dev\"\n",
    );
    let words = ["--", "echo", "%{file:target/*}", "%{file:profile/*}"];

    for (flags, expected) in [
        (
            &["-s", "loop", "-n"][..],
            "echo wasm dev\necho gnu release\n",
        ),
        (
            &["-s", "matrix", "-n"][..],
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
        vai(&[config.to_str().unwrap(), "--", "echo", r"%{file:a.b/c}"]),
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

/// Runs vai in `directory` with no log directory configured.
fn vai_in(directory: &Path, arguments: &[&str]) -> Output {
    command(arguments)
        .current_dir(directory)
        .env_remove("VAI_LOG_DIR")
        .output()
        .unwrap()
}

/// Runs vai in `directory` with logs going to `directory/logs`.
fn vai_logged(directory: &Path, arguments: &[&str]) -> Output {
    command(arguments)
        .current_dir(directory)
        .env("VAI_LOG_DIR", directory.join("logs"))
        .output()
        .unwrap()
}

fn lines(bytes: &[u8]) -> Vec<String> {
    String::from_utf8(bytes.to_vec())
        .unwrap()
        .lines()
        .map(str::to_owned)
        .collect()
}

fn run_dirs(directory: &Path) -> Vec<PathBuf> {
    let mut dirs: Vec<_> = fs::read_dir(directory.join("logs"))
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .collect();
    dirs.sort();
    dirs
}

#[cfg(unix)]
#[test]
fn jobs_runs_every_command_and_writes_one_log_each() {
    let (directory, config) = fixture(TARGETS);

    let output = vai_logged(
        directory.path(),
        &[
            &config,
            "--jobs",
            "2",
            "--",
            "sh",
            "-c",
            "echo out $0; echo err $0 >&2",
            "%{file:target/*}",
        ],
    );

    assert!(output.status.success(), "{output:?}");
    let mut out = lines(&output.stdout);
    out.sort_unstable();
    assert_eq!(out, ["out wasm32", "out x86_64"]);
    let [run] = &run_dirs(directory.path())[..] else {
        panic!("expected one run directory");
    };
    let name = run.file_name().unwrap().to_str().unwrap();
    assert!(
        name.len() == 15
            && name.as_bytes()[8] == b'-'
            && name.chars().filter(char::is_ascii_digit).count() == 14,
        "{name}"
    );
    for (log, target) in [("1.log", "wasm32"), ("2.log", "x86_64")] {
        let text = fs::read_to_string(run.join(log)).unwrap();
        let mut lines = text.lines();
        assert_eq!(
            lines.next(),
            Some(format!("$ sh -c 'echo out $0; echo err $0 >&2' {target}").as_str())
        );
        let mut rest: Vec<_> = lines.collect();
        rest.sort_unstable();
        assert_eq!(rest, [format!("err {target}"), format!("out {target}")]);
    }
    let stderr = String::from_utf8(output.stderr).unwrap();
    assert!(
        stderr.contains(&format!(
            "logs: {}/{name}/",
            directory.path().join("logs").display()
        )),
        "{stderr}"
    );
}

#[cfg(unix)]
#[test]
fn jobs_log_dir_flag_beats_the_environment_variable() {
    let (directory, config) = fixture("");
    let flag = directory.path().join("from-flag");
    let env = directory.path().join("from-env");

    let output = command(&[
        &config,
        "-j",
        "2",
        "--log-dir",
        flag.to_str().unwrap(),
        "--",
        "true",
    ])
    .env("VAI_LOG_DIR", &env)
    .output()
    .unwrap();

    assert!(output.status.success(), "{output:?}");
    assert_eq!(fs::read_dir(&flag).unwrap().count(), 1);
    assert!(!env.exists());
}

#[cfg(unix)]
#[test]
fn jobs_log_dir_environment_variable_sets_the_location() {
    let (directory, config) = fixture("");
    let env = directory.path().join("from-env");

    let output = command(&[&config, "-j", "2", "--", "true"])
        .env("VAI_LOG_DIR", &env)
        .output()
        .unwrap();

    assert!(output.status.success(), "{output:?}");
    assert_eq!(fs::read_dir(&env).unwrap().count(), 1);
}

#[cfg(unix)]
#[test]
fn jobs_without_a_log_dir_streams_output_and_writes_nothing() {
    let (directory, config) = fixture("[name]\na = \"a\"\nb = \"b\"\n");
    let home = directory.path().join("home");
    fs::create_dir(&home).unwrap();

    let output = command(&[&config, "-j", "2", "--", "echo", "hi %{file:name/*}"])
        .env_remove("VAI_LOG_DIR")
        .env("XDG_STATE_HOME", &home)
        .env("XDG_DATA_HOME", &home)
        .env("HOME", &home)
        .current_dir(directory.path())
        .output()
        .unwrap();

    assert!(output.status.success(), "{output:?}");
    let mut printed = lines(&output.stdout);
    printed.sort();
    assert_eq!(printed, ["hi a", "hi b"]);
    assert!(!lines(&output.stderr).iter().any(|l| l.starts_with("logs:")));
    assert_eq!(fs::read_dir(&home).unwrap().count(), 0);
    assert!(!directory.path().join("logs").exists());
}

#[cfg(unix)]
#[test]
fn jobs_keep_each_stream_on_its_own_stream() {
    let (directory, config) = fixture("[name]\na = \"a\"\nb = \"b\"\n");

    let output = vai_in(
        directory.path(),
        &[
            &config,
            "-j",
            "2",
            "--",
            "sh",
            "-c",
            "echo out-$0; echo err-$0 >&2",
            "%{file:name/*}",
        ],
    );

    let mut out = lines(&output.stdout);
    out.sort_unstable();
    assert_eq!(out, ["out-a", "out-b"]);
    let err = lines(&output.stderr);
    assert!(err.contains(&"err-a".to_owned()), "{err:?}");
    assert!(err.contains(&"err-b".to_owned()), "{err:?}");
    assert!(!err.iter().any(|l| l.contains("out-")), "{err:?}");
}

#[cfg(unix)]
#[test]
fn jobs_never_split_a_line_across_commands() {
    let (directory, config) = fixture("[n]\n1 = \"1\"\n2 = \"2\"\n3 = \"3\"\n4 = \"4\"\n");

    let output = vai_in(
        directory.path(),
        &[
            &config,
            "-j",
            "4",
            "--",
            "sh",
            "-c",
            "i=0; while [ $i -lt 200 ]; do printf '%0500d\\n' $0; i=$((i+1)); done",
            "%{file:n/*}",
        ],
    );

    assert!(output.status.success(), "{output:?}");
    let out = lines(&output.stdout);
    assert_eq!(out.len(), 800);
    for line in out {
        assert_eq!(line.len(), 500, "{line}");
        assert!(line[..499].bytes().all(|b| b == b'0'), "{line}");
        assert!(matches!(line.as_bytes()[499], b'1'..=b'4'), "{line}");
    }
}

#[cfg(unix)]
#[test]
fn jobs_group_each_commands_output_until_it_finishes() {
    let (directory, config) = fixture("[n]\na = \"a\"\nb = \"b\"\n");

    let output = vai_in(
        directory.path(),
        &[
            &config,
            "-j",
            "2",
            "--",
            "sh",
            "-c",
            "for i in 1 2 3; do echo $0-$i; sleep 0.1; done; echo $0-err >&2",
            "%{file:n/*}",
        ],
    );

    assert!(output.status.success(), "{output:?}");
    let out = lines(&output.stdout);
    assert!(
        out == ["a-1", "a-2", "a-3", "b-1", "b-2", "b-3"]
            || out == ["b-1", "b-2", "b-3", "a-1", "a-2", "a-3"],
        "{out:?}"
    );
    let mut err = lines(&output.stderr);
    err.sort();
    assert_eq!(err, ["a-err", "b-err"]);
}

#[cfg(unix)]
#[test]
fn jobs_hold_large_output_whole_and_contiguous() {
    let (directory, config) = fixture("[n]\na = \"a\"\nb = \"b\"\n");

    let output = vai_in(
        directory.path(),
        &[
            &config,
            "-j",
            "2",
            "--",
            "sh",
            "-c",
            "head -c 5000000 /dev/zero | tr '\\0' $0 | fold -w 99",
            "%{file:n/*}",
        ],
    );

    assert!(output.status.success(), "{output:?}");
    let out = lines(&output.stdout);
    assert_eq!(out.iter().map(String::len).sum::<usize>(), 10_000_000);
    let (first, second) = out.split_at(out.len() / 2);
    for half in [first, second] {
        let letter = &half[0][..1];
        assert!(
            half.iter()
                .all(|line| line.bytes().all(|b| b == letter.as_bytes()[0]))
        );
    }
    assert_ne!(first[0], second[0]);
}

#[test]
fn log_dir_is_ignored_without_jobs() {
    let (_directory, config) = fixture("");

    let output = command(&[&config, "--", "echo", "hi"])
        .env("VAI_LOG_DIR", "/nonexistent/vai")
        .output()
        .unwrap();

    assert_stdout(output, "echo hi\n");
}

#[test]
fn log_dir_flag_without_jobs_is_a_usage_error() {
    let (directory, config) = fixture("");
    let logs = directory.path().join("logs");
    let logs = logs.to_str().unwrap();

    for flags in [&[][..], &["-n"]] {
        let mut arguments = vec![config.as_str(), "--log-dir", logs];
        arguments.extend(flags);
        arguments.extend(["--", "true"]);
        assert_eq!(vai(&arguments).status.code(), Some(2), "{flags:?}");
    }
    assert!(!directory.path().join("logs").exists());
}

#[cfg(unix)]
#[test]
fn one_job_writes_logs_from_the_flag_or_the_environment() {
    let (directory, config) = fixture("");
    let flag = directory.path().join("from-flag");

    let from_flag = vai(&[
        &config,
        "-j",
        "1",
        "--log-dir",
        flag.to_str().unwrap(),
        "--",
        "echo",
        "hi",
    ]);
    let from_env = vai_logged(directory.path(), &[&config, "-j", "1", "--", "echo", "hi"]);

    for (output, logs) in [(from_flag, flag), (from_env, directory.path().join("logs"))] {
        let stderr = String::from_utf8(output.stderr).unwrap();
        assert!(stderr.starts_with("logs: "), "{stderr}");
        assert_eq!(String::from_utf8(output.stdout).unwrap(), "hi\n");
        let [run] = &fs::read_dir(&logs).unwrap().collect::<Vec<_>>()[..] else {
            panic!("expected one run directory in {}", logs.display());
        };
        let log = run.as_ref().unwrap().path().join("1.log");
        assert_eq!(fs::read_to_string(log).unwrap(), "$ echo hi\nhi\n");
    }
}

#[cfg(unix)]
#[test]
fn jobs_write_each_commands_stdout_then_its_stderr() {
    let (directory, config) = fixture("[n]\na = \"a\"\nb = \"b\"\n");
    let combined = directory.path().join("combined");
    let file = fs::File::create(&combined).unwrap();

    let status = command(&[
        &config,
        "-j",
        "2",
        "--",
        "sh",
        "-c",
        "echo $0-err >&2; echo $0-out1; sleep 0.1; echo $0-out2",
        "%{file:n/*}",
    ])
    .stdout(file.try_clone().unwrap())
    .stderr(file)
    .status()
    .unwrap();

    assert!(status.success());
    let text = fs::read_to_string(combined).unwrap();
    let group = |name: &str| format!("{name}-out1\n{name}-out2\n{name}-err\n");
    assert!(
        text == group("a") + &group("b") || text == group("b") + &group("a"),
        "{text}"
    );
}

#[cfg(unix)]
#[test]
fn jobs_write_commands_in_the_order_they_finish() {
    let (_directory, config) = fixture("script = [\"sleep 0.5; echo slow\", \"echo fast\"]\n");

    let output = vai(&[&config, "-j", "2", "--", "sh", "-c", "%{file:script/*}"]);

    assert_stdout(output, "fast\nslow\n");
}

#[cfg(unix)]
#[test]
fn jobs_write_output_as_it_arrives_and_warn_once_without_temporary_files() {
    let (directory, config) = fixture(TARGETS);

    let output = command(&[
        &config,
        "-j",
        "2",
        "--",
        "sh",
        "-c",
        "echo out $0; echo err $0 >&2",
        "%{file:target/*}",
    ])
    .env("TMPDIR", directory.path().join("missing"))
    .output()
    .unwrap();

    assert!(output.status.success(), "{output:?}");
    let mut out = lines(&output.stdout);
    out.sort();
    assert_eq!(out, ["out wasm32", "out x86_64"]);
    let err = lines(&output.stderr);
    let warnings = err
        .iter()
        .filter(|line| line.starts_with("warning:"))
        .count();
    assert_eq!(warnings, 1, "{err:?}");
    assert!(err.contains(&"err wasm32".to_owned()), "{err:?}");
    assert!(err.contains(&"err x86_64".to_owned()), "{err:?}");
}

#[cfg(unix)]
#[test]
fn a_missing_final_newline_does_not_join_two_commands() {
    let (_directory, config) =
        fixture("script = [\"printf a; printf x >&2\", \"printf b; printf y >&2\"]\n");

    let output = vai(&[&config, "-j", "1", "--", "sh", "-c", "%{file:script/*}"]);

    assert_eq!(String::from_utf8(output.stderr.clone()).unwrap(), "x\ny\n");
    assert_stdout(output, "a\nb\n");
}

#[cfg(unix)]
#[test]
fn jobs_stops_starting_commands_after_a_failure() {
    let (directory, config) = fixture("script = [\"touch first; exit 4\", \"touch second\"]\n");

    let output = vai_in(
        directory.path(),
        &[&config, "--jobs", "1", "--", "sh", "-c", "%{file:script/*}"],
    );

    assert_eq!(output.status.code(), Some(4), "{output:?}");
    assert!(directory.path().join("first").exists());
    assert!(!directory.path().join("second").exists());
}

#[cfg(unix)]
#[test]
fn jobs_stop_when_a_failed_command_exits_while_its_output_is_still_open() {
    // The first command exits at once, but a background sleep keeps its
    // output open for three seconds. The second frees its worker after one.
    let (directory, config) =
        fixture("script = [\"sleep 3 & exit 4\", \"sleep 1\", \"touch third\"]\n");

    let output = vai_in(
        directory.path(),
        &[&config, "--jobs", "2", "--", "sh", "-c", "%{file:script/*}"],
    );

    assert_eq!(output.status.code(), Some(4), "{output:?}");
    assert!(!directory.path().join("third").exists());
}

#[cfg(unix)]
#[test]
fn jobs_with_keep_going_runs_everything() {
    let (directory, config) =
        fixture("script = [\"touch a; exit 3\", \"touch b; exit 5\", \"touch c\"]\n");

    let output = vai_in(
        directory.path(),
        &[
            &config,
            "--jobs",
            "1",
            "--keep-going",
            "--",
            "sh",
            "-c",
            "%{file:script/*}",
        ],
    );

    assert_eq!(output.status.code(), Some(3), "{output:?}");
    for marker in ["a", "b", "c"] {
        assert!(directory.path().join(marker).exists(), "{marker}");
    }
}

#[test]
fn jobs_reports_a_missing_program() {
    let (directory, config) = fixture("");

    assert_failure(
        vai_in(
            directory.path(),
            &[&config, "--jobs", "2", "--", "vai-no-such-program"],
        ),
        1,
        "failed to execute `vai-no-such-program`",
    );
}

#[cfg(unix)]
#[test]
fn jobs_summarise_failed_commands_on_stderr() {
    let (directory, config) = fixture("[code]\nzero = \"0\"\nsix = \"6\"\n");

    let output = vai_in(
        directory.path(),
        &[
            &config,
            "--jobs",
            "2",
            "--keep-going",
            "--",
            "sh",
            "-c",
            "echo tail-$0; exit $0",
            "%{file:code/*}",
        ],
    );

    assert_eq!(output.status.code(), Some(6), "{output:?}");
    let mut printed = lines(&output.stdout);
    printed.sort();
    assert_eq!(printed, ["tail-0", "tail-6"]);
    let stderr = String::from_utf8(output.stderr).unwrap();
    assert!(!stderr.contains('\x1b'), "{stderr:?}");
    assert_eq!(
        lines(stderr.as_bytes()),
        ["✗ sh -c 'echo tail-$0; exit $0' 6 (exit status: 6)"]
    );
}

#[cfg(unix)]
#[test]
fn jobs_logs_hold_raw_unprefixed_lines() {
    let (directory, config) = fixture("[name]\na = \"a\"\nb = \"b\"\n");

    let output = vai_logged(
        directory.path(),
        &[&config, "-j", "2", "--", "echo", "hi %{file:name/*}"],
    );

    assert!(output.status.success(), "{output:?}");
    let [run] = &run_dirs(directory.path())[..] else {
        panic!("expected one run directory");
    };
    assert_eq!(
        fs::read_to_string(run.join("1.log")).unwrap(),
        "$ echo 'hi a'\nhi a\n"
    );
}

#[cfg(unix)]
#[test]
fn jobs_split_a_long_line_on_screen_and_keep_it_whole_in_the_log() {
    let (directory, config) = fixture("name = \"a\"\n");
    let script = "head -c 200000 /dev/zero | tr '\\0' $0";

    let output = vai_logged(
        directory.path(),
        &[&config, "-j", "2", "--", "sh", "-c", script, "%{file:name}"],
    );

    assert!(output.status.success(), "{output:?}");
    let out = lines(&output.stdout);
    assert_eq!(
        out.len(),
        4,
        "{:?}",
        out.iter().map(String::len).collect::<Vec<_>>()
    );
    let joined: String = out.concat();
    assert_eq!(joined, "a".repeat(200_000));
    let [run] = &run_dirs(directory.path())[..] else {
        panic!("expected one run directory");
    };
    let log = fs::read_to_string(run.join("1.log")).unwrap();
    let (_, body) = log.split_once('\n').unwrap();
    assert_eq!(body, "a".repeat(200_000));
}

#[cfg(unix)]
#[test]
fn progress_sends_output_to_the_logs_and_repeats_the_tail_of_failures() {
    let (directory, config) = fixture("[code]\nzero = \"0\"\nsix = \"6\"\n");

    let output = vai_logged(
        directory.path(),
        &[
            &config,
            "-j",
            "1",
            "--progress",
            "--keep-going",
            "--",
            "sh",
            "-c",
            "echo tail-$0; exit $0",
            "%{file:code/*}",
        ],
    );

    assert_eq!(output.status.code(), Some(6), "{output:?}");
    assert!(output.stdout.is_empty(), "{output:?}");
    let stderr = String::from_utf8(output.stderr).unwrap();
    assert!(!stderr.contains('\x1b'), "{stderr:?}");
    let lines: Vec<_> = stderr.lines().collect();
    assert!(
        lines[0].starts_with("✓ sh -c 'echo tail-$0; exit $0' 0 "),
        "{stderr}"
    );
    assert!(
        lines[1].starts_with("✗ sh -c 'echo tail-$0; exit $0' 6  exit status: 6"),
        "{stderr}"
    );
    assert!(lines.contains(&"tail-6"), "{stderr}");
    assert!(!lines.contains(&"tail-0"), "{stderr}");
    let [run] = &run_dirs(directory.path())[..] else {
        panic!("expected one run directory");
    };
    assert_eq!(
        fs::read_to_string(run.join("1.log")).unwrap(),
        "$ sh -c 'echo tail-$0; exit $0' 0\ntail-0\n"
    );
}

#[cfg(unix)]
#[test]
fn progress_shows_only_the_last_lines_of_a_large_failed_log() {
    let (directory, config) = fixture("code = \"1\"\n");

    let output = vai_logged(
        directory.path(),
        &[
            &config,
            "-j",
            "1",
            "--progress",
            "--",
            "sh",
            "-c",
            "i=0; while [ $i -lt 40000 ]; do echo line-$i; i=$((i+1)); done; exit $0",
            "%{file:code}",
        ],
    );

    assert_eq!(output.status.code(), Some(1), "{output:?}");
    let stderr = String::from_utf8(output.stderr).unwrap();
    let lines: Vec<_> = stderr.lines().collect();
    assert!(lines.contains(&"line-39999"), "{stderr}");
    assert!(lines.contains(&"line-39990"), "{stderr}");
    assert!(!lines.contains(&"line-39989"), "{stderr}");
}

#[cfg(unix)]
#[test]
fn progress_without_a_log_dir_warns_and_discards_output() {
    let (directory, config) = fixture("code = \"3\"\n");

    let output = vai_in(
        directory.path(),
        &[
            &config,
            "-j",
            "1",
            "--progress",
            "--",
            "sh",
            "-c",
            "echo secret; echo oops >&2; exit $0",
            "%{file:code}",
        ],
    );

    assert_eq!(output.status.code(), Some(3), "{output:?}");
    assert!(output.stdout.is_empty(), "{output:?}");
    let stderr = String::from_utf8(output.stderr).unwrap();
    let lines: Vec<_> = stderr.lines().collect();
    assert_eq!(
        lines[0],
        "warning: no log directory set, command output is discarded; use --log-dir to keep it"
    );
    assert!(
        !lines.contains(&"secret") && !lines.contains(&"oops"),
        "{stderr}"
    );
    assert!(
        lines.last().unwrap().contains("rerun with --log-dir"),
        "{stderr}"
    );
    assert!(!directory.path().join("logs").exists());
}

#[test]
fn progress_requires_jobs() {
    let (_directory, config) = fixture("");

    let output = vai(&[&config, "--progress", "--", "true"]);

    assert_eq!(output.status.code(), Some(2), "{output:?}");
}

#[test]
fn dry_run_ignores_jobs() {
    let (_directory, config) = fixture(TARGETS);
    let words = ["--", "echo", "%{file:target/*}"];

    let mut dry_run = vec![config.as_str(), "-n"];
    dry_run.extend(words);
    let mut with_jobs = vec![config.as_str(), "-n", "--jobs", "3"];
    with_jobs.extend(words);

    let dry_run = vai(&dry_run);
    let with_jobs = vai(&with_jobs);
    assert!(with_jobs.status.success(), "{with_jobs:?}");
    assert_eq!(dry_run.stdout, with_jobs.stdout);
}

#[test]
fn placeholders_that_differ_only_by_a_redundant_escape_share_an_axis() {
    let (_directory, config) = fixture("[a]\nx = \"1\"\ny = \"2\"\n");

    for strategy in [&[][..], &["-s", "loop"], &["-s", "matrix"]] {
        let mut arguments = vec![config.as_str()];
        arguments.extend_from_slice(strategy);
        arguments.extend(["--", "echo", "%{file:a/*}", r"%{file:\a/*}"]);
        assert_stdout(vai(&arguments), "echo 1 1\necho 2 2\n");
    }
}

#[test]
fn patterns_too_large_to_match_together_fail_cleanly() {
    let (_directory, config) = fixture("");
    let words: Vec<String> = (0..8)
        .map(|index| format!("%{{file:k{index}/{}}}", "[!a]".repeat(30_000)))
        .collect();
    let mut arguments = vec![config.as_str(), "--", "echo"];
    arguments.extend(words.iter().map(String::as_str));

    let output = vai(&arguments);
    assert!(output.stderr.len() < 200, "{} bytes", output.stderr.len());
    assert_failure(
        output,
        1,
        "the template's 8 patterns are too large to match together",
    );
}

#[cfg(unix)]
mod signals {
    use super::*;
    use std::process::{Child, ExitStatus};
    use std::thread::sleep;
    use std::time::{Duration, Instant};

    const WAIT: Duration = Duration::from_secs(15);

    /// Starts `vai --exec --jobs 2` over two commands that run `script` with
    /// their key as `$0` and `dir` as `$1`.
    fn spawn_vai(config: &str, dir: &Path, script: &str, grace_ms: &str) -> Child {
        command(&[
            config,
            "--jobs",
            "2",
            "--",
            "sh",
            "-c",
            script,
            "%{file:n/*|key}",
        ])
        .arg(dir)
        .env("VAI_GRACE_MS", grace_ms)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .unwrap()
    }

    fn fixture() -> (TempDir, String, PathBuf) {
        let (directory, config) = super::fixture("[n]\na = 1\nb = 2\n");
        let pids = directory.path().join("pids");
        fs::create_dir(&pids).unwrap();
        (directory, config, pids)
    }

    fn signal(pid: u32, name: &str) {
        let status = Command::new("kill")
            .arg(format!("-{name}"))
            .arg(pid.to_string())
            .status()
            .unwrap();
        assert!(status.success());
    }

    fn alive(pid: u32) -> bool {
        Command::new("kill")
            .args(["-0", &pid.to_string()])
            .stderr(Stdio::null())
            .status()
            .unwrap()
            .success()
    }

    /// The pids the two commands wrote, once both have.
    fn recorded_pids(dir: &Path) -> Vec<u32> {
        let start = Instant::now();
        loop {
            let pids: Vec<u32> = ["a", "b"]
                .iter()
                .filter_map(|name| fs::read_to_string(dir.join(name)).ok())
                .filter_map(|text| text.trim().parse().ok())
                .collect();
            if pids.len() == 2 {
                return pids;
            }
            assert!(start.elapsed() < WAIT, "commands never recorded their pids");
            sleep(Duration::from_millis(20));
        }
    }

    fn wait_exit(child: &mut Child) -> ExitStatus {
        let start = Instant::now();
        loop {
            if let Some(status) = child.try_wait().unwrap() {
                return status;
            }
            assert!(start.elapsed() < WAIT, "vai did not exit");
            sleep(Duration::from_millis(20));
        }
    }

    /// The lines vai wrote to its stdout, sorted, once it has exited.
    fn stdout_lines(child: &mut Child) -> Vec<String> {
        let mut text = String::new();
        std::io::Read::read_to_string(&mut child.stdout.take().unwrap(), &mut text).unwrap();
        let mut lines: Vec<String> = text.lines().map(str::to_owned).collect();
        lines.sort();
        lines
    }

    #[track_caller]
    fn assert_gone(pids: &[u32]) {
        let start = Instant::now();
        while pids.iter().any(|&pid| alive(pid)) {
            assert!(start.elapsed() < WAIT, "processes {pids:?} are still alive");
            sleep(Duration::from_millis(20));
        }
    }

    #[test]
    fn sigterm_terminates_running_commands_and_writes_their_output() {
        let (_directory, config, pids) = fixture();
        let mut vai = spawn_vai(
            &config,
            &pids,
            "echo started-$0; echo $$ > \"$1/$0\"; exec sleep 60",
            "5000",
        );
        let children = recorded_pids(&pids);

        let start = Instant::now();
        signal(vai.id(), "TERM");

        assert_eq!(wait_exit(&mut vai).code(), Some(130));
        assert!(start.elapsed() < Duration::from_secs(4));
        assert_gone(&children);
        assert_eq!(stdout_lines(&mut vai), ["started-a", "started-b"]);
    }

    #[test]
    fn sighup_terminates_running_commands() {
        let (_directory, config, pids) = fixture();
        let mut vai = spawn_vai(&config, &pids, "echo $$ > \"$1/$0\"; exec sleep 60", "5000");
        let children = recorded_pids(&pids);

        signal(vai.id(), "HUP");

        assert_eq!(wait_exit(&mut vai).code(), Some(130));
        assert_gone(&children);
    }

    #[test]
    fn grandchildren_are_terminated_too() {
        let (_directory, config, pids) = fixture();
        let mut vai = spawn_vai(
            &config,
            &pids,
            "sleep 60 & echo $! > \"$1/$0\"; wait",
            "5000",
        );
        let grandchildren = recorded_pids(&pids);

        signal(vai.id(), "TERM");

        assert_eq!(wait_exit(&mut vai).code(), Some(130));
        assert_gone(&grandchildren);
    }

    #[test]
    fn a_descendant_outliving_its_leader_is_still_killed() {
        let (_directory, config, pids) = fixture();
        // The leader exits on SIGTERM; its child ignores it and keeps the
        // output pipes open.
        let mut vai = spawn_vai(
            &config,
            &pids,
            "sh -c 'trap \"\" TERM; echo $$ > \"$0/$1\"; while :; do sleep 1; done' \"$1\" \"$0\" & wait",
            "300",
        );
        let descendants = recorded_pids(&pids);

        signal(vai.id(), "TERM");

        assert_eq!(wait_exit(&mut vai).code(), Some(130));
        assert_gone(&descendants);
    }

    #[test]
    fn a_command_ignoring_sigterm_is_killed_after_the_grace_period() {
        let (_directory, config, pids) = fixture();
        let mut vai = spawn_vai(
            &config,
            &pids,
            "trap '' TERM; echo $$ > \"$1/$0\"; while :; do sleep 1; done",
            "300",
        );
        let children = recorded_pids(&pids);

        let start = Instant::now();
        signal(vai.id(), "TERM");

        assert_eq!(wait_exit(&mut vai).code(), Some(130));
        assert!(start.elapsed() >= Duration::from_millis(300));
        assert_gone(&children);
    }

    #[test]
    fn a_second_signal_kills_at_once_and_still_writes_the_output() {
        let (_directory, config, pids) = fixture();
        let mut vai = spawn_vai(
            &config,
            &pids,
            "trap '' TERM; echo started-$0; echo $$ > \"$1/$0\"; while :; do sleep 1; done",
            "60000",
        );
        let children = recorded_pids(&pids);

        let start = Instant::now();
        signal(vai.id(), "TERM");
        sleep(Duration::from_millis(200));
        signal(vai.id(), "TERM");

        assert_eq!(wait_exit(&mut vai).code(), Some(130));
        assert!(start.elapsed() < Duration::from_secs(10));
        assert_gone(&children);
        assert_eq!(stdout_lines(&mut vai), ["started-a", "started-b"]);
    }
}

#[test]
fn one_job_prints_exactly_what_several_jobs_print() {
    let (_directory, config) = fixture(TARGETS);
    let run = |jobs: &str| {
        let output = vai(&[&config, "-j", jobs, "--", "echo", "%{file:target/*}"]);
        assert!(output.status.success(), "{output:?}");
        output
    };

    let one = run("1");

    assert_eq!(
        String::from_utf8(one.stdout.clone()).unwrap(),
        "wasm32\nx86_64\n"
    );
    assert!(one.stderr.is_empty(), "{one:?}");
    let two = run("2");
    let mut lines: Vec<_> = two.stdout.split(|&b| b == b'\n').collect();
    lines.sort();
    let mut expected: Vec<_> = one.stdout.split(|&b| b == b'\n').collect();
    expected.sort();
    assert_eq!(lines, expected);
}
