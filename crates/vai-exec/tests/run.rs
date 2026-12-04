#![cfg(unix)]

use std::fs;
use std::num::NonZeroUsize;
use std::os::unix::process::ExitStatusExt;
use std::path::Path;
use std::process::Command;
use std::sync::Mutex;
use std::thread;
use std::time::{Duration, Instant};

use tempfile::tempdir;
use vai_exec::{Cancel, Capture, Error, Event, Job, Mode, Options, Outcome, Stream, run};

/// Events as plain strings, in the order they arrived.
#[derive(Default)]
struct Recorder(Mutex<Vec<String>>);

impl Recorder {
    fn events(&self) -> Vec<String> {
        self.0.lock().unwrap().clone()
    }

    fn push(&self, text: String) {
        self.0.lock().unwrap().push(text);
    }
}

impl vai_exec::Observer for Recorder {
    fn event(&self, event: Event<'_>) {
        self.push(match event {
            Event::Started {
                id, line, label, ..
            } => format!("start {id} {line} {label:?}"),
            Event::Output { id, stream, line } => {
                let stream = match stream {
                    Stream::Stdout => "out",
                    Stream::Stderr => "err",
                };
                format!("{stream} {id} {}", String::from_utf8_lossy(line).trim_end())
            }
            Event::Finished { id, result, .. } => match result {
                Ok(status) => format!("end {id} {:?}", status.code()),
                Err(_) => format!("end {id} error"),
            },
            _ => unreachable!("the events are exhaustive for this version"),
        });
    }
}

fn sh(script: &str) -> Job {
    let mut command = Command::new("sh");
    command.args(["-c", script]);
    Job {
        command,
        label: None,
    }
}

fn labelled(script: &str, label: &str) -> Job {
    Job {
        label: Some(label.to_owned()),
        ..sh(script)
    }
}

fn sequential(keep_going: bool) -> Options {
    Options {
        keep_going,
        mode: Mode::Sequential,
    }
}

fn parallel(workers: usize, capture: Capture, log_dir: Option<&Path>) -> Options {
    Options {
        keep_going: false,
        mode: Mode::Parallel {
            workers: NonZeroUsize::new(workers).unwrap(),
            capture,
            log_dir: log_dir.map(Path::to_owned),
            cancel: Cancel::new(),
        },
    }
}

/// One worker with streamed output, ended through `cancel`.
fn cancellable(cancel: &Cancel) -> Options {
    Options {
        keep_going: false,
        mode: Mode::Parallel {
            workers: NonZeroUsize::new(1).unwrap(),
            capture: Capture::Lines,
            log_dir: None,
            cancel: cancel.clone(),
        },
    }
}

fn signal_of(report: &vai_exec::Report) -> Option<i32> {
    report.finished[0].result.as_ref().unwrap().signal()
}

#[test]
fn sequential_runs_in_order_and_reports_each_command() {
    let recorder = Recorder::default();

    let report = run(
        vec![sh("true"), labelled("exit 0", "b")],
        &sequential(false),
        &recorder,
    )
    .unwrap();

    assert_eq!(report.outcome, Outcome::Success);
    assert_eq!(
        recorder.events(),
        [
            "start 0 sh -c true None",
            "end 0 Some(0)",
            "start 1 sh -c 'exit 0' Some(\"b\")",
            "end 1 Some(0)",
        ]
    );
    assert_eq!(report.finished.len(), 2);
    assert_eq!(report.finished[1].line, "sh -c 'exit 0'");
    assert!(report.run_dir.is_none());
}

#[test]
fn sequential_stops_at_the_first_failure() {
    let report = run(
        vec![sh("true"), sh("exit 3"), sh("true")],
        &sequential(false),
        &Recorder::default(),
    )
    .unwrap();

    assert_eq!(report.outcome, Outcome::Failed);
    let codes: Vec<_> = report
        .finished
        .iter()
        .map(|done| done.result.as_ref().unwrap().code())
        .collect();
    assert_eq!(codes, [Some(0), Some(3)]);
}

