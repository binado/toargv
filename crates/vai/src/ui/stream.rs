use std::collections::HashMap;
use std::io::{self, Write};
use std::sync::Mutex;

use vai_exec::{Event, Observer, Stream as Source};

/// Holds each command's output until it finishes, then writes it unchanged to
/// the matching streams of this process: standard output, then standard error.
///
/// The lock covers the writes, so the output of different commands never mixes.
#[derive(Default)]
pub struct Stream {
    held: Mutex<HashMap<usize, Held>>,
}

#[derive(Default)]
struct Held {
    stdout: Vec<u8>,
    stderr: Vec<u8>,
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
                let buffer = match stream {
                    Source::Stdout => &mut held.stdout,
                    Source::Stderr => &mut held.stderr,
                };
                buffer.extend_from_slice(line);
                if !line.ends_with(b"\n") {
                    buffer.push(b'\n');
                }
            }
            Event::Finished { id, .. } => {
                let mut held = lock(&self.held);
                if let Some(Held { stdout, stderr }) = held.remove(&id) {
                    // Write errors are ignored: nothing is left to drain.
                    let _ = emit(io::stdout().lock(), &stdout);
                    let _ = emit(io::stderr().lock(), &stderr);
                }
            }
            _ => {}
        }
    }
}

fn emit(mut out: impl Write, bytes: &[u8]) -> io::Result<()> {
    if bytes.is_empty() {
        return Ok(());
    }
    out.write_all(bytes)?;
    out.flush()
}

fn lock<T>(mutex: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(|e| e.into_inner())
}
