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
            "-f",
            &config,
            "--",
            "cargo",
            "build",
            "--target",
            "%{target/*}",
        ]),
        "cargo build --target wasm32\ncargo build --target x86_64\n",
    );
}

#[test]
fn key_placeholders_print_as_one_quoted_argument() {
    let (_directory, config) = fixture("[m]\n\"a b\" = \"1\"\nc = \"2\"\n");

    assert_stdout(
        vai(&["-f", &config, "--", "echo", "%{m/*|key}=%{m/*}"]),
        "echo 'a b=1'\necho 'c=2'\n",
    );
}

#[test]
fn prints_a_blank_line_for_an_empty_template() {
    let (_directory, config) = fixture("name = \"x\"\n");

    assert_stdout(vai(&["-f", &config]), "\n");
}

#[test]
fn json_prints_expanded_argv_in_order() {
    let output = vai_stdin(
        &[
            "-f",
            "-",
            "--json",
            "--",
            "%{program/*}",
            "%{text}",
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

    assert_stdout(vai(&["-f", &config, "--json"]), "[[]]\n");
}

#[test]
fn quotes_values_and_keeps_argument_boundaries() {
    let (_directory, config) = fixture("text = \"a b\"\n");

    assert_stdout(
        vai(&["-f", &config, "--", "echo", "%{text}"]),
        "echo 'a b'\n",
    );
}

#[test]
fn a_later_double_dash_is_a_template_word() {
    let (_directory, config) = fixture("");

    assert_stdout(
        vai(&["-f", &config, "--", "echo", "--", "--check"]),
        "echo -- --check\n",
    );
}

#[test]
fn loop_and_matrix_are_selected_with_the_strategy_flag() {
    let (_directory, config) = fixture(TARGETS);
    let words = ["--", "echo", "%{target/*}", "%{profile/*}"];

    let mut looped = vec!["-f", config.as_str(), "-s", "loop"];
    looped.extend(words);
    assert_stdout(vai(&looped), "echo wasm32 dev\necho x86_64 release\n");

    let mut crossed = vec!["-f", config.as_str(), "-s", "matrix"];
    crossed.extend(words);
    assert_stdout(
        vai(&crossed),
        "echo wasm32 release\necho wasm32 dev\necho x86_64 release\necho x86_64 dev\n",
    );
}

#[test]
fn check_is_silent_and_still_requires_a_strategy() {
    let (_directory, config) = fixture(TARGETS);

    assert_stdout(vai(&["-f", &config, "--check"]), "");
    assert_stdout(
        vai(&[
            "-f",
            &config,
            "--check",
            "-s",
            "loop",
            "--",
            "echo",
            "%{target/*}",
            "%{profile/*}",
        ]),
        "",
    );
    assert_failure(
        vai(&[
            "-f",
            &config,
            "--check",
            "--",
            "echo",
            "%{target/*}",
            "%{profile/*}",
        ]),
        1,
        "-s loop",
    );
}

#[test]
fn invalid_templates_report_the_argument_and_offset() {
    let (_directory, config) = fixture("");

    assert_failure(
        vai(&["-f", &config, "--", "echo", "%{a//b}"]),
        1,
        "argument 1 at byte 4",
    );
}

#[test]
fn invalid_values_report_the_path() {
    let (_directory, config) = fixture("[target.zz]\nname = 1\n");

    for arguments in [
        vec!["-f", config.as_str(), "--", "%{target/*}"],
        vec!["-f", config.as_str(), "--check", "--", "%{target/*}"],
        vec!["-f", config.as_str(), "--exec", "--", "%{target/*}"],
        vec!["-f", config.as_str(), "--json", "--", "%{target/*}"],
    ] {
        assert_failure(vai(&arguments), 1, "target/zz");
    }
}

#[test]
fn an_invalid_file_is_reported_before_a_bad_template() {
    let (_directory, config) = fixture("not toml");

    assert_failure(vai(&["-f", &config, "--", "%{"]), 1, "failed to parse");
}

#[test]
fn an_unquotable_value_prints_nothing() {
    let directory = tempfile::tempdir().unwrap();
    let config = directory.path().join("params.json");
    fs::write(&config, r#"{"text":{"zz":"ok","aa":"a\u0000b"}}"#).unwrap();

    assert_failure(
        vai(&["-f", config.to_str().unwrap(), "--", "echo", "%{text/*}"]),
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
        &["--json", "--check"],
        &["--json", "--exec"],
        &["--json", "-n"],
        &["--json", "--exec", "-n"],
        &["--json", "--keep-going"],
        &["--json", "--jobs", "2"],
        &["--exec=true"],
        &["-n"],
        &["-s", "diagonal"],
        &["--keep-going"],
        &["--check", "--keep-going"],
        &["--check", "--exec", "--keep-going"],
        &["--jobs", "2"],
        &["--check", "--jobs", "2"],
        &["--exec", "--jobs", "0"],
        &["--exec", "--jobs", "x"],
    ] {
        let mut arguments = vec!["-f", config.as_str()];
        arguments.extend(flags);
        assert_eq!(vai(&arguments).status.code(), Some(2), "{flags:?}");
    }
}

#[test]
fn exec_and_dry_run_reject_an_empty_template() {
    let (_directory, config) = fixture("name = \"x\"\n");

    assert_failure(vai(&["-f", &config, "--exec"]), 1, "the template is empty");
    assert_failure(
        vai(&["-f", &config, "--exec", "-n"]),
        1,
        "the template is empty",
    );
}

#[cfg(unix)]
#[test]
fn exec_preserves_argument_boundaries() {
    let (_directory, config) = fixture("text = \"a;b\"\n");

    assert_stdout(
        vai(&[
            "-f",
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
        vai(&["-f", &config, "--exec", "--", "sh", "-c", "exit 7"])
            .status
            .code(),
        Some(7)
    );
    assert_eq!(
        vai(&["-f", &config, "--exec", "--", "sh", "-c", "kill -TERM $$"])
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
        "-f",
        config.to_str().unwrap(),
        "--exec",
        "--",
        "sh",
        "-c",
        "%{script/*}",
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
        "-f",
        config.to_str().unwrap(),
        "--exec",
        "--keep-going",
        "--",
        "sh",
        "-c",
        "%{script/*}",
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
        "-f",
        config.to_str().unwrap(),
        "--exec",
        "--keep-going",
        "--",
        "%{program/*}",
        "%{arg}",
    ]);

    assert_eq!(output.status.code(), Some(1), "{output:?}");
    assert!(marker.exists());
}

#[test]
fn exec_echoes_each_command_to_stderr_before_running_it() {
    let (_directory, config) = fixture(TARGETS);

    let output = vai(&["-f", &config, "--exec", "--", "echo", "%{target/*}"]);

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
    let words = ["--", "echo", "%{text/*}"];

    let mut exec = vec!["-f", config.as_str(), "--exec"];
    exec.extend(words);
    let mut dry_run = vec!["-f", config.as_str(), "--exec", "-n"];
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
        vai(&["-f", &config, "--exec", "--", "vai-no-such-program"]),
        1,
        "failed to execute `vai-no-such-program`",
    );
}

#[test]
fn dry_run_prints_the_exec_commands() {
    let (_directory, config) = fixture(TARGETS);
    let words = ["--", "echo", "%{target/*}"];

    let mut printed = vec!["-f", config.as_str()];
    printed.extend(words);
    let mut dry_run = vec!["-f", config.as_str(), "--exec", "-n"];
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
        vai_stdin(&["-f", "-", "--", "echo", "%{name}"], "name = \"a b\"\n"),
        "echo 'a b'\n",
    );
    assert_stdout(
        vai_stdin(&["-f", "-", "--", "echo", "%{*}"], r#"{"zz":1,"aa":2}"#),
        "echo 1\necho 2\n",
    );
    assert_stdout(
        vai_stdin(
            &["-f", "-", "--", "echo", "%{a/*}"],
            "[a]\nzz = 1\naa = 2\n",
        ),
        "echo 1\necho 2\n",
    );
    assert_failure(
        vai_stdin(&["-f", "-", "--", "echo", "%{*}"], "[1, 2,"),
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

    assert_stdout(vai(&["-f", path, "--", "echo", "%{name}"]), "echo 'a b'\n");
}

#[test]
fn format_is_not_an_option() {
    let (_directory, config) = fixture("name = \"x\"\n");

    assert_eq!(
        vai(&["-f", &config, "--format", "toml"]).status.code(),
        Some(2)
    );
}

#[test]
fn files_are_optional() {
    assert_stdout(vai(&[]), "\n");
    assert_failure(vai(&["--exec"]), 1, "no command to run");
    assert_failure(vai(&["--", "echo", "%{x}"]), 1, "no source to select from");
    assert_stdout(
        vai(&["--", "cargo", "%{lit:{fmt,clippy}}"]),
        "cargo fmt\ncargo clippy\n",
    );
}

#[test]
fn named_files_are_selected_by_prefix() {
    let (_a_directory, a) = fixture("[t]\nlinux = \"a1\"\nmac = \"a2\"\n");
    let directory = tempfile::tempdir().unwrap();
    let b = directory.path().join("b.json");
    fs::write(&b, r#"{"t":{"mac":"b2","linux":"b1"}}"#).unwrap();
    let a_arg = format!("a={a}");
    let b_arg = format!("b={}", b.display());

    assert_stdout(
        vai(&[
            "-f",
            &a_arg,
            "-f",
            &b_arg,
            "-s",
            "loop",
            "--",
            "echo",
            "%{lit:{x,y}}",
            "%{a:t/*}",
            "%{b:t/*}",
        ]),
        "echo x a1 b1\necho y a2 b2\n",
    );
    assert_failure(
        vai(&["-f", &a_arg, "-f", &b_arg, "--", "echo", "%{t/*}"]),
        1,
        "2 sources are declared",
    );
    assert_failure(
        vai(&["-f", &a_arg, "--", "echo", "%{c:t/*}"]),
        1,
        "unknown source `c`",
    );
}

#[test]
fn a_default_name_follows_the_path() {
    let (_directory, config) = fixture("name = \"x\"\n");

    assert_stdout(
        vai_stdin(
            &[
                "-f",
                &config,
                "-f",
                "-",
                "--",
                "echo",
                "%{file:name}",
                "%{stdin:name}",
            ],
            "name = \"y\"\n",
        ),
        "echo x y\n",
    );
}

#[test]
fn source_names_must_be_unique_and_unreserved() {
    let (_directory, config) = fixture("name = \"x\"\n");

    assert_failure(
        vai(&["-f", &config, "-f", &config]),
        1,
        "source `file` is given more than once",
    );
    assert_failure(
        vai_stdin(&["-f", "a=-", "-f", "b=-"], ""),
        1,
        "standard input can be read only once",
    );
    let reserved = format!("lit={config}");
    assert_eq!(vai(&["-f", &reserved]).status.code(), Some(2));
    assert_eq!(vai(&["-f", "a="]).status.code(), Some(2));
}

#[test]
fn a_path_with_an_equals_sign_is_a_path() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("x=y.toml");
    fs::write(&path, "name = \"z\"\n").unwrap();

    assert_stdout(
        vai(&["-f", path.to_str().unwrap(), "--", "echo", "%{name}"]),
        "echo z\n",
    );
}

#[cfg(unix)]
#[test]
fn exec_does_not_consume_the_config() {
    let (_directory, config) = fixture("");

    assert_stdout(vai(&["--exec", "-f", &config, "--", "echo", "ok"]), "ok\n");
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
            "-f",
            config.to_str().unwrap(),
            "--exec",
            "--",
            "sh",
            "-c",
            &touch,
            "%{script/*}",
            "%{missing}",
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
    let words = ["--", "echo", "%{target/*}", "%{profile/*}"];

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
        let mut arguments = vec!["-f", config.as_str()];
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
        vai(&["-f", config.to_str().unwrap(), "--", "echo", r"%{a.b/c}"]),
        "echo hit\n",
    );
}

#[test]
fn json_arguments_pass_through_without_escaping() {
    let (_directory, config) = fixture("");

    assert_stdout(
        vai(&["-f", &config, "--", "echo", r#"{"a":1}"#]),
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
            "-f",
            &config,
            "--exec",
            "--jobs",
            "2",
            "--",
            "sh",
            "-c",
            "echo out $0; echo err $0 >&2",
            "%{target/*}",
        ],
    );

    assert!(output.status.success(), "{output:?}");
    let mut out = lines(&output.stdout);
    out.sort_unstable();
    assert_eq!(out, ["[aa] out x86_64", "[zz] out wasm32"]);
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
        "-f",
        &config,
        "--exec",
        "-j",
        "1",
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

    let output = command(&["-f", &config, "--exec", "-j", "1", "--", "true"])
        .env("VAI_LOG_DIR", &env)
        .output()
        .unwrap();

    assert!(output.status.success(), "{output:?}");
    assert_eq!(fs::read_dir(&env).unwrap().count(), 1);
}

#[cfg(unix)]
#[test]
fn jobs_without_a_log_dir_streams_prefixed_output_and_writes_nothing() {
    let (directory, config) = fixture("[name]\na = \"a\"\nb = \"b\"\n");
    let home = directory.path().join("home");
    fs::create_dir(&home).unwrap();

    let output = command(&[
        "-f",
        &config,
        "--exec",
        "-j",
        "1",
        "--",
        "echo",
        "hi %{name/*}",
    ])
    .env_remove("VAI_LOG_DIR")
    .env("XDG_STATE_HOME", &home)
    .env("XDG_DATA_HOME", &home)
    .env("HOME", &home)
    .current_dir(directory.path())
    .output()
    .unwrap();

    assert!(output.status.success(), "{output:?}");
    assert_eq!(lines(&output.stdout), ["[a] hi a", "[b] hi b"]);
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
            "-f",
            &config,
            "--exec",
            "-j",
            "2",
            "--",
            "sh",
            "-c",
            "echo out-$0; echo err-$0 >&2",
            "%{name/*}",
        ],
    );

    let mut out = lines(&output.stdout);
    out.sort_unstable();
    assert_eq!(out, ["[a] out-a", "[b] out-b"]);
    let err = lines(&output.stderr);
    assert!(err.contains(&"[a] err-a".to_owned()), "{err:?}");
    assert!(err.contains(&"[b] err-b".to_owned()), "{err:?}");
    assert!(!err.iter().any(|l| l.contains("out-")), "{err:?}");
}

#[cfg(unix)]
#[test]
fn jobs_label_a_loop_over_equal_captures_once() {
    let (directory, config) =
        fixture("[a]\ngnu = \"x\"\nmsvc = \"y\"\n\n[b]\ngnu = \"p\"\nmsvc = \"q\"\n");

    let output = vai_in(
        directory.path(),
        &[
            "-f", &config, "--exec", "-j", "1", "-s", "loop", "--", "echo", "%{a/*}", "%{b/*}",
        ],
    );

    assert!(output.status.success(), "{output:?}");
    assert_eq!(lines(&output.stdout), ["[gnu] x p", "[msvc] y q"]);
}

#[cfg(unix)]
#[test]
fn jobs_print_no_prefix_for_a_single_command() {
    let (directory, config) = fixture("name = \"only\"\n");

    let output = vai_in(
        directory.path(),
        &["-f", &config, "--exec", "-j", "2", "--", "echo", "%{name}"],
    );

    assert!(output.status.success(), "{output:?}");
    assert_eq!(lines(&output.stdout), ["only"]);
}

#[cfg(unix)]
#[test]
fn jobs_never_split_a_line_across_commands() {
    let (directory, config) = fixture("[n]\n1 = \"1\"\n2 = \"2\"\n3 = \"3\"\n4 = \"4\"\n");

    let output = vai_in(
        directory.path(),
        &[
            "-f",
            &config,
            "--exec",
            "-j",
            "4",
            "--",
            "sh",
            "-c",
            "i=0; while [ $i -lt 200 ]; do printf '%0500d\\n' $0; i=$((i+1)); done",
            "%{n/*}",
        ],
    );

    assert!(output.status.success(), "{output:?}");
    let out = lines(&output.stdout);
    assert_eq!(out.len(), 800);
    for line in out {
        let (label, body) = line.split_once("] ").unwrap();
        let digit = &label[1..];
        assert_eq!(body.len(), 500, "{line}");
        assert!(body.ends_with(digit), "{line}");
        assert!(body[..499].bytes().all(|b| b == b'0'), "{line}");
    }
}

#[test]
fn log_dir_is_ignored_without_jobs() {
    let (_directory, config) = fixture("");

    let output = command(&["-f", &config, "--", "echo", "hi"])
        .env("VAI_LOG_DIR", "/nonexistent/vai")
        .output()
        .unwrap();

    assert_stdout(output, "echo hi\n");
}

#[cfg(unix)]
#[test]
fn jobs_stops_starting_commands_after_a_failure() {
    let (directory, config) = fixture("script = [\"touch first; exit 4\", \"touch second\"]\n");

    let output = vai_in(
        directory.path(),
        &[
            "-f",
            &config,
            "--exec",
            "--jobs",
            "1",
            "--",
            "sh",
            "-c",
            "%{script/*}",
        ],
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
        &[
            "-f",
            &config,
            "--exec",
            "--jobs",
            "2",
            "--",
            "sh",
            "-c",
            "%{script/*}",
        ],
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
            "-f",
            &config,
            "--exec",
            "--jobs",
            "1",
            "--keep-going",
            "--",
            "sh",
            "-c",
            "%{script/*}",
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
            &[
                "-f",
                &config,
                "--exec",
                "--jobs",
                "2",
                "--",
                "vai-no-such-program",
            ],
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
            "-f",
            &config,
            "--exec",
            "--jobs",
            "1",
            "--keep-going",
            "--",
            "sh",
            "-c",
            "echo tail-$0; exit $0",
            "%{code/*}",
        ],
    );

    assert_eq!(output.status.code(), Some(6), "{output:?}");
    assert_eq!(lines(&output.stdout), ["[zero] tail-0", "[six] tail-6"]);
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
        &[
            "-f",
            &config,
            "--exec",
            "-j",
            "1",
            "--",
            "echo",
            "hi %{name/*}",
        ],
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
    let (directory, config) = fixture("[name]\na = \"a\"\nb = \"b\"\n");
    let script = "head -c 200000 /dev/zero | tr '\\0' $0";

    let output = vai_logged(
        directory.path(),
        &[
            "-f",
            &config,
            "--exec",
            "-j",
            "1",
            "--",
            "sh",
            "-c",
            script,
            "%{name/*}",
        ],
    );

    assert!(output.status.success(), "{output:?}");
    let out = lines(&output.stdout);
    assert_eq!(
        out.len(),
        8,
        "{:?}",
        out.iter().map(String::len).collect::<Vec<_>>()
    );
    let joined: String = out
        .iter()
        .filter_map(|line| line.strip_prefix("[a] "))
        .collect();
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
            "-f",
            &config,
            "--exec",
            "-j",
            "1",
            "--progress",
            "--keep-going",
            "--",
            "sh",
            "-c",
            "echo tail-$0; exit $0",
            "%{code/*}",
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
            "-f",
            &config,
            "--exec",
            "-j",
            "1",
            "--progress",
            "--",
            "sh",
            "-c",
            "i=0; while [ $i -lt 40000 ]; do echo line-$i; i=$((i+1)); done; exit $0",
            "%{code}",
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
            "-f",
            &config,
            "--exec",
            "-j",
            "1",
            "--progress",
            "--",
            "sh",
            "-c",
            "echo secret; echo oops >&2; exit $0",
            "%{code}",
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

    let output = vai(&["-f", &config, "--exec", "--progress", "--", "true"]);

    assert_eq!(output.status.code(), Some(2), "{output:?}");
}

#[test]
fn dry_run_ignores_jobs() {
    let (_directory, config) = fixture(TARGETS);
    let words = ["--", "echo", "%{target/*}"];

    let mut dry_run = vec!["-f", config.as_str(), "--exec", "-n"];
    dry_run.extend(words);
    let mut with_jobs = vec!["-f", config.as_str(), "--exec", "-n", "--jobs", "3"];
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
        let mut arguments = vec!["-f", config.as_str()];
        arguments.extend_from_slice(strategy);
        arguments.extend(["--", "echo", "%{a/*}", r"%{\a/*}"]);
        assert_stdout(vai(&arguments), "echo 1 1\necho 2 2\n");
    }
}

