use std::fs::File;
use std::io::{self, Read, Seek, SeekFrom};
use std::path::Path;

use crate::runner::Finished;
use crate::style;

/// After everything has finished, the failed commands: one line each, and in
/// progress mode the last lines of each log, since nothing was streamed.
pub fn report_failures(finished: &[Finished], progress: bool) {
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

/// Tells the user that a failure's output is gone, and how to keep it.
pub fn discarded_hint() {
    style::hint("output was discarded; rerun with --log-dir to see why");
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
