//! Tracking and terminating the commands a parallel run has started.
//!
//! On unix each command leads its own process group, so a signal sent to the
//! group reaches the grandchildren it started too. Elsewhere commands are
//! spawned as usual and never signalled.

use std::io;
use std::process::{Child, Command};
use std::sync::Arc;
use std::sync::Mutex;
use std::thread;
use std::time::{Duration, Instant};

use crate::pool::{Stop, lock};

/// How long a terminated command may take to exit before it is killed.
const GRACE: Duration = Duration::from_secs(5);

/// Overrides [`GRACE`], in milliseconds. Not a supported interface: the tests
/// use it to avoid waiting the full grace period.
const GRACE_ENV: &str = "VAI_GRACE_MS";

fn grace() -> Duration {
    std::env::var(GRACE_ENV)
        .ok()
        .and_then(|ms| ms.parse().ok())
        .map_or(GRACE, Duration::from_millis)
}

/// The running commands of one parallel run.
pub struct Registry {
    stop: Stop,
    pids: Mutex<Vec<u32>>,
}

impl Registry {
    pub fn new(stop: Stop) -> Self {
        Self {
            stop,
            pids: Mutex::new(Vec::new()),
        }
    }

    /// Spawns `command` as the leader of a new process group and registers it.
    ///
    /// Pair it with [`Registry::deregister`] once the child has been waited
    /// for. A child that starts after an interrupt is killed at once.
    pub fn spawn(&self, command: &mut Command) -> io::Result<Child> {
        #[cfg(unix)]
        std::os::unix::process::CommandExt::process_group(command, 0);
        let child = command.spawn()?;
        let mut pids = lock(&self.pids);
        pids.push(child.id());
        // The interrupt may have come after the last signal pass and before
        // the registration above.
        if self.stop.is_interrupted() {
            signal_group(child.id(), Signal::Kill);
        }
        drop(pids);
        Ok(child)
    }

    /// Forgets a child that has been waited for, so its pid is never signalled.
    pub fn deregister(&self, pid: u32) {
        lock(&self.pids).retain(|&p| p != pid);
    }

    /// Asks every running command's group to exit, then kills what is left
    /// after the grace period.
    pub fn terminate(&self) {
        self.signal_all(Signal::Term);
        let deadline = Instant::now() + grace();
        while Instant::now() < deadline && !lock(&self.pids).is_empty() {
            thread::sleep(Duration::from_millis(10));
        }
        self.kill_now();
    }

    /// Kills every running command's group at once.
    pub fn kill_now(&self) {
        self.signal_all(Signal::Kill);
    }

    /// Signals under the lock, so a pid that was deregistered is never hit.
    fn signal_all(&self, signal: Signal) {
        for &pid in lock(&self.pids).iter() {
            signal_group(pid, signal);
        }
    }
}

/// Sets up the signal handler: the first SIGINT, SIGTERM or SIGHUP stops new
/// commands and terminates running ones; the next one kills them and exits.
pub fn install_signal_handler(stop: &Stop, registry: &Arc<Registry>) {
    let stop = stop.clone();
    let registry = Arc::clone(registry);
    // Without the handler, a signal keeps its default effect of ending vai at once.
    let _ = ctrlc::set_handler(move || {
        if stop.interrupt() {
            registry.kill_now();
            std::process::exit(130);
        }
        let registry = Arc::clone(&registry);
        thread::spawn(move || registry.terminate());
    });
}

#[derive(Clone, Copy)]
enum Signal {
    Term,
    Kill,
}

#[cfg(unix)]
fn signal_group(pid: u32, signal: Signal) {
    let Ok(pid) = libc::pid_t::try_from(pid) else {
        return;
    };
    let signal = match signal {
        Signal::Term => libc::SIGTERM,
        Signal::Kill => libc::SIGKILL,
    };
    // SAFETY: `kill` takes plain integers and touches no memory. The negated
    // pid addresses the process group the child leads. A group that is already
    // gone makes it fail with ESRCH, which needs no handling.
    unsafe {
        libc::kill(-pid, signal);
    }
}

#[cfg(not(unix))]
fn signal_group(_pid: u32, _signal: Signal) {}
