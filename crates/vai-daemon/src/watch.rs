//! Waiting for an orphaned job to end. The daemon did not spawn it, so it
//! cannot `wait` for it: it waits for the leader's exit event, then probes the
//! process group until the leader's children are gone too.

use std::time::Duration;

use vai_proto::Process;

use crate::process::group_exists;

/// How often a process group that outlived its leader is probed.
const GROUP_PROBE: Duration = Duration::from_secs(5);

/// Returns once no process of `process`'s group is left.
pub(crate) async fn until_gone(process: Process, group_probe: Option<Duration>) {
    leader_exit(process.pid()).await;
    while group_exists(process.pid()) {
        tokio::time::sleep(group_probe.unwrap_or(GROUP_PROBE)).await;
    }
}

/// Returns when process `pid` exits, or at once when it cannot be watched,
/// for example because it is already gone. The wait blocks one thread of the
/// blocking pool; orphans are few.
#[cfg(any(target_os = "linux", target_os = "macos"))]
async fn leader_exit(pid: u32) {
    let _ = tokio::task::spawn_blocking(move || block_until_exit(pid)).await;
}

#[cfg(target_os = "macos")]
fn block_until_exit(pid: u32) {
    use nix::sys::event::{EvFlags, EventFilter, FilterFlag, KEvent, Kqueue};

    let Ok(kqueue) = Kqueue::new() else { return };
    let Ok(ident) = usize::try_from(pid) else {
        return;
    };
    let exit = KEvent::new(
        ident,
        EventFilter::EVFILT_PROC,
        EvFlags::EV_ADD | EvFlags::EV_ONESHOT,
        FilterFlag::NOTE_EXIT,
        0,
        0,
    );
    // Registers and waits in one call. A process that is already gone makes
    // it return at once with an `EV_ERROR` event (ESRCH).
    let mut events = [exit];
    let _ = kqueue.kevent(&[exit], &mut events, None);
}

#[cfg(target_os = "linux")]
fn block_until_exit(pid: u32) {
    use rustix::event::{PollFd, PollFlags, poll};
    use rustix::process::{Pid, PidfdFlags, pidfd_open};

    let Some(pid) = i32::try_from(pid).ok().and_then(Pid::from_raw) else {
        return;
    };
    // Without pidfd (Linux before 5.3), fall back to probing the group.
    let Ok(fd) = pidfd_open(pid, PidfdFlags::empty()) else {
        return;
    };
    let mut fds = [PollFd::new(&fd, PollFlags::IN)];
    while let Err(rustix::io::Errno::INTR) = poll(&mut fds, None) {}
}

/// Other systems probe the group from the start.
#[cfg(not(any(target_os = "linux", target_os = "macos")))]
async fn leader_exit(_pid: u32) {}
