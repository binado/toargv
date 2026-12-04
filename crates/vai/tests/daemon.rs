//! The daemon subcommands, against a real daemon started by the client in a
//! state directory of its own.

use std::io::{BufRead, BufReader, Write};
use std::os::unix::net::UnixListener;
use std::path::PathBuf;
use std::process::{Command, Output, Stdio};
use std::time::{Duration, Instant};

use serde_json::Value;
use tempfile::TempDir;

/// A state directory, and the daemon a client starts in it. Dropping it
/// stops the daemon and its jobs.
struct Home {
    dir: TempDir,
}

impl Home {
    fn new() -> Self {
        // Short, so the socket path fits in `sun_path`.
        let dir = tempfile::Builder::new().tempdir_in("/tmp").unwrap();
        Self { dir }
    }

    fn state(&self) -> PathBuf {
        self.dir.path().join("vai")
    }

    fn command(&self, arguments: &[&str]) -> Command {
        let mut command = Command::new(env!("CARGO_BIN_EXE_vai"));
        command
            .args(arguments)
            .env("XDG_STATE_HOME", self.dir.path())
            .env("VAI_CPUS", "4")
            .env_remove("VAI_SESSION")
            .stdin(Stdio::null());
        command
    }

    fn vai(&self, arguments: &[&str]) -> Output {
        self.command(arguments).output().unwrap()
    }

    /// Runs `arguments`, checks that they succeed, and returns stdout.
    fn ok(&self, arguments: &[&str]) -> String {
        let output = self.vai(arguments);
        assert!(
            output.status.success(),
            "{arguments:?}: {}",
            String::from_utf8_lossy(&output.stderr)
        );
        String::from_utf8(output.stdout).unwrap()
    }

    fn json(&self, arguments: &[&str]) -> Value {
        serde_json::from_str(&self.ok(arguments)).unwrap()
    }

    fn submit(&self, arguments: &[&str]) -> u64 {
        let mut all = vec!["submit", "--json"];
        all.extend_from_slice(arguments);
        self.json(&all)["id"].as_u64().unwrap()
    }

    fn state_of(&self, id: u64) -> String {
        self.json(&["show", &id.to_string()])["state"]
            .as_str()
            .unwrap()
            .to_owned()
    }

    fn until(&self, what: &str, mut done: impl FnMut() -> bool) {
        let deadline = Instant::now() + Duration::from_secs(10);
        while !done() {
            assert!(Instant::now() < deadline, "timed out waiting for {what}");
            std::thread::sleep(Duration::from_millis(20));
        }
    }
}

impl Drop for Home {
    fn drop(&mut self) {
        let _ = self.vai(&["daemon", "stop", "--force"]);
    }
}

fn assert_failure(output: &Output, code: i32, message: &str) {
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert_eq!(output.status.code(), Some(code), "{stderr}");
    assert!(stderr.contains(message), "{message:?} not in {stderr:?}");
}

#[test]
fn a_submitted_job_runs_and_its_record_and_output_can_be_read() {
    let home = Home::new();
    let id = home.submit(&[
        "--label",
        "greet",
        "--",
        "sh",
        "-c",
        "echo out; echo err >&2",
    ]);
    assert_eq!(id, 1);

    let waited = home.json(&["wait", "1", "--json"]);
    assert_eq!(waited["timed_out"], false);
    assert_eq!(waited["jobs"][0]["state"], "succeeded");
    assert_eq!(waited["jobs"][0]["exit"], serde_json::json!({"code": 0}));

    assert_eq!(home.ok(&["logs", "1"]), "out\n");
    assert_eq!(home.ok(&["logs", "1", "--stderr"]), "err\n");
    let shown = home.json(&["show", "1"]);
    assert_eq!(shown["label"], "greet");
    assert_eq!(
        shown["cwd"],
        std::env::current_dir().unwrap().to_str().unwrap()
    );
    let on_disk = home.state().join("jobs/1/meta.json");
    let on_disk: Value = serde_json::from_slice(&std::fs::read(on_disk).unwrap()).unwrap();
    assert_eq!(on_disk, shown);

    let listed = home.json(&["ps", "--json"]);
    assert_eq!(listed.as_array().unwrap().len(), 1);
    let table = home.ok(&["ps"]);
    assert!(table.starts_with("ID  STATE"), "{table}");
    assert!(
        table.contains("greet  sh -c 'echo out; echo err >&2'"),
        "{table}"
    );
    assert_eq!(home.ok(&["wait", "1"]), "1 succeeded\n");
}

#[test]
fn the_submitted_environment_and_directory_are_the_callers() {
    let home = Home::new();
    let dir = TempDir::new().unwrap();
    let mut command = home.command(&["submit", "--", "sh", "-c", "echo $GREETING; pwd"]);
    command.env("GREETING", "hello").current_dir(dir.path());
    assert!(command.output().unwrap().status.success());
    home.ok(&["wait", "1"]);
    let pwd = dir.path().canonicalize().unwrap();
    assert_eq!(
        home.ok(&["logs", "1"]),
        format!("hello\n{}\n", pwd.display())
    );
}

