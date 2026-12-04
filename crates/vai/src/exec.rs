use std::fs::{self, File};
use std::io::{self, BufRead, BufReader, Read, Seek, SeekFrom, Write};
use std::num::NonZeroUsize;
use std::path::{Path, PathBuf};
use std::process::{Command, ExitStatus, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::thread;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use crate::cli::ExecOptions;
use crate::style;
use console::Style;
use indicatif::{MultiProgress, ProgressBar, ProgressStyle};
use vai::{Cmd, Error, render_command};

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
    let echo = style::echo();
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

/// Runs up to `jobs` commands at once, streaming their output.
///
/// Each output line is written to this process's matching stream, prefixed
/// with the command's label when it has one. Lines of different commands never
/// split each other. With `log_dir`, the raw lines are also written to
/// `<log_dir>/<UTC time>/<NNN>.log`, one file per command, whose first line is
/// the rendered command. Standard input is closed for every command. Without
/// `keep_going`, the first failure stops new commands from starting and running
/// ones are left to finish. "First" is completion order. Ctrl-C does the same
/// and returns [`Outcome::Interrupted`].
///
/// With `progress`, nothing is streamed. A spinner per command is shown
/// instead, and each command's output goes to its log, or is discarded when
/// there is no `log_dir`.
pub fn run_parallel(
    commands: &[Cmd],
    jobs: NonZeroUsize,
    keep_going: bool,
    progress: bool,
    log_dir: Option<&Path>,
) -> Result<Outcome, Error> {
    let prepared = prepare(commands)?;
    let total = prepared.len();
    let run_dir = log_dir.map(create_run_dir).transpose()?;
    if progress && run_dir.is_none() {
        style::warning(
            "no log directory set, command output is discarded; use --log-dir to keep it",
        );
    }
    let width = total.to_string().len();
    let queue = Mutex::new(prepared.into_iter().zip(commands).enumerate().map(
        |(index, ((command, line), cmd))| {
            Job {
                log: run_dir
                    .as_ref()
                    .map(|dir| dir.join(format!("{:0width$}.log", index + 1))),
                label: cmd.label().map(str::to_owned),
                command,
                line,
            }
        },
    ));

    let stop = Arc::new(AtomicBool::new(false));
    let interrupted = Arc::new(AtomicBool::new(false));
    install_interrupt_handler(&stop, &interrupted);

    let ui = if progress {
        Ui::Progress(Box::new(View::new()))
    } else {
        Ui::Stream(Mutex::new(()))
    };
    let finished = Mutex::new(Vec::with_capacity(total));
    thread::scope(|scope| {
        for _ in 0..jobs.get().min(total) {
            scope.spawn(|| {
                while !stop.load(Ordering::SeqCst) {
                    let Some(job) = lock(&queue).next() else {
                        break;
                    };
                    let stop_if = |failed: bool| {
                        if failed && !keep_going {
                            stop.store(true, Ordering::SeqCst);
                        }
                    };
                    let done = job.run(&ui, &|status| stop_if(!status.success()));
                    stop_if(done.failed());
                    lock(&finished).push(done);
                }
            });
        }
    });

    let finished = finished.into_inner().unwrap_or_else(|e| e.into_inner());
    let interrupted = interrupted.load(Ordering::SeqCst);
    if !interrupted {
        report_failures(&finished, progress);
        if progress && run_dir.is_none() && finished.iter().any(Finished::failed) {
            style::hint("output was discarded; rerun with --log-dir to see why");
        }
    }
    if let Some(dir) = &run_dir {
        eprintln!("logs: {}/", dir.display());
    }
    if interrupted {
        return Ok(Outcome::Interrupted);
    }
    match finished.into_iter().find(Finished::failed) {
        None => Ok(Outcome::Success),
        Some(Finished { result, .. }) => result.map(Outcome::Failed),
    }
}

struct Job {
    command: Command,
    line: String,
    label: Option<String>,
    log: Option<PathBuf>,
}

struct Finished {
    line: String,
    log: Option<PathBuf>,
    result: Result<ExitStatus, Error>,
}

impl Finished {
    fn failed(&self) -> bool {
        !matches!(&self.result, Ok(status) if status.success())
    }
}

/// Which of this process's streams a line goes to.
#[derive(Clone, Copy)]
enum Stream {
    Stdout,
    Stderr,
}

/// The most bytes buffered for one line. A longer line is written in pieces:
/// the log gets them back to back, our streams get one prefixed line each.
const MAX_LINE: u64 = 64 * 1024;

/// Where a command's lines go: our streams under one lock, and its log file.
struct Sink<'a> {
    output: &'a Mutex<()>,
    prefix: Option<String>,
    log: Option<Mutex<File>>,
}

impl Sink<'_> {
    /// Writes one raw line, which may lack its newline at end of input.
    ///
    /// Write errors are ignored: the reader must keep draining the pipe or the
    /// child would block on it.
    fn write(&self, stream: Stream, line: &[u8]) {
        if let Some(log) = &self.log {
            let _ = lock(log).write_all(line);
        }
        let _guard = lock(self.output);
        let _ = match stream {
            Stream::Stdout => self.emit(io::stdout().lock(), line),
            Stream::Stderr => self.emit(io::stderr().lock(), line),
        };
    }

    fn emit(&self, mut out: impl Write, line: &[u8]) -> io::Result<()> {
        if let Some(prefix) = &self.prefix {
            out.write_all(prefix.as_bytes())?;
        }
        out.write_all(line)?;
        if !line.ends_with(b"\n") {
            out.write_all(b"\n")?;
        }
        out.flush()
    }

    fn pump(&self, stream: Stream, source: impl Read) {
        let mut reader = BufReader::new(source);
        let mut line = Vec::new();
        loop {
            line.clear();
            match (&mut reader).take(MAX_LINE).read_until(b'\n', &mut line) {
                Ok(0) | Err(_) => break,
                Ok(_) => self.write(stream, &line),
            }
        }
    }
}

