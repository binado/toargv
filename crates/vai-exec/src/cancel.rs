//! Cancelling a parallel run, and tracking the commands it has started.
//!
//! On unix each command leads its own process group, so a signal sent to the
//! group reaches the grandchildren it started too. Elsewhere commands are
//! spawned as usual and never signalled.

use std::io;
use std::process::{Child, Command};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use super::pool::{Stop, lock};

/// How long a terminated command may take to exit before it is killed.
const GRACE: Duration = Duration::from_secs(5);

/// Overrides [`GRACE`], in milliseconds. Not a supported interface: the tests
/// use it to avoid waiting the full grace period.
const GRACE_ENV: &str = "VAI_GRACE_MS";

/// How long to wait for killed processes to disappear before giving up.
const KILL_WAIT: Duration = Duration::from_secs(1);

fn grace() -> Duration {
    std::env::var(GRACE_ENV)
        .ok()
        .and_then(|ms| ms.parse().ok())
        .map_or(GRACE, Duration::from_millis)
}

/// The process groups of one parallel run.
pub(super) struct Registry {
    stop: Stop,
    state: Mutex<State>,
}

#[derive(Default)]
struct State {
    /// Leaders' pids. A group stays here after its leader was waited for until
    /// no process is left in it, since a grandchild can outlive the leader.
    groups: Vec<u32>,
    /// When terminated groups must be killed. Set by [`Registry::terminate`].
    deadline: Option<Instant>,
}

impl State {
    /// Forgets the groups that no longer have a process. A pid is not reused
    /// while its group exists, so a remaining entry is never somebody else's.
    fn prune(&mut self) {
        self.groups.retain(|&pid| group_exists(pid));
    }
}

impl Registry {
    pub(super) fn new(stop: Stop) -> Self {
        Self {
            stop,
            state: Mutex::new(State::default()),
        }
    }

    /// Spawns `command` as the leader of a new process group and registers it.
    ///
    /// Pair it with [`Registry::reaped`] once the child has been waited for. A
    /// child that starts after an interrupt is killed at once.
    pub(super) fn spawn(&self, command: &mut Command) -> io::Result<Child> {
        #[cfg(unix)]
        std::os::unix::process::CommandExt::process_group(command, 0);
        let child = command.spawn()?;
        let mut state = lock(&self.state);
        state.groups.push(child.id());
        // The interrupt may have come after the last signal pass and before
        // the registration above.
        if self.stop.is_interrupted() {
            signal_group(child.id(), Signal::Kill);
        }
        drop(state);
        Ok(child)
    }

    /// Notes that a child was waited for. Its group stays registered while a
    /// descendant is still alive.
    pub(super) fn reaped(&self) {
        lock(&self.state).prune();
    }

    /// Sends SIGTERM to every running group and starts the grace period.
    /// [`Registry::settle`] then enforces it.
    pub(super) fn terminate(&self) {
        let mut state = lock(&self.state);
        state.deadline = Some(Instant::now() + grace());
        for &pid in &state.groups {
            signal_group(pid, Signal::Term);
        }
    }

    /// After [`Registry::terminate`], waits until every group is gone and kills
    /// those still there when the grace period ends. Returns at once when no
    /// termination was started.
    pub(super) fn settle(&self) {
        let Some(deadline) = lock(&self.state).deadline else {
            return;
        };
        let mut killed = false;
        let mut give_up = None;
        loop {
            let mut state = lock(&self.state);
            state.prune();
            if state.groups.is_empty() || give_up.is_some_and(|at| Instant::now() >= at) {
                return;
            }
            if !killed && Instant::now() >= deadline {
                for &pid in &state.groups {
                    signal_group(pid, Signal::Kill);
                }
                killed = true;
                // Killed processes still need to be reaped by whoever adopted them.
                give_up = Some(Instant::now() + KILL_WAIT);
            }
            drop(state);
            thread::sleep(Duration::from_millis(10));
        }
    }

    /// Kills every running group at once.
    pub(super) fn kill_now(&self) {
        for &pid in &lock(&self.state).groups {
            signal_group(pid, Signal::Kill);
        }
    }
}

#[derive(Clone, Copy)]
enum Signal {
    Term,
    Kill,
}

#[cfg(unix)]
fn signal_group(pid: u32, signal: Signal) {
    use nix::sys::signal::{Signal as Sig, killpg};
    use nix::unistd::Pid;

    let Ok(pid) = i32::try_from(pid) else {
        return;
    };
    let signal = match signal {
        Signal::Term => Sig::SIGTERM,
        Signal::Kill => Sig::SIGKILL,
    };
    // A group that is already gone fails with ESRCH, which needs no handling.
    let _ = killpg(Pid::from_raw(pid), signal);
}

/// Whether any process, a zombie included, is still in the group.
#[cfg(unix)]
fn group_exists(pid: u32) -> bool {
    use nix::sys::signal::killpg;
    use nix::unistd::Pid;

    i32::try_from(pid).is_ok_and(|pid| killpg(Pid::from_raw(pid), None).is_ok())
}

#[cfg(not(unix))]
fn group_exists(_pid: u32) -> bool {
    false
}

#[cfg(not(unix))]
fn signal_group(_pid: u32, _signal: Signal) {}

/// A handle that ends a run from another thread, such as a signal handler's.
///
/// It is single-use: once cancelled, a run that shares it starts nothing and
/// reports [`Outcome::Interrupted`](super::Outcome::Interrupted). Cancelling
/// reaches only a parallel run; a sequential one leaves its commands attached
/// to the terminal, which delivers its own signals.
#[derive(Clone)]
pub struct Cancel {
    stop: Stop,
    registry: Arc<Registry>,
}

impl std::fmt::Debug for Cancel {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Cancel")
            .field("cancelled", &self.stop.is_interrupted())
            .finish_non_exhaustive()
    }
}

impl Default for Cancel {
    fn default() -> Self {
        Self::new()
    }
}

impl Cancel {
    /// Creates a handle that has not been cancelled.
    pub fn new() -> Self {
        let stop = Stop::new();
        let registry = Arc::new(Registry::new(stop.clone()));
        Self { stop, registry }
    }

    /// Stops new commands and asks running ones to end: SIGTERM to each
    /// command's process group, then SIGKILL to what is left after a grace
    /// period of five seconds. Returns at once; the run waits for the groups.
    pub fn terminate(&self) {
        self.stop.interrupt();
        self.registry.terminate();
        let registry = Arc::clone(&self.registry);
        thread::spawn(move || registry.settle());
    }

    /// Stops new commands and kills running ones at once.
    pub fn kill(&self) {
        self.stop.interrupt();
        self.registry.kill_now();
    }

    pub(super) fn stop(&self) -> &Stop {
        &self.stop
    }

    pub(super) fn registry(&self) -> &Registry {
        &self.registry
    }
}
