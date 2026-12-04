use std::io::{self, Write};
use std::sync::Mutex;

use vai_exec::{Event, Observer, Stream as Source};

/// Writes each output line, unchanged, to the matching stream of this process.
///
/// The lock covers the writes, so lines of different commands never split each
/// other.
#[derive(Default)]
pub struct Stream {
    write: Mutex<()>,
}

impl Stream {
    pub fn new() -> Self {
        Self::default()
    }
}

impl Observer for Stream {
    fn event(&self, event: Event<'_>) {
        if let Event::Output { stream, line, .. } = event {
            let _guard = self.write.lock().unwrap_or_else(|e| e.into_inner());
            // Write errors are ignored: the reader must keep draining the pipe.
            let _ = match stream {
                Source::Stdout => emit(io::stdout().lock(), line),
                Source::Stderr => emit(io::stderr().lock(), line),
            };
        }
    }
}

fn emit(mut out: impl Write, line: &[u8]) -> io::Result<()> {
    out.write_all(line)?;
    if !line.ends_with(b"\n") {
        out.write_all(b"\n")?;
    }
    out.flush()
}