#[test]
fn keep_going_runs_every_command() {
    let report = run(
        vec![sh("exit 2"), sh("true"), sh("exit 5")],
        &sequential(true),
        &Recorder::default(),
    )
    .unwrap();

    assert_eq!(report.outcome, Outcome::Failed);
    assert_eq!(report.finished.len(), 3);
    let first = report.finished.iter().find(|done| done.failed()).unwrap();
    assert_eq!(first.result.as_ref().unwrap().code(), Some(2));
}

#[test]
fn a_command_that_cannot_start_is_a_failed_finish() {
    let missing = Job {
        command: Command::new("/nonexistent/vai-exec-test"),
        label: None,
    };
    let recorder = Recorder::default();

    let report = run(vec![missing, sh("true")], &sequential(true), &recorder).unwrap();

    assert_eq!(report.outcome, Outcome::Failed);
    let Err(Error::Execute { program, .. }) = &report.finished[0].result else {
        panic!("{:?}", report.finished[0]);
    };
    assert_eq!(program, "/nonexistent/vai-exec-test");
    assert!(recorder.events().contains(&"end 0 error".to_owned()));
    assert_eq!(report.finished.len(), 2);
}

#[test]
fn an_argument_with_a_nul_byte_is_a_command_that_cannot_start() {
    // `Command` cannot hold the byte, so it is rendered as a placeholder and the spawn fails.
    let mut command = Command::new("sh");
    command.arg("with\0nul");

    let report = run(
        vec![Job {
            command,
            label: None,
        }],
        &sequential(false),
        &Recorder::default(),
    )
    .unwrap();

    assert_eq!(report.outcome, Outcome::Failed);
    assert!(matches!(
        report.finished[0].result,
        Err(Error::Execute { .. })
    ));
}

#[test]
fn lines_capture_reports_each_stream_without_ordering_them() {
    let recorder = Recorder::default();

    let report = run(
        vec![sh("echo out; echo err >&2")],
        &parallel(1, Capture::Lines, None),
        &recorder,
    )
    .unwrap();

    assert_eq!(report.outcome, Outcome::Success);
    let mut events = recorder.events();
    assert_eq!(
        events.first().unwrap(),
        "start 0 sh -c 'echo out; echo err >&2' None"
    );
    assert_eq!(events.last().unwrap(), "end 0 Some(0)");
    events.sort();
    assert!(events.contains(&"out 0 out".to_owned()), "{events:?}");
    assert!(events.contains(&"err 0 err".to_owned()), "{events:?}");
}

#[test]
fn log_capture_emits_no_output_events() {
    let logs = tempdir().unwrap();
    let recorder = Recorder::default();

    let report = run(
        vec![sh("echo out")],
        &parallel(1, Capture::Log, Some(logs.path())),
        &recorder,
    )
    .unwrap();

    assert_eq!(
        recorder.events(),
        ["start 0 sh -c 'echo out' None", "end 0 Some(0)"]
    );
    let log = report.finished[0].log.as_ref().unwrap();
    assert_eq!(
        fs::read_to_string(log).unwrap(),
        "$ sh -c 'echo out'\nout\n"
    );
}

#[test]
fn log_capture_without_a_directory_discards_the_output() {
    let report = run(
        vec![sh("echo out; exit 1")],
        &parallel(1, Capture::Log, None),
        &Recorder::default(),
    )
    .unwrap();

    assert_eq!(report.outcome, Outcome::Failed);
    assert!(report.run_dir.is_none());
    assert!(report.finished[0].log.is_none());
}

#[test]
fn lines_capture_also_writes_one_log_per_command() {
    let logs = tempdir().unwrap();

    let report = run(
        vec![sh("echo one"), sh("echo two >&2")],
        &parallel(1, Capture::Lines, Some(logs.path())),
        &Recorder::default(),
    )
    .unwrap();

    let run_dir = report.run_dir.unwrap();
    assert_eq!(run_dir.parent(), Some(logs.path()));
    assert_eq!(
        fs::read_to_string(run_dir.join("1.log")).unwrap(),
        "$ sh -c 'echo one'\none\n"
    );
    assert_eq!(
        fs::read_to_string(run_dir.join("2.log")).unwrap(),
        "$ sh -c 'echo two >&2'\ntwo\n"
    );
}

