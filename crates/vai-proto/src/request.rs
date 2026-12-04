use std::collections::BTreeMap;
use std::num::NonZeroU32;
use std::path::{Path, PathBuf};
use std::time::Duration;

use serde::{Deserialize, Serialize};

use crate::{Argv, Target, Threads};

/// What a client asks the daemon, one per line on the socket.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Request {
    /// Queue a job.
    Submit(Submit),
    /// List jobs.
    Status(Status),
    /// Wait for jobs to reach a final state.
    Wait(Wait),
    /// Cancel jobs.
    Cancel(Cancel),
}

/// A job to queue, with what the client captured when it was submitted.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct Submit {
    argv: Argv,
    cwd: PathBuf,
    env: BTreeMap<String, String>,
    cpus: NonZeroU32,
    threads: Threads,
    label: Option<String>,
    session: Option<String>,
}

impl Submit {
    /// Runs `argv` in `cwd` with an empty environment, one CPU and
    /// [`Threads::Auto`].
    pub fn new(argv: Argv, cwd: PathBuf) -> Self {
        Self {
            argv,
            cwd,
            env: BTreeMap::new(),
            cpus: NonZeroU32::MIN,
            threads: Threads::Auto,
            label: None,
            session: None,
        }
    }

    /// The full environment the job runs with.
    #[must_use]
    pub fn with_env(mut self, env: BTreeMap<String, String>) -> Self {
        self.env = env;
        self
    }

    /// How many CPUs the job reserves.
    #[must_use]
    pub fn with_cpus(mut self, cpus: NonZeroU32) -> Self {
        self.cpus = cpus;
        self
    }

    /// How the job's thread variables are set.
    #[must_use]
    pub fn with_threads(mut self, threads: Threads) -> Self {
        self.threads = threads;
        self
    }

    /// Free text shown next to the job.
    #[must_use]
    pub fn with_label(mut self, label: impl Into<String>) -> Self {
        self.label = Some(label.into());
        self
    }

    /// The session that submits the job.
    #[must_use]
    pub fn with_session(mut self, session: impl Into<String>) -> Self {
        self.session = Some(session.into());
        self
    }

    /// The command.
    pub fn argv(&self) -> &Argv {
        &self.argv
    }

    /// The directory it runs in.
    pub fn cwd(&self) -> &Path {
        &self.cwd
    }

    /// The environment it runs with.
    pub fn env(&self) -> &BTreeMap<String, String> {
        &self.env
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
}

/// Which jobs to list.
#[derive(Clone, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
pub struct Status {
    target: Option<Target>,
    session: Option<String>,
}

impl Status {
    /// Every job of every session.
    pub fn all() -> Self {
        Self::default()
    }

    /// Only `target`.
    #[must_use]
    pub fn of(mut self, target: Target) -> Self {
        self.target = Some(target);
        self
    }

    /// Only the jobs of `session`.
    #[must_use]
    pub fn in_session(mut self, session: impl Into<String>) -> Self {
        self.session = Some(session.into());
        self
    }

    /// The job or sweep to list, if only one.
    pub fn target(&self) -> Option<&Target> {
        self.target.as_ref()
    }

    /// The session to list, if only one.
    pub fn session(&self) -> Option<&str> {
        self.session.as_deref()
    }
}

/// Jobs to wait for.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct Wait {
    targets: Vec<Target>,
    timeout_ms: Option<u64>,
}

impl Wait {
    /// Waits, without a time limit, until every job of `targets` is final.
    pub fn new(targets: Vec<Target>) -> Self {
        Self {
            targets,
            timeout_ms: None,
        }
    }

    /// Returns after `timeout` even if some jobs are not final, rounded down
    /// to milliseconds.
    #[must_use]
    pub fn with_timeout(mut self, timeout: Duration) -> Self {
        self.timeout_ms = Some(u64::try_from(timeout.as_millis()).unwrap_or(u64::MAX));
        self
    }

    /// The jobs and sweeps to wait for.
    pub fn targets(&self) -> &[Target] {
        &self.targets
    }

    /// How long to wait at most.
    pub fn timeout(&self) -> Option<Duration> {
        self.timeout_ms.map(Duration::from_millis)
    }
}

/// Jobs to cancel.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct Cancel {
    targets: Vec<Target>,
}

impl Cancel {
    /// Cancels every job of `targets`.
    pub fn new(targets: Vec<Target>) -> Self {
        Self { targets }
    }

    /// The jobs and sweeps to cancel.
    pub fn targets(&self) -> &[Target] {
        &self.targets
    }
}
