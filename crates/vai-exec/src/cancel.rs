//! Cancelling a parallel run, and tracking the commands it has started.
//!
//! On unix each command leads its own process group, so a signal sent to the
//! group reaches the grandchildren it started too. Elsewhere commands are
//! spawned as usual and never signalled.

use std::io;
use std::process::{Child, Command};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use super::pool::lock;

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

/// The process groups of the parallel runs that share a [`Cancel`], and
/// whether it was cancelled.
#[derive(Default)]
pub(super) struct Registry {
    interrupted: AtomicBool,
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
    /// Whether the [`Cancel`] was used. It never goes back.
    pub(super) fn is_interrupted(&self) -> bool {
        self.interrupted.load(Ordering::SeqCst)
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
        if self.is_interrupted() {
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

    /// Interrupts, sends SIGTERM to every running group and starts the grace
    /// period. [`Registry::settle`] then enforces it.
    pub(super) fn terminate(&self) {
        // Set before taking the lock, so that `spawn` either finds the flag set
        // or registers its group before the signal pass below.
        self.interrupted.store(true, Ordering::SeqCst);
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

    /// Interrupts and kills every running group at once.
    pub(super) fn kill(&self) {
        self.interrupted.store(true, Ordering::SeqCst);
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

/// A handle that ends a parallel run from another thread, such as a signal
/// handler's.
///
/// Once cancelled it stays cancelled: every run that uses it starts nothing
/// more and reports [`Outcome::Interrupted`](super::Outcome::Interrupted). A
/// run that ends otherwise leaves it as it was, so it can be reused.
#[derive(Clone, Default)]
pub struct Cancel {
    registry: Arc<Registry>,
}

impl std::fmt::Debug for Cancel {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Cancel")
            .field("cancelled", &self.registry.is_interrupted())
            .finish_non_exhaustive()
    }
}

impl Cancel {
    /// Creates a handle that has not been cancelled.
    pub fn new() -> Self {
        Self::default()
    }

    /// Stops new commands and asks running ones to end: SIGTERM to each
    /// command's process group, then SIGKILL to what is left after a grace
    /// period of five seconds. Returns at once; the run waits for the groups.
    pub fn terminate(&self) {
        self.registry.terminate();
        let registry = Arc::clone(&self.registry);
        thread::spawn(move || registry.settle());
    }

    /// Stops new commands and kills running ones at once.
    pub fn kill(&self) {
        self.registry.kill();
    }

    pub(super) fn registry(&self) -> &Registry {
        &self.registry
    }
}
