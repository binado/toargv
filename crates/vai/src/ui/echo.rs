use std::io::{self, Write};

use crate::runner::{Event, Observer};
use crate::style;

/// Writes each command to standard error, in bold, just before it starts.
pub struct Echo;

impl Observer for Echo {
    fn event(&self, event: Event<'_>) {
        if let Event::Started { line, .. } = event {
            // Ignore a closed stderr: the echo is informational.
            let _ = writeln!(io::stderr().lock(), "{}", style::echo().apply_to(line));
        }
    }
}
