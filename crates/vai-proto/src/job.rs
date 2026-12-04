use std::fmt;
use std::str::FromStr;

use serde::{Deserialize, Serialize};

use crate::ParseError;

/// A job's id. Ids keep increasing and are never reused.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct JobId(u64);

impl JobId {
    /// The id `value`.
    pub const fn new(value: u64) -> Self {
        Self(value)
    }

    /// The id as a number.
    pub const fn get(self) -> u64 {
        self.0
    }

    /// The id after this one.
    #[must_use]
    pub const fn next(self) -> Self {
        Self(self.0 + 1)
    }
}

impl fmt::Display for JobId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.0.fmt(f)
    }
}

impl FromStr for JobId {
    type Err = ParseError;

    fn from_str(text: &str) -> Result<Self, ParseError> {
        // `u64::from_str` accepts a leading `+`; an id is digits only.
        if text.is_empty() || !text.bytes().all(|byte| byte.is_ascii_digit()) {
            return Err(ParseError::JobId(text.to_owned()));
        }
        text.parse()
            .map(Self)
            .map_err(|_| ParseError::JobId(text.to_owned()))
    }
}

/// Where a job is in its life. See the state diagram in `DESIGN.md`.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum JobState {
    /// Waiting for CPUs.
    Queued,
    /// Held back from starting until resumed.
    Paused,
    /// Running, spawned by this daemon.
    Running,
    /// Exited with status 0.
    Succeeded,
    /// Exited with another status, by a signal, or could not start.
    Failed,
    /// Cancelled before or while running.
    Cancelled,
    /// Was running when the daemon died and its process group is still alive.
    /// It keeps its reservation.
    Orphaned,
    /// An orphaned job whose process group ended; its exit status is unknown.
    Lost,
    /// Was queued or paused when the daemon died; must be resubmitted.
    Stale,
}

impl JobState {
    /// The state as written in JSON and shown to users.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Queued => "queued",
            Self::Paused => "paused",
            Self::Running => "running",
            Self::Succeeded => "succeeded",
            Self::Failed => "failed",
            Self::Cancelled => "cancelled",
            Self::Orphaned => "orphaned",
            Self::Lost => "lost",
            Self::Stale => "stale",
        }
    }

    /// Whether the job will never change state again.
    pub const fn is_final(self) -> bool {
        matches!(
            self,
            Self::Succeeded | Self::Failed | Self::Cancelled | Self::Lost
        )
    }

    /// Whether the job holds CPUs and GPUs in the budget.
    pub const fn holds_reservation(self) -> bool {
        matches!(self, Self::Running | Self::Orphaned)
    }
}

impl fmt::Display for JobState {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}