#[test]
fn patterns_too_large_to_match_together_fail_cleanly() {
    let (_directory, config) = fixture("");
    let words: Vec<String> = (0..8)
        .map(|index| format!("%{{k{index}/{}}}", "[!a]".repeat(30_000)))
        .collect();
    let mut arguments = vec!["-f", config.as_str(), "--", "echo"];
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
            "-f",
            config,
            "--exec",
            "--jobs",
            "2",
            "--",
            "sh",
            "-c",
            script,
            "%{n/*|key}",
        ])
        .arg(dir)
        .env("VAI_GRACE_MS", grace_ms)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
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

    #[track_caller]
    fn assert_gone(pids: &[u32]) {
        let start = Instant::now();
        while pids.iter().any(|&pid| alive(pid)) {
            assert!(start.elapsed() < WAIT, "processes {pids:?} are still alive");
            sleep(Duration::from_millis(20));
        }
    }

    #[test]
    fn sigterm_terminates_running_commands() {
        let (_directory, config, pids) = fixture();
        let mut vai = spawn_vai(&config, &pids, "echo $$ > \"$1/$0\"; exec sleep 60", "5000");
        let children = recorded_pids(&pids);

        let start = Instant::now();
        signal(vai.id(), "TERM");

        assert_eq!(wait_exit(&mut vai).code(), Some(130));
        assert!(start.elapsed() < Duration::from_secs(4));
        assert_gone(&children);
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
    fn a_second_signal_kills_at_once() {
        let (_directory, config, pids) = fixture();
        let mut vai = spawn_vai(
            &config,
            &pids,
            "trap '' TERM; echo $$ > \"$1/$0\"; while :; do sleep 1; done",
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
    }
}
