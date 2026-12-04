use std::collections::{BTreeMap, BTreeSet};
use std::num::NonZeroU32;

use thiserror::Error;
use vai_proto::{JobId, JobState};

/// What the daemon knows about its jobs and its CPU budget.
///
/// The CPUs of jobs that hold a reservation ([`JobState::holds_reservation`])
/// never exceed the capacity.
#[derive(Debug)]
pub struct State {
    capacity: NonZeroU32,
    reserved: u32,
    next_id: JobId,
    jobs: BTreeMap<JobId, Job>,
    queued: BTreeSet<JobId>,
}

/// One job, as the scheduler sees it.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Job {
    cpus: NonZeroU32,
    state: JobState,
}

impl Job {
    /// The CPUs it reserves while it runs.
    pub fn cpus(&self) -> NonZeroU32 {
        self.cpus
    }

    /// Where it is in its life.
    pub fn state(&self) -> JobState {
        self.state
    }
}

/// How a job that held a reservation ended.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum End {
    /// It exited with status 0.
    Succeeded,
    /// It exited otherwise, or was killed by a signal.
    Failed,
    /// It was cancelled while running.
    Cancelled,
    /// It was orphaned and its process group is gone.
    Lost,
}

impl From<End> for JobState {
    fn from(end: End) -> Self {
        match end {
            End::Succeeded => Self::Succeeded,
            End::Failed => Self::Failed,
            End::Cancelled => Self::Cancelled,
            End::Lost => Self::Lost,
        }
    }
}

/// A change the state refuses.
#[derive(Debug, Error, Clone, Eq, PartialEq)]
#[non_exhaustive]
pub enum StateError {
    /// The job needs more CPUs than the whole budget, so it could never start.
    #[error("the job needs {cpus} CPUs but the budget is {capacity}")]
    TooLarge {
        /// CPUs requested.
        cpus: NonZeroU32,
        /// The whole budget.
        capacity: NonZeroU32,
    },

    /// No job has this id.
    #[error("there is no job {0}")]
    UnknownJob(JobId),

    /// The job holds no reservation, so it cannot end that way.
    #[error("job {id} is {state:?}, not running")]
    NotRunning {
        /// The job.
        id: JobId,
        /// Its state.
        state: JobState,
    },
}

impl State {
    /// No jobs, `capacity` CPUs, and ids counting from 1.
    pub fn new(capacity: NonZeroU32) -> Self {
        Self {
            capacity,
            reserved: 0,
            next_id: JobId::new(1),
            jobs: BTreeMap::new(),
            queued: BTreeSet::new(),
        }
    }

    /// The whole CPU budget.
    pub fn capacity(&self) -> NonZeroU32 {
        self.capacity
    }

    /// The CPUs no job holds.
    pub fn free_cpus(&self) -> u32 {
        self.capacity.get() - self.reserved
    }

    /// Queues a job that needs `cpus`.
    ///
    /// # Errors
    ///
    /// [`StateError::TooLarge`] when `cpus` exceeds the capacity.
    pub fn submit(&mut self, cpus: NonZeroU32) -> Result<JobId, StateError> {
        if cpus > self.capacity {
            return Err(StateError::TooLarge {
                cpus,
                capacity: self.capacity,
            });
        }
        let id = self.next_id;
        self.next_id = id.next();
        self.jobs.insert(
            id,
            Job {
                cpus,
                state: JobState::Queued,
            },
        );
        self.queued.insert(id);
        Ok(id)
    }

    /// The job `id`.
    pub fn job(&self, id: JobId) -> Option<&Job> {
        self.jobs.get(&id)
    }

    /// Ends a running or orphaned job and releases its reservation.
    ///
    /// # Errors
    ///
    /// [`StateError::UnknownJob`], or [`StateError::NotRunning`] when the job
    /// holds no reservation.
    pub fn finish(&mut self, id: JobId, end: End) -> Result<(), StateError> {
        let job = self.jobs.get_mut(&id).ok_or(StateError::UnknownJob(id))?;
        if !job.state.holds_reservation() {
            return Err(StateError::NotRunning {
                id,
                state: job.state,
            });
        }
        job.state = end.into();
        self.reserved -= job.cpus.get();
        Ok(())
    }

    /// The queued jobs in submit order, with the CPUs each needs.
    pub(crate) fn queued(&self) -> impl Iterator<Item = (JobId, NonZeroU32)> + '_ {
        self.queued.iter().map(|id| (*id, self.jobs[id].cpus))
    }

    /// Starts a queued job and reserves its CPUs. The scheduler only passes
    /// queued jobs that fit.
    pub(crate) fn start(&mut self, id: JobId) {
        let job = self.jobs.get_mut(&id).expect("scheduled jobs exist");
        assert!(self.queued.remove(&id), "scheduled jobs are queued");
        job.state = JobState::Running;
        self.reserved += job.cpus.get();
        assert!(self.reserved <= self.capacity.get(), "scheduled jobs fit");
    }
}