#[test]
fn listing_defaults_to_the_callers_session() {
    let home = Home::new();
    home.submit(&["--session", "a", "--", "true"]);
    home.submit(&["--session", "b", "--", "true"]);

    let ids = |listed: Value| {
        listed
            .as_array()
            .unwrap()
            .iter()
            .map(|job| job["id"].as_u64().unwrap())
            .collect::<Vec<_>>()
    };
    let mut in_a = home.command(&["ps", "--json"]);
    in_a.env("VAI_SESSION", "a");
    let output = in_a.output().unwrap();
    assert_eq!(ids(serde_json::from_slice(&output.stdout).unwrap()), [1]);
    assert_eq!(ids(home.json(&["ps", "--json", "--session", "b"])), [2]);
    assert_eq!(ids(home.json(&["ps", "--json", "--all"])), [1, 2]);
}

#[test]
fn a_failed_job_makes_wait_fail() {
    let home = Home::new();
    home.submit(&["--", "sh", "-c", "exit 3"]);
    let output = home.vai(&["wait", "1"]);
    assert_eq!(output.status.code(), Some(1));
    assert_eq!(String::from_utf8_lossy(&output.stdout), "1 failed\n");
}

#[test]
fn a_wait_that_times_out_says_so() {
    let home = Home::new();
    home.submit(&["--", "sleep", "30"]);
    let output = home.vai(&["wait", "1", "--timeout", "1s", "--json"]);
    assert_eq!(output.status.code(), Some(1));
    let waited: Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(waited["timed_out"], true);
    assert_eq!(waited["jobs"][0]["state"], "running");
}

#[test]
fn cancel_stops_a_running_job_and_a_queued_one() {
    let home = Home::new();
    home.submit(&["--cpus", "4", "--", "sleep", "30"]);
    home.submit(&["--cpus", "4", "--", "true"]);
    home.until("job 1 to run", || home.state_of(1) == "running");

    assert_eq!(home.ok(&["cancel", "1", "2"]), "1\n2\n");
    home.vai(&["wait", "1", "2"]);
    assert_eq!(home.state_of(1), "cancelled");
    assert_eq!(home.state_of(2), "cancelled");
    assert_eq!(home.ok(&["cancel", "1"]), "", "nothing left to cancel");
}

#[test]
fn refusals_name_the_problem() {
    let home = Home::new();
    assert_failure(&home.vai(&["show", "9"]), 1, "there is no job or sweep `9`");
    assert_failure(
        &home.vai(&["wait", "grid"]),
        1,
        "there is no job or sweep `grid`",
    );
    assert_failure(
        &home.vai(&["submit", "--cpus", "5", "--", "true"]),
        1,
        "the job needs 5 CPUs but the budget is 4",
    );
    home.submit(&["--", "true"]);
    home.ok(&["wait", "1"]);
    assert_failure(
        &home.vai(&["resubmit", "1"]),
        1,
        "job 1 is succeeded, not stale",
    );
}

#[test]
fn the_daemon_starts_on_demand_and_stops_on_request() {
    let home = Home::new();
    let status = home.vai(&["daemon", "status"]);
    assert_eq!(status.status.code(), Some(1));
    assert_eq!(String::from_utf8_lossy(&status.stdout), "not running\n");

    home.ok(&["daemon", "start"]);
    assert!(home.ok(&["daemon", "status"]).starts_with("running"));
    let socket = home.state().join("vai.sock");
    let mode = std::os::unix::fs::PermissionsExt::mode(
        &std::fs::metadata(home.state()).unwrap().permissions(),
    );
    assert_eq!(mode & 0o777, 0o700, "the state directory is private");

    home.submit(&["--", "sleep", "30"]);
    home.until("job 1 to run", || home.state_of(1) == "running");
    assert_failure(
        &home.vai(&["daemon", "stop"]),
        1,
        "jobs 1 are still running: cancel them or use --force",
    );
    home.ok(&["daemon", "stop", "--force"]);
    assert!(!socket.exists());
    assert_eq!(home.vai(&["daemon", "status"]).status.code(), Some(1));
    let record = home.state().join("jobs/1/meta.json");
    let record: Value = serde_json::from_slice(&std::fs::read(record).unwrap()).unwrap();
    assert_eq!(record["state"], "cancelled");
}

#[test]
fn a_second_foreground_daemon_refuses_to_start() {
    let home = Home::new();
    home.ok(&["daemon", "start"]);
    assert_failure(&home.vai(&["daemon"]), 1, "a daemon is already running");
}

#[test]
fn a_daemon_of_another_protocol_is_refused_with_a_hint() {
    let home = Home::new();
    std::fs::create_dir_all(home.state()).unwrap();
    let listener = UnixListener::bind(home.state().join("vai.sock")).unwrap();
    let server = std::thread::spawn(move || {
        let (mut stream, _) = listener.accept().unwrap();
        stream
            .write_all(b"{\"daemon_version\":\"9.9.9\",\"protocol\":999}\n")
            .unwrap();
        let _ = BufReader::new(stream).read_line(&mut String::new());
    });

    let output = home.vai(&["ps"]);

    let client = env!("CARGO_PKG_VERSION");
    assert_failure(
        &output,
        1,
        &format!("daemon is 9.9.9, client is {client}: run `vai daemon restart`"),
    );
    server.join().unwrap();
    std::fs::remove_file(home.state().join("vai.sock")).unwrap();
}
