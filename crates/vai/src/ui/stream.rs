use std::collections::HashMap;
use std::fs::File;
use std::io::{self, Seek, Write};
use std::sync::Mutex;

use vai_exec::{Event, Observer, Stream as Source};

/// Holds each command's output in temporary files until it finishes, then
/// writes it unchanged to the matching streams of this process: standard
/// output, then standard error.
///
/// The lock covers the writes, so the output of different commands never mixes.
/// A command whose temporary file cannot be created has its lines written at
/// once instead of held.
#[derive(Default)]
pub struct Stream {
    held: Mutex<HashMap<usize, Held>>,
}

#[derive(Default)]
struct Held {
    stdout: Option<File>,
    stderr: Option<File>,
}

impl Stream {
    pub fn new() -> Self {
        Self::default()
    }
}

impl Observer for Stream {
    fn event(&self, event: Event<'_>) {
        match event {
            Event::Output { id, stream, line } => {
                let mut held = lock(&self.held);
                let held = held.entry(id).or_default();
                // Write errors are ignored: the reader must keep draining the pipe.
                let _ = match stream {
                    Source::Stdout => hold(&mut held.stdout, io::stdout(), line),
                    Source::Stderr => hold(&mut held.stderr, io::stderr(), line),
                };
            }
            Event::Finished { id, .. } => {
                let mut held = lock(&self.held);
                if let Some(Held { stdout, stderr }) = held.remove(&id) {
                    let _ = release(stdout, io::stdout());
                    let _ = release(stderr, io::stderr());
                }
            }
            _ => {}
        }
    }
}

/// Appends the line to the stream's file, creating it on first use.
fn hold(file: &mut Option<File>, fallback: impl Write, line: &[u8]) -> io::Result<()> {
    if file.is_none() {
        match tempfile::tempfile() {
            Ok(created) => *file = Some(created),
            Err(_) => return emit(fallback, line),
        }
    }
    let file = file.as_mut().expect("the file was just created");
    emit(file, line)
}

/// Copies what the file holds to the stream.
fn release(file: Option<File>, mut out: impl Write) -> io::Result<()> {
    let Some(mut file) = file else {
        return Ok(());
    };
    file.rewind()?;
    io::copy(&mut file, &mut out)?;
    out.flush()
}

fn emit(mut out: impl Write, line: &[u8]) -> io::Result<()> {
    out.write_all(line)?;
    if !line.ends_with(b"\n") {
        out.write_all(b"\n")?;
    }
    out.flush()
}

fn lock<T>(mutex: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(|e| e.into_inner())
}
