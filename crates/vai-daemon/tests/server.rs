use std::collections::BTreeMap;
use std::num::NonZeroU32;
use std::os::unix::process::CommandExt;
use std::path::PathBuf;
use std::time::Duration;

use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::net::UnixStream;
use tokio::task::JoinHandle;
use vai_daemon::{Config, DaemonError, Paths, Store, run};
use vai_proto::{
    Argv, Cancel, Exit, Handshake, JobId, JobRecord, JobState, LogRange, LogStream, Logs, Process,
    Request, RequestError, Response, Resubmit, Show, Shutdown, Status, Submit, Target, Wait,
};

struct Daemon {
    dir: tempfile::TempDir,
    paths: Paths,
    task: JoinHandle<Result<(), DaemonError>>,
}

fn temp() -> (tempfile::TempDir, Paths) {
    // Short, so the socket path fits in `sun_path`.
    let dir = tempfile::Builder::new().tempdir_in("/tmp").unwrap();
    let paths = Paths::new(dir.path().join("vai"));
    (dir, paths)
}

fn config(cpus: u32) -> Config {
    Config::new(NonZeroU32::new(cpus).unwrap())
        .with_grace(Duration::from_millis(500))
        .with_group_probe(Duration::from_millis(50))
}

async fn start(cpus: u32) -> Daemon {
    let (dir, paths) = temp();
    start_in(dir, paths, cpus).await
}