/// How a run shows its commands.
enum Ui {
    /// Prefixed lines, written under this lock.
    Stream(Mutex<()>),
    /// A spinner per command; output goes to the logs.
    Progress(Box<View>),
}

impl Job {
    /// Runs the command. `on_exit` may hear its status before this returns.
    fn run(mut self, ui: &Ui, on_exit: &dyn Fn(&ExitStatus)) -> Finished {
        let result = match ui {
            Ui::Stream(output) => self.stream(output, on_exit),
            Ui::Progress(view) => {
                let bar = view.start(&self.line);
                let started = Instant::now();
                let result = self.capture();
                view.finish(
                    &bar,
                    &self.line,
                    self.log.as_deref(),
                    &result,
                    started.elapsed(),
                );
                result
            }
        };
        Finished {
            line: self.line,
            log: self.log,
            result,
        }
    }

    /// Creates the log file with the command line as its first line.
    fn create_log(&self) -> Result<Option<File>, Error> {
        self.log
            .as_ref()
            .map(|path| {
                let log_error = |source| Error::Log {
                    path: path.clone(),
                    source,
                };
                let mut file = File::create(path).map_err(log_error)?;
                writeln!(file, "$ {}", self.line).map_err(log_error)?;
                Ok(file)
            })
            .transpose()
    }

    /// Sends both streams to the log, or discards them without one.
    fn capture(&mut self) -> Result<ExitStatus, Error> {
        let (stdout, stderr) = match self.create_log()? {
            Some(file) => {
                let log_error = |source| Error::Log {
                    path: self.log.clone().unwrap_or_default(),
                    source,
                };
                let stderr = file.try_clone().map_err(log_error)?;
                (Stdio::from(file), Stdio::from(stderr))
            }
            None => (Stdio::null(), Stdio::null()),
        };
        self.command
            .stdin(Stdio::null())
            .stdout(stdout)
            .stderr(stderr)
            .spawn()
            .and_then(|mut child| child.wait())
            .map_err(|source| spawn_error(&self.command, source))
    }

    /// Streams both outputs until they close, which a background process that
    /// inherited them can delay past the child's exit; `on_exit` hears the
    /// status as soon as the child exits.
    fn stream(
        &mut self,
        output: &Mutex<()>,
        on_exit: &dyn Fn(&ExitStatus),
    ) -> Result<ExitStatus, Error> {
        let sink = Sink {
            output,
            prefix: self.label.as_ref().map(|label| format!("[{label}] ")),
            log: self.create_log()?.map(Mutex::new),
        };

        let mut child = self
            .command
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .map_err(|source| spawn_error(&self.command, source))?;
        let stdout = child.stdout.take().expect("stdout is piped");
        let stderr = child.stderr.take().expect("stderr is piped");

        // The readers end at end of file, so waiting cannot block on a full pipe.
        let status = thread::scope(|scope| {
            scope.spawn(|| sink.pump(Stream::Stdout, stdout));
            scope.spawn(|| sink.pump(Stream::Stderr, stderr));
            let status = child.wait();
            if let Ok(status) = &status {
                on_exit(status);
            }
            status
        });
        status.map_err(|source| spawn_error(&self.command, source))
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
            ok: style::success(),
            failed: style::failure(),
            dim: style::dim(),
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
        log: Option<&Path>,
        result: &Result<ExitStatus, Error>,
        elapsed: Duration,
    ) {
        let message = match result {
            Ok(status) if status.success() => format!(
                "{} {line} {}",
                self.ok.apply_to("✓"),
                self.dim.apply_to(format!("{:.1}s", elapsed.as_secs_f64()))
            ),
            Ok(status) => {
                let log = log.map_or_else(String::new, |log| {
                    format!("  {}", self.dim.apply_to(log.display()))
                });
                format!(
                    "{} {line}  {}{log}",
                    self.failed.apply_to("✗"),
                    self.failed.apply_to(status),
                )
            }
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

/// After everything has finished, the failed commands: one line each, and in
/// progress mode the last lines of each log, since nothing was streamed.
fn report_failures(finished: &[Finished], progress: bool) {
    let failed = style::failure();
    for done in finished.iter().filter(|done| done.failed()) {
        match (&done.result, &done.log) {
            (Ok(status), Some(log)) if progress => {
                eprintln!();
                eprintln!("--- {} ({status}): {}", log.display(), done.line);
                for line in tail(log) {
                    eprintln!("{line}");
                }
            }
            (Ok(status), _) => {
                eprintln!("{}", failed.apply_to(format!("✗ {} ({status})", done.line)))
            }
            (Err(error), _) => {
                eprintln!("{}", failed.apply_to(format!("✗ {}: {error}", done.line)))
            }
        }
    }
}

/// Lines of a failed command's log repeated after a progress run.
const TAIL_LINES: usize = 10;
const TAIL_BYTES: u64 = 64 * 1024;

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

/// Creates `<logs>/<UTC timestamp>/`, adding `-2`, `-3`, ... when a run in the
/// same second already used the name.
fn create_run_dir(logs: &Path) -> Result<PathBuf, Error> {
    let log_error = |path: &Path| {
        let path = path.to_owned();
        move |source| Error::Log { path, source }
    };
    fs::create_dir_all(logs).map_err(log_error(logs))?;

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
