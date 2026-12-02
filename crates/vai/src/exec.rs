use std::fs::{self, File, OpenOptions};
use std::io::{self, Read, Seek, SeekFrom, Write};
use std::num::NonZeroUsize;
use std::path::{Path, PathBuf};
use std::process::{Command, ExitStatus, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::thread;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use console::Style;
use indicatif::{MultiProgress, ProgressBar, ProgressStyle};

use crate::cli::ExecOptions;
use crate::{Cmd, Error, render_command};

/// How a run of commands ended.
#[derive(Debug)]
pub enum Outcome {
    /// Every command that ran exited successfully.
    Success,
    /// A command exited unsuccessfully; this is the first such status.
    Failed(ExitStatus),
    /// The run was interrupted with Ctrl-C.
    Interrupted,
}

/// Runs each command in order with inherited standard streams.
///
/// Every command is built and rendered before the first one starts, so an
/// empty template or an unquotable argument runs nothing. Each rendered line is
/// written to standard error just before its command starts.
pub fn run_sequential(commands: &[Cmd], options: &ExecOptions) -> Result<Outcome, Error> {
    let prepared = prepare(commands)?;
    let echo = Style::new().bold().for_stderr();
    let mut first_failure: Option<Result<ExitStatus, Error>> = None;

    for (mut command, line) in prepared {
        // Ignore a closed stderr: the echo is informational.
        let _ = writeln!(io::stderr().lock(), "{}", echo.apply_to(&line));
        let failure = match command.status() {
            Ok(status) if status.success() => continue,
            Ok(status) => Ok(status),
            Err(source) => Err(spawn_error(&command, source)),
        };
        if !options.keep_going {
            return failure.map(Outcome::Failed);
        }
        if let (Err(error), Some(_)) = (&failure, &first_failure) {
            // A later spawn error is not returned, so report it here.
            let _ = writeln!(io::stderr().lock(), "error: {error}");
        }
        first_failure.get_or_insert(failure);
    }

    match first_failure {
        None => Ok(Outcome::Success),
        Some(failure) => failure.map(Outcome::Failed),
    }
}

fn prepare(commands: &[Cmd]) -> Result<Vec<(Command, String)>, Error> {
    commands
        .iter()
        .map(|cmd| {
            let command = Command::try_from(cmd)?;
            let line = render_command(&command)?;
            Ok((command, line))
        })
        .collect()
}

fn spawn_error(command: &Command, source: io::Error) -> Error {
    Error::Execute {
        program: command.get_program().to_string_lossy().into_owned(),
        source,
    }
}

/// Directory, relative to the working directory, that holds parallel run logs.
pub const LOG_ROOT: &str = ".vai";

/// Lines of a failed command's log repeated after a parallel run.
const TAIL_LINES: usize = 10;
const TAIL_BYTES: u64 = 64 * 1024;

/// Runs up to `jobs` commands at once, each writing to its own log file.
///
/// Logs go to a new directory under `.vai/logs/`, one file per command, whose
/// first line is the rendered command. Standard input is closed for every
/// command. Without `keep_going`, the first failure stops new commands from
/// starting and running ones are left to finish. "First" is completion order.
/// Ctrl-C does the same and returns [`Outcome::Interrupted`].
pub fn run_parallel(
    commands: &[Cmd],
    jobs: NonZeroUsize,
    keep_going: bool,
) -> Result<Outcome, Error> {
    let prepared = prepare(commands)?;
    let total = prepared.len();
    let run_dir = create_run_dir(Path::new(LOG_ROOT))?;
    let width = total.to_string().len();
    let queue = Mutex::new(
        prepared
            .into_iter()
            .enumerate()
            .map(|(index, (command, line))| Job {
                log: run_dir.join(format!("{:0width$}.log", index + 1)),
                command,
                line,
            }),
    );

    let stop = Arc::new(AtomicBool::new(false));
    let interrupted = Arc::new(AtomicBool::new(false));
    install_interrupt_handler(&stop, &interrupted);

    let view = View::new();
    let finished = Mutex::new(Vec::with_capacity(total));
    thread::scope(|scope| {
        for _ in 0..jobs.get().min(total) {
            scope.spawn(|| {
                while !stop.load(Ordering::SeqCst) {
                    let Some(job) = lock(&queue).next() else {
                        break;
                    };
                    let done = job.run(&view);
                    if !keep_going && done.failed() {
                        stop.store(true, Ordering::SeqCst);
                    }
                    lock(&finished).push(done);
                }
            });
        }
    });

    let finished = finished.into_inner().unwrap_or_else(|e| e.into_inner());
    if interrupted.load(Ordering::SeqCst) {
        eprintln!("logs: {}/", run_dir.display());
        return Ok(Outcome::Interrupted);
    }
    report_failures(&finished);
    eprintln!("logs: {}/", run_dir.display());
    match finished.into_iter().find(Finished::failed) {
        None => Ok(Outcome::Success),
        Some(Finished { result, .. }) => result.map(Outcome::Failed),
    }
}

struct Job {
    command: Command,
    line: String,
    log: PathBuf,
}

struct Finished {
    line: String,
    log: PathBuf,
    result: Result<ExitStatus, Error>,
}

impl Finished {
    fn failed(&self) -> bool {
        !matches!(&self.result, Ok(status) if status.success())
    }
}

impl Job {
    fn run(mut self, view: &View) -> Finished {
        let bar = view.start(&self.line);
        let started = Instant::now();
        let result = self.spawn_and_wait();
        view.finish(&bar, &self.line, &self.log, &result, started.elapsed());
        Finished {
            line: self.line,
            log: self.log,
            result,
        }
    }

    fn spawn_and_wait(&mut self) -> Result<ExitStatus, Error> {
        let log_error = |source| Error::Log {
            path: self.log.clone(),
            source,
        };
        let mut stdout = File::create(&self.log).map_err(log_error)?;
        writeln!(stdout, "$ {}", self.line).map_err(log_error)?;
        let stderr = stdout.try_clone().map_err(log_error)?;

        self.command
            .stdin(Stdio::null())
            .stdout(stdout)
            .stderr(stderr)
            .spawn()
            .and_then(|mut child| child.wait())
            .map_err(|source| spawn_error(&self.command, source))
    }
}

/// The live view on standard error: a spinner per running command, replaced
/// by a mark when it finishes. Without a terminal it prints one plain line
/// per finished command instead.
struct View {
    multi: MultiProgress,
    running: ProgressStyle,
    done: ProgressStyle,
    ok: Style,
    failed: Style,
    dim: Style,
}

impl View {
    fn new() -> Self {
        Self {
            multi: MultiProgress::new(),
            running: ProgressStyle::with_template("{spinner:.cyan} {wide_msg} {elapsed:.dim}")
                .expect("valid template"),
            done: ProgressStyle::with_template("{wide_msg}").expect("valid template"),
            ok: Style::new().green().for_stderr(),
            failed: Style::new().red().for_stderr(),
            dim: Style::new().dim().for_stderr(),
        }
    }

    fn start(&self, line: &str) -> ProgressBar {
        let bar = self
            .multi
            .add(ProgressBar::new_spinner().with_style(self.running.clone()));
        bar.set_message(line.to_owned());
        bar.enable_steady_tick(Duration::from_millis(100));
        bar
    }

    fn finish(
        &self,
        bar: &ProgressBar,
        line: &str,
        log: &Path,
        result: &Result<ExitStatus, Error>,
        elapsed: Duration,
    ) {
        let message = match result {
            Ok(status) if status.success() => format!(
                "{} {line} {}",
                self.ok.apply_to("✓"),
                self.dim.apply_to(format!("{:.1}s", elapsed.as_secs_f64()))
            ),
            Ok(status) => format!(
                "{} {line}  {}  {}",
                self.failed.apply_to("✗"),
                self.failed.apply_to(status),
                self.dim.apply_to(log.display())
            ),
            Err(error) => format!(
                "{} {line}  {}",
                self.failed.apply_to("✗"),
                self.failed.apply_to(error)
            ),
        };
        bar.set_style(self.done.clone());
        if self.multi.is_hidden() {
            eprintln!("{message}");
        }
        bar.finish_with_message(message);
    }
}

fn report_failures(finished: &[Finished]) {
    for done in finished.iter().filter(|done| done.failed()) {
        eprintln!();
        match &done.result {
            Ok(status) => {
                eprintln!("--- {} ({status}): {}", done.log.display(), done.line);
                for line in tail(&done.log) {
                    eprintln!("{line}");
                }
            }
            Err(error) => eprintln!("--- {}: {error}", done.line),
        }
    }
}

/// The last `TAIL_LINES` lines of a log, read from at most its last
/// `TAIL_BYTES` bytes so a large log is never loaded whole.
fn tail(log: &Path) -> Vec<String> {
    read_tail(log).unwrap_or_default()
}

fn read_tail(log: &Path) -> io::Result<Vec<String>> {
    let mut file = File::open(log)?;
    let length = file.metadata()?.len();
    let start = length.saturating_sub(TAIL_BYTES);
    file.seek(SeekFrom::Start(start))?;
    let mut bytes = Vec::new();
    file.take(TAIL_BYTES).read_to_end(&mut bytes)?;

    let text = String::from_utf8_lossy(&bytes);
    let mut lines = text.lines();
    if start > 0 {
        // The window began inside a line.
        lines.next();
    }
    let lines: Vec<&str> = lines.collect();
    let first = lines.len().saturating_sub(TAIL_LINES);
    Ok(lines[first..]
        .iter()
        .map(|line| (*line).to_owned())
        .collect())
}

/// Ctrl-C stops new commands from starting. Running commands share the
/// terminal's process group, so they receive the interrupt themselves and vai
/// waits for them. A second Ctrl-C exits at once.
fn install_interrupt_handler(stop: &Arc<AtomicBool>, interrupted: &Arc<AtomicBool>) {
    let stop = Arc::clone(stop);
    let interrupted = Arc::clone(interrupted);
    // Without the handler, Ctrl-C keeps its default effect of ending vai at once.
    let _ = ctrlc::set_handler(move || {
        if interrupted.swap(true, Ordering::SeqCst) {
            std::process::exit(130);
        }
        stop.store(true, Ordering::SeqCst);
    });
}

/// Creates `<root>/logs/<UTC timestamp>/`, adding `-2`, `-3`, ... when a run
/// in the same second already used the name, and a `.gitignore` in `root`.
fn create_run_dir(root: &Path) -> Result<PathBuf, Error> {
    let logs = root.join("logs");
    let log_error = |path: &Path| {
        let path = path.to_owned();
        move |source| Error::Log { path, source }
    };
    fs::create_dir_all(&logs).map_err(log_error(&logs))?;

    let ignore = root.join(".gitignore");
    match OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&ignore)
    {
        Ok(mut file) => file.write_all(b"*\n").map_err(log_error(&ignore))?,
        Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {}
        Err(error) => return Err(log_error(&ignore)(error)),
    }

    let stamp = utc_stamp(SystemTime::now());
    for attempt in 1.. {
        let name = if attempt == 1 {
            stamp.clone()
        } else {
            format!("{stamp}-{attempt}")
        };
        let dir = logs.join(name);
        match fs::create_dir(&dir) {
            Ok(()) => return Ok(dir),
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {}
            Err(error) => return Err(log_error(&dir)(error)),
        }
    }
    unreachable!("an unbounded range always yields another attempt")
}

/// Formats a time as `yyyymmdd-HHMMSS` in UTC.
fn utc_stamp(time: SystemTime) -> String {
    let seconds = time.duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs());
    let (year, month, day) = civil_from_days(seconds / 86_400);
    let of_day = seconds % 86_400;
    format!(
        "{year:04}{month:02}{day:02}-{:02}{:02}{:02}",
        of_day / 3600,
        of_day / 60 % 60,
        of_day % 60
    )
}

/// Converts days since 1970-01-01 to a proleptic Gregorian date, following
/// Howard Hinnant's `civil_from_days`.
fn civil_from_days(days: u64) -> (u64, u64, u64) {
    let z = days + 719_468;
    let era = z / 146_097;
    let doe = z % 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = yoe + era * 400 + u64::from(month <= 2);
    (year, month, day)
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(|e| e.into_inner())
}
