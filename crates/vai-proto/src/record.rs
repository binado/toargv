use std::num::NonZeroU32;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::{Argv, JobId, JobState, Submit, Threads};

/// Everything recorded about a job: its `meta.json` on disk, and what the
/// daemon answers about it. Times are milliseconds since the Unix epoch.
///
/// The submitted environment is not part of it: it is kept in memory only.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct JobRecord {
    id: JobId,
    argv: Argv,
    cwd: PathBuf,
    cpus: NonZeroU32,
    threads: Threads,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    label: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    session: Option<String>,
    state: JobState,
    submitted_ms: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    started_ms: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    ended_ms: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    process: Option<Process>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    exit: Option<Exit>,
}

impl JobRecord {
    /// A queued job `id`, as `submit` asked for it at `submitted_ms`.
    pub fn queued(id: JobId, submit: &Submit, submitted_ms: u64) -> Self {
        Self {
            id,
            argv: submit.argv().clone(),
            cwd: submit.cwd().to_owned(),
            cpus: submit.cpus(),
            threads: submit.threads(),
            label: submit.label().map(str::to_owned),
            session: submit.session().map(str::to_owned),
            state: JobState::Queued,
            submitted_ms,
            started_ms: None,
            ended_ms: None,
            process: None,
            exit: None,
        }
    }

    /// The job's id.
    pub fn id(&self) -> JobId {
        self.id
    }

    /// The command.
    pub fn argv(&self) -> &Argv {
        &self.argv
    }

    /// The directory it runs in.
    pub fn cwd(&self) -> &Path {
        &self.cwd
    }

    /// The CPUs it reserves.
    pub fn cpus(&self) -> NonZeroU32 {
        self.cpus
    }

    /// How its thread variables are set.
    pub fn threads(&self) -> Threads {
        self.threads
    }

    /// Its label.
    pub fn label(&self) -> Option<&str> {
        self.label.as_deref()
    }

    /// The session that submitted it.
    pub fn session(&self) -> Option<&str> {
        self.session.as_deref()
    }

    /// Where it is in its life.
    pub fn state(&self) -> JobState {
        self.state
    }

    /// When it was submitted.
    pub fn submitted_ms(&self) -> u64 {
        self.submitted_ms
    }

    /// When it started, if it did.
    pub fn started_ms(&self) -> Option<u64> {
        self.started_ms
    }

    /// When it reached a final state, if it did.
    pub fn ended_ms(&self) -> Option<u64> {
        self.ended_ms
    }

    /// The process it runs as, once spawned.
    pub fn process(&self) -> Option<Process> {
        self.process
    }

    /// How its process exited, when that is known.
    pub fn exit(&self) -> Option<Exit> {
        self.exit
    }

    /// Moves it to `state`.
    pub fn set_state(&mut self, state: JobState) {
        self.state = state;
    }

    /// Records that it started at `now_ms` as `process`.
    pub fn set_started(&mut self, now_ms: u64, process: Process) {
        self.started_ms = Some(now_ms);
        self.process = Some(process);
    }

    /// Records that it reached a final state at `now_ms`, with its exit
    /// status when known.
    pub fn set_ended(&mut self, now_ms: u64, exit: Option<Exit>) {
        self.ended_ms = Some(now_ms);
        self.exit = exit;
    }
}

/// The process a job runs as: enough to signal it and to recognize it after
/// the daemon restarts.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct Process {
    pid: u32,
    start_time: u64,
}

impl Process {
    /// Process `pid`, which leads its own process group, started at
    /// `start_time` as the operating system reports it.
    pub fn new(pid: u32, start_time: u64) -> Self {
        Self { pid, start_time }
    }

    /// The process id, which is also the id of its process group.
    pub fn pid(&self) -> u32 {
        self.pid
    }

    /// When it started, in the operating system's own unit. Only compared
    /// with another reading of the same process.
    pub fn start_time(&self) -> u64 {
        self.start_time
    }
}

/// How a process ended.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Exit {
    /// It exited with this status.
    Code(i32),
    /// It was killed by this signal.
    Signal(i32),
}
