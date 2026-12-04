use std::collections::HashMap;
use std::io::{self, Write};
use std::sync::Mutex;

use crate::runner::{Event, Observer, Stream as Source};

/// Writes each output line to the matching stream of this process, prefixed
/// with its command's label when it has one.
///
/// The lock covers the writes, so lines of different commands never split each
/// other.
#[derive(Default)]
pub struct Stream {
    prefixes: Mutex<HashMap<usize, String>>,
}

impl Stream {
    pub fn new() -> Self {
        Self::default()
    }
}

impl Observer for Stream {
    fn event(&self, event: Event<'_>) {
        match event {
            Event::Started {
                id,
                label: Some(label),
                ..
            } => {
                lock(&self.prefixes).insert(id, format!("[{label}] "));
            }
            Event::Output { id, stream, line } => {
                let prefixes = lock(&self.prefixes);
                let prefix = prefixes.get(&id).map(String::as_str);
                // Write errors are ignored: the reader must keep draining the pipe.
                let _ = match stream {
                    Source::Stdout => emit(io::stdout().lock(), prefix, line),
                    Source::Stderr => emit(io::stderr().lock(), prefix, line),
                };
            }
            _ => {}
        }
    }
}

fn emit(mut out: impl Write, prefix: Option<&str>, line: &[u8]) -> io::Result<()> {
    if let Some(prefix) = prefix {
        out.write_all(prefix.as_bytes())?;
    }
    out.write_all(line)?;
    if !line.ends_with(b"\n") {
        out.write_all(b"\n")?;
    }
    out.flush()
}

fn lock<T>(mutex: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(|e| e.into_inner())
}