#[test]
fn a_parallel_failure_stops_new_commands_unless_keep_going() {
    let stops = run(
        vec![sh("exit 1"), sh("true"), sh("true")],
        &parallel(1, Capture::Lines, None),
        &Recorder::default(),
    )
    .unwrap();
    assert_eq!(stops.outcome, Outcome::Failed);
    assert_eq!(stops.finished.len(), 1);

    let options = Options {
        keep_going: true,
        ..parallel(1, Capture::Lines, None)
    };
    let goes_on = run(
        vec![sh("exit 1"), sh("true"), sh("true")],
        &options,
        &Recorder::default(),
    )
    .unwrap();
    assert_eq!(goes_on.outcome, Outcome::Failed);
    assert_eq!(goes_on.finished.len(), 3);
}

#[test]
fn an_unwritable_log_directory_is_an_error() {
    let directory = tempdir().unwrap();
    let file = directory.path().join("not-a-directory");
    fs::write(&file, "").unwrap();
    let result = run(
        vec![sh("true")],
        &parallel(1, Capture::Log, Some(&file.join("logs"))),
        &Recorder::default(),
    );

    assert!(matches!(result, Err(Error::Log { .. })));
}

#[test]
fn terminate_ends_running_commands_and_starts_no_more() {
    let cancel = Cancel::new();
    let started = Instant::now();

    let report = thread::scope(|scope| {
        scope.spawn(|| {
            thread::sleep(Duration::from_millis(300));
            cancel.terminate();
        });
        run(
            vec![sh("sleep 30"), sh("sleep 30")],
            &cancellable(&cancel),
            &Recorder::default(),
        )
        .unwrap()
    });

    assert_eq!(report.outcome, Outcome::Interrupted);
    assert_eq!(report.finished.len(), 1);
    assert_eq!(signal_of(&report), Some(libc_signal::TERM));
    assert!(started.elapsed() < Duration::from_secs(10));
}

#[test]
fn kill_ends_a_command_that_ignores_sigterm() {
    let cancel = Cancel::new();
    let started = Instant::now();

    let report = thread::scope(|scope| {
        scope.spawn(|| {
            thread::sleep(Duration::from_millis(500));
            cancel.kill();
        });
        run(
            vec![sh("trap '' TERM; while :; do sleep 1; done")],
            &cancellable(&cancel),
            &Recorder::default(),
        )
        .unwrap()
    });

    assert_eq!(report.outcome, Outcome::Interrupted);
    assert_eq!(signal_of(&report), Some(libc_signal::KILL));
    assert!(started.elapsed() < Duration::from_secs(10));
}

#[test]
fn a_cancelled_handle_starts_nothing() {
    let cancel = Cancel::new();
    cancel.terminate();
    let recorder = Recorder::default();

    let report = run(vec![sh("true")], &cancellable(&cancel), &recorder).unwrap();

    assert_eq!(report.outcome, Outcome::Interrupted);
    assert!(report.finished.is_empty());
    assert!(recorder.events().is_empty());
}

#[test]
fn a_failed_run_does_not_stop_the_next_one_with_the_same_options() {
    let options = parallel(1, Capture::Lines, None);

    let failed = run(
        vec![sh("exit 3"), sh("true")],
        &options,
        &Recorder::default(),
    )
    .unwrap();
    let next = run(vec![sh("true")], &options, &Recorder::default()).unwrap();

    assert_eq!(failed.outcome, Outcome::Failed);
    assert_eq!(next.outcome, Outcome::Success);
    assert_eq!(next.finished.len(), 1);
}

/// Signal numbers that are the same on every unix.
mod libc_signal {
    pub const KILL: i32 = 9;
    pub const TERM: i32 = 15;
}
