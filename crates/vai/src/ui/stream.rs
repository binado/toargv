use std::collections::HashMap;
use std::fs::File;
use std::io::{self, Read, Seek, Write};
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};

use crate::style;
use vai_exec::{Event, Observer, Stream as Source};

/// Holds each command's output in temporary files until it finishes, then
/// writes it to the matching streams of this process: standard output, then
/// standard error. Each piece of output is written as one line, so a missing
/// final newline is added.
///
/// `held` covers the files and `output` the writes to this process's streams,
/// so a command's output is written whole while other commands keep appending.
/// When a temporary file cannot be created or written, vai warns once and that
/// stream's output is written as it arrives, after what was already held.
#[derive(Default)]
pub struct Stream {
    held: Mutex<HashMap<usize, Held>>,
    output: Mutex<()>,
    warned: AtomicBool,
}

#[derive(Default)]
struct Held {
    stdout: Slot,
    stderr: Slot,
}

/// Where one stream of one command goes.
#[derive(Default)]
enum Slot {
    /// Nothing has arrived yet.
    #[default]
    Empty,
    /// Appended to a temporary file, whose first `len` bytes are complete lines.
    Holding { file: File, len: u64 },
    /// Written as it arrives, because holding it failed.
    Direct,
}

impl Stream {
    pub fn new() -> Self {
        Self::default()
    }

    fn append(&self, slot: &mut Slot, source: Source, line: &[u8]) {
        if let Slot::Empty = slot {
            match tempfile::tempfile() {
                Ok(file) => *slot = Slot::Holding { file, len: 0 },
                Err(error) => {
                    self.warn_once(error);
                    *slot = Slot::Direct;
                }
            }
        }
        if let Slot::Holding { file, len } = slot {
            match emit(&mut *file, line) {
                Ok(written) => {
                    *len += written;
                    return;
                }
                Err(error) => {
                    self.warn_once(error);
                    let _output = lock(&self.output);
                    // What was held goes out ahead of this line; a partial write
                    // past `len` is left out.
                    self.release(std::mem::replace(slot, Slot::Direct), source);
                    let _ = emit(standard(source), line);
                    return;
                }
            }
        }
        let _output = lock(&self.output);
        // A closed standard stream is not reported; the reader keeps draining.
        let _ = emit(standard(source), line);
    }

    /// Writes what the slot holds to its stream. The caller holds `output`.
    fn release(&self, slot: Slot, source: Source) {
        let Slot::Holding { mut file, len } = slot else {
            return;
        };
        let mut out = IgnoreErrors(standard(source));
        let copied = file
            .rewind()
            .and_then(|()| io::copy(&mut (&mut file).take(len), &mut out));
        if let Err(error) = copied {
            style::warning(format!(
                "could not read back held command output, some of it is missing: {error}"
            ));
        }
    }

    fn warn_once(&self, error: io::Error) {
        if !self.warned.swap(true, Ordering::Relaxed) {
            style::warning(format!(
                "cannot hold command output in a temporary file ({error}); \
                 writing it as it arrives, so the output of different commands may mix"
            ));
        }
    }
}

impl Observer for Stream {
    fn event(&self, event: Event<'_>) {
        match event {
            Event::Output { id, stream, line } => {
                let mut held = lock(&self.held);
                let held = held.entry(id).or_default();
                let slot = match stream {
                    Source::Stdout => &mut held.stdout,
                    Source::Stderr => &mut held.stderr,
                };
                self.append(slot, stream, line);
            }
            Event::Finished { id, .. } => {
                let Some(Held { stdout, stderr }) = lock(&self.held).remove(&id) else {
                    return;
                };
                let _output = lock(&self.output);
                self.release(stdout, Source::Stdout);
                self.release(stderr, Source::Stderr);
            }
            _ => {}
        }
    }
}

/// The stream of this process that matches a command's stream.
fn standard(source: Source) -> Box<dyn Write> {
    match source {
        Source::Stdout => Box::new(io::stdout().lock()),
        Source::Stderr => Box::new(io::stderr().lock()),
    }
}

/// Writes the line, ending it with a newline, and returns how many bytes that took.
fn emit(mut out: impl Write, line: &[u8]) -> io::Result<u64> {
    out.write_all(line)?;
    let mut written = line.len();
    if !line.ends_with(b"\n") {
        out.write_all(b"\n")?;
        written += 1;
    }
    out.flush()?;
    Ok(written as u64)
}

/// A standard stream whose write errors are dropped, so that copying held output
/// to it fails only when the held output cannot be read back. A closed stdout,
/// as in `vai -j4 ... | head`, is not an error.
struct IgnoreErrors<W>(W);

impl<W: Write> Write for IgnoreErrors<W> {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        let _ = self.0.write_all(buf);
        Ok(buf.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        let _ = self.0.flush();
        Ok(())
    }
}

fn lock<T>(mutex: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(|e| e.into_inner())
}