async fn start_in(dir: tempfile::TempDir, paths: Paths, cpus: u32) -> Daemon {
    let task = tokio::spawn(run(paths.clone(), config(cpus)));
    for _ in 0..200 {
        if UnixStream::connect(paths.socket()).await.is_ok() {
            return Daemon { dir, paths, task };
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    panic!("the daemon did not start: {:?}", task.await);
}

impl Daemon {
    async fn send_line(&self, line: &str) -> (Handshake, Response) {
        let stream = UnixStream::connect(self.paths.socket()).await.unwrap();
        let (read, mut write) = stream.into_split();
        let mut lines = BufReader::new(read).lines();
        let handshake = serde_json::from_str(&lines.next_line().await.unwrap().unwrap()).unwrap();
        write
            .write_all(format!("{line}\n").as_bytes())
            .await
            .unwrap();
        let response = lines.next_line().await.unwrap().unwrap();
        (handshake, serde_json::from_str(&response).unwrap())
    }

    async fn request(&self, request: Request) -> Response {
        self.send_line(&serde_json::to_string(&request).unwrap())
            .await
            .1
    }

    async fn submit(&self, cpus: u32, words: &[&str]) -> JobId {
        let words = words.iter().map(|word| (*word).to_owned()).collect();
        let submit = Submit::new(Argv::new(words).unwrap(), PathBuf::from("/"))
            .with_cpus(NonZeroU32::new(cpus).unwrap())
            .with_env(BTreeMap::from([(
                "PATH".to_owned(),
                "/bin:/usr/bin".to_owned(),
            )]));
        match self.request(Request::Submit(submit)).await {
            Response::Submitted { id } => id,
            other => panic!("not submitted: {other:?}"),
        }
    }

    async fn wait(&self, ids: &[JobId], timeout: Option<Duration>) -> (Vec<JobRecord>, bool) {
        let mut wait = Wait::new(ids.iter().copied().map(Target::Job).collect());
        if let Some(timeout) = timeout {
            wait = wait.with_timeout(timeout);
        }
        match self.request(Request::Wait(wait)).await {
            Response::Waited { jobs, timed_out } => (jobs, timed_out),
            other => panic!("not waited: {other:?}"),
        }
    }

    async fn show(&self, id: JobId) -> JobRecord {
        match self
            .request(Request::Show(Show::new(Target::Job(id))))
            .await
        {
            Response::Job { job } => job,
            other => panic!("not shown: {other:?}"),
        }
    }

    async fn logs(&self, logs: Logs) -> (String, u64) {
        match self.request(Request::Logs(logs)).await {
            Response::Logs { text, next_offset } => (text, next_offset),
            other => panic!("no logs: {other:?}"),
        }
    }

    /// Stops the daemon, returning its directory for a look after.
    async fn shut_down(self) -> tempfile::TempDir {
        let response = self
            .request(Request::Shutdown(Shutdown::new().forced()))
            .await;
        assert_eq!(response, Response::ShuttingDown);
        self.task.await.unwrap().unwrap();
        assert!(!self.paths.socket().exists(), "the socket is removed");
        self.dir
    }
}

fn group_exists(pid: u32) -> bool {
    std::process::Command::new("kill")
        .args(["-0", "--", &format!("-{pid}")])
        .stderr(std::process::Stdio::null())
        .status()
        .unwrap()
        .success()
}

#[tokio::test(flavor = "multi_thread")]
async fn the_handshake_comes_first_and_bad_lines_are_refused() {
    let daemon = start(1).await;
    let (handshake, response) = daemon.send_line("{\"type\":\"launch\"}").await;
    assert_eq!(handshake, Handshake::new(env!("CARGO_PKG_VERSION")));
    assert!(
        matches!(
            response,
            Response::Error {
                error: RequestError::BadRequest { .. }
            }
        ),
        "{response:?}"
    );
    daemon.shut_down().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_job_runs_to_success_with_its_output_in_its_logs() {
    let daemon = start(2).await;
    let id = daemon
        .submit(1, &["sh", "-c", "echo out; echo err >&2"])
        .await;

    let (jobs, timed_out) = daemon.wait(&[id], None).await;

    assert!(!timed_out);
    assert_eq!(jobs[0].state(), JobState::Succeeded);
    assert_eq!(jobs[0].exit(), Some(Exit::Code(0)));
    assert!(jobs[0].process().is_some() && jobs[0].ended_ms().is_some());
    assert_eq!(daemon.logs(Logs::new(Target::Job(id))).await.0, "out\n");
    let stderr = Logs::new(Target::Job(id)).with_stream(LogStream::Stderr);
    assert_eq!(daemon.logs(stderr).await.0, "err\n");
    let store = Store::open(daemon.paths.clone()).unwrap();
    assert_eq!(store.read(id).unwrap(), jobs[0], "meta.json is up to date");
    assert_eq!(store.next_id().unwrap(), JobId::new(2));
    daemon.shut_down().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_failing_or_unstartable_job_fails() {
    let daemon = start(1).await;
    let exits = daemon.submit(1, &["sh", "-c", "exit 3"]).await;
    let missing = daemon.submit(1, &["/no/such/program"]).await;

    let (jobs, _) = daemon.wait(&[exits, missing], None).await;

    assert_eq!(jobs[0].state(), JobState::Failed);
    assert_eq!(jobs[0].exit(), Some(Exit::Code(3)));
    assert_eq!(jobs[1].state(), JobState::Failed);
    let stderr = Logs::new(Target::Job(missing)).with_stream(LogStream::Stderr);
    let (text, _) = daemon.logs(stderr).await;
    assert!(text.starts_with("vai: failed to start:"), "{text}");
    daemon.shut_down().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn jobs_share_the_cpu_budget() {
    let daemon = start(2).await;
    let first = daemon.submit(2, &["sleep", "0.5"]).await;
    let second = daemon.submit(2, &["true"]).await;
    tokio::time::sleep(Duration::from_millis(100)).await;

    let Response::Jobs { jobs } = daemon.request(Request::Status(Status::all())).await else {
        panic!("no jobs");
    };
    let states: Vec<_> = jobs.iter().map(JobRecord::state).collect();
    assert_eq!(states, [JobState::Running, JobState::Queued]);

    let (jobs, _) = daemon.wait(&[first, second], None).await;
    assert!(jobs[1].started_ms() >= jobs[0].ended_ms(), "{jobs:?}");
    daemon.shut_down().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_job_larger_than_the_budget_or_an_unknown_job_is_refused() {
    let daemon = start(2).await;
    let submit = Submit::new(Argv::new(vec!["true".to_owned()]).unwrap(), "/".into())
        .with_cpus(NonZeroU32::new(3).unwrap());
    let response = daemon.request(Request::Submit(submit)).await;
    assert_eq!(
        response,
        RequestError::TooLarge {
            cpus: NonZeroU32::new(3).unwrap(),
            capacity: NonZeroU32::new(2).unwrap()
        }
        .into()
    );
    let response = daemon
        .request(Request::Show(Show::new("9".parse().unwrap())))
        .await;
    assert_eq!(
        response,
        RequestError::UnknownTarget {
            target: "9".parse().unwrap()
        }
        .into()
    );
    daemon.shut_down().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_wait_returns_current_states_when_it_times_out() {
    let daemon = start(1).await;
    let id = daemon.submit(1, &["sleep", "5"]).await;

    let (jobs, timed_out) = daemon.wait(&[id], Some(Duration::from_millis(100))).await;

    assert!(timed_out);
    assert_eq!(jobs[0].state(), JobState::Running);
    daemon.shut_down().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn cancelling_kills_the_whole_process_group() {
    let daemon = start(2).await;
    let running = daemon.submit(1, &["sh", "-c", "sleep 30 & sleep 30"]).await;
    let queued = daemon.submit(2, &["true"]).await;
    let pid = loop {
        if let Some(process) = daemon.show(running).await.process() {
            break process.pid();
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    };
    tokio::time::sleep(Duration::from_millis(100)).await;
    assert!(group_exists(pid));

    let targets = vec![Target::Job(running), Target::Job(queued)];
    let response = daemon.request(Request::Cancel(Cancel::new(targets))).await;
    assert_eq!(
        response,
        Response::Cancelled {
            ids: vec![running, queued]
        }
    );

    let (jobs, _) = daemon.wait(&[running, queued], None).await;
    assert_eq!(jobs[0].state(), JobState::Cancelled);
    assert_eq!(jobs[0].exit(), Some(Exit::Signal(15)));
    assert_eq!(jobs[1].state(), JobState::Cancelled);
    assert_eq!(
        jobs[1].started_ms(),
        None,
        "a cancelled queued job never starts"
    );
    tokio::time::sleep(Duration::from_millis(100)).await;
    assert!(!group_exists(pid), "the background sleep is gone too");
    daemon.shut_down().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn logs_are_read_by_tail_or_offset() {
    let daemon = start(1).await;
    let id = daemon
        .submit(1, &["sh", "-c", "printf 'a\\nb\\nc\\n'"])
        .await;
    daemon.wait(&[id], None).await;
    let logs = || Logs::new(Target::Job(id));

    assert_eq!(daemon.logs(logs()).await, ("a\nb\nc\n".to_owned(), 6));
    assert_eq!(
        daemon.logs(logs().with_range(LogRange::Tail(2))).await,
        ("b\nc\n".to_owned(), 6)
    );
    assert_eq!(
        daemon.logs(logs().with_range(LogRange::Tail(10))).await.0,
        "a\nb\nc\n"
    );
    assert_eq!(
        daemon.logs(logs().with_range(LogRange::Offset(4))).await,
        ("c\n".to_owned(), 6)
    );
    assert_eq!(
        daemon.logs(logs().with_range(LogRange::Offset(6))).await,
        (String::new(), 6)
    );
    daemon.shut_down().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_cancelled_job_holds_its_cpus_until_its_whole_group_is_gone() {
    let daemon = start(1).await;
    // The leader dies on SIGTERM; its child ignores it, and only SIGKILL after
    // the grace ends it.
    let script = r#"sh -c 'trap "" TERM; sleep 30' & sleep 30"#;
    let id = daemon.submit(1, &["sh", "-c", script]).await;
    let pid = loop {
        if let Some(process) = daemon.show(id).await.process() {
            break process.pid();
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    };
    tokio::time::sleep(Duration::from_millis(200)).await;
    daemon
        .request(Request::Cancel(Cancel::new(vec![Target::Job(id)])))
        .await;

    let (jobs, timed_out) = daemon.wait(&[id], Some(Duration::from_millis(200))).await;
    assert!(timed_out, "still running: {:?}", jobs[0].state());
    assert!(group_exists(pid));

    let (jobs, _) = daemon.wait(&[id], None).await;
    assert_eq!(jobs[0].state(), JobState::Cancelled);
    assert!(!group_exists(pid), "the stubborn child was killed");
    daemon.shut_down().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_forced_shutdown_starts_nothing_while_it_waits() {
    let daemon = start(2).await;
    let marker = daemon.dir.path().join("started");
    let stubborn = r#"sh -c 'trap "" TERM; sleep 30' & sleep 30"#;
    let slow = daemon.submit(1, &["sh", "-c", stubborn]).await;
    let quick = daemon.submit(1, &["sleep", "30"]).await;
    let queued = daemon.submit(1, &["touch", marker.to_str().unwrap()]).await;
    while daemon.show(quick).await.state() != JobState::Running
        || daemon.show(slow).await.state() != JobState::Running
    {
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    tokio::time::sleep(Duration::from_millis(200)).await;

    let store = Store::open(daemon.paths.clone()).unwrap();
    let _dir = daemon.shut_down().await;
    assert!(!marker.exists(), "the queued job never started");
    assert_eq!(store.read(queued).unwrap().state(), JobState::Queued);
}

#[tokio::test(flavor = "multi_thread")]
async fn shutdown_is_refused_while_jobs_run_unless_forced() {
    let daemon = start(1).await;
    let id = daemon.submit(1, &["sleep", "30"]).await;
    while daemon.show(id).await.state() != JobState::Running {
        tokio::time::sleep(Duration::from_millis(10)).await;
    }

    let response = daemon.request(Request::Shutdown(Shutdown::new())).await;
    assert_eq!(
        response,
        RequestError::StillRunning { ids: vec![id] }.into()
    );

    let store = Store::open(daemon.paths.clone()).unwrap();
    let _dir = daemon.shut_down().await;
    assert_eq!(store.read(id).unwrap().state(), JobState::Cancelled);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_second_daemon_on_the_same_directory_refuses_to_start() {
    let daemon = start(1).await;
    let error = run(daemon.paths.clone(), config(1)).await.unwrap_err();
    assert!(matches!(error, DaemonError::AlreadyRunning), "{error}");
    daemon.shut_down().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_restarted_daemon_orphans_live_jobs_and_stales_queued_ones() {
    let (dir, paths) = temp();
    let store = Store::open(paths.clone()).unwrap();
    // A job left running by a daemon that died. Its leader is gone (and
    // reaped), but the group lives on in a background `sleep`.
    let mut leader = std::process::Command::new("sh")
        .args(["-c", "sleep 1 &"])
        .process_group(0)
        .spawn()
        .unwrap();
    let pid = leader.id();
    leader.wait().unwrap();
    assert!(group_exists(pid));
    let argv = Argv::new(vec!["true".to_owned()]).unwrap();
    let submit = Submit::new(argv, "/".into()).with_cpus(NonZeroU32::new(2).unwrap());
    let mut orphan = JobRecord::queued(JobId::new(1), &submit, 0);
    orphan.set_state(JobState::Running);
    orphan.set_started(1, Process::new(pid, 12345));
    store.write(&orphan).unwrap();
    store
        .write(&JobRecord::queued(JobId::new(2), &submit, 0))
        .unwrap();
    store.set_next_id(JobId::new(3)).unwrap();

    let daemon = start_in(dir, paths, 2).await;
    assert_eq!(daemon.show(JobId::new(1)).await.state(), JobState::Orphaned);
    assert_eq!(daemon.show(JobId::new(2)).await.state(), JobState::Stale);
    let fresh = daemon.submit(1, &["true"]).await;
    assert_eq!(fresh, JobId::new(3));
    assert_eq!(daemon.show(fresh).await.state(), JobState::Queued);

    let (jobs, _) = daemon.wait(&[JobId::new(1), fresh], None).await;
    assert_eq!(jobs[0].state(), JobState::Lost);
    assert_eq!(jobs[0].exit(), None);
    assert!(!group_exists(pid), "lost only once the whole group ended");
    assert_eq!(jobs[1].state(), JobState::Succeeded);

    let resubmit = Resubmit::all_stale(BTreeMap::new());
    let response = daemon.request(Request::Resubmit(resubmit)).await;
    assert_eq!(
        response,
        Response::Resubmitted {
            ids: vec![JobId::new(2)]
        }
    );
    let (jobs, _) = daemon.wait(&[JobId::new(2)], None).await;
    assert_eq!(jobs[0].state(), JobState::Succeeded);
    let response = daemon
        .request(Request::Resubmit(Resubmit::new(
            vec![Target::Job(fresh)],
            BTreeMap::new(),
        )))
        .await;
    assert_eq!(
        response,
        RequestError::NotStale {
            id: fresh,
            state: JobState::Succeeded
        }
        .into()
    );
    daemon.shut_down().await;
}
