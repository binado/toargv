use std::collections::HashMap;
use std::path::PathBuf;
use std::process::ExitStatus;
use std::sync::Mutex;
use std::time::Duration;

use console::Style;
use indicatif::{MultiProgress, ProgressBar, ProgressStyle};

use crate::runner::{Error, Event, Observer};
use crate::style;

/// The live view on standard error: a spinner per running command, replaced
/// by a mark when it finishes. Without a terminal it prints one plain line
/// per finished command instead.
pub struct Progress {
    multi: MultiProgress,
    running: ProgressStyle,
    done: ProgressStyle,
    ok: Style,
    failed: Style,
    dim: Style,
    bars: Mutex<HashMap<usize, Bar>>,
}

struct Bar {
    bar: ProgressBar,
    line: String,
    log: Option<PathBuf>,
}

impl Progress {
    pub fn new() -> Self {
        Self {
            multi: MultiProgress::new(),
            running: ProgressStyle::with_template("{spinner:.cyan} {wide_msg} {elapsed:.dim}")
                .expect("valid template"),
            done: ProgressStyle::with_template("{wide_msg}").expect("valid template"),
            ok: style::success(),
            failed: style::failure(),
            dim: style::dim(),
            bars: Mutex::new(HashMap::new()),
        }
    }

    fn start(&self, id: usize, line: &str, log: Option<PathBuf>) {
        let bar = self
            .multi
            .add(ProgressBar::new_spinner().with_style(self.running.clone()));
        bar.set_message(line.to_owned());
        bar.enable_steady_tick(Duration::from_millis(100));
        let bar = Bar {
            bar,
            line: line.to_owned(),
            log,
        };
        self.bars
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .insert(id, bar);
    }

    fn finish(&self, id: usize, result: &Result<ExitStatus, Error>, elapsed: Duration) {
        let Some(Bar { bar, line, log }) = self
            .bars
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .remove(&id)
        else {
            return;
        };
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

impl Observer for Progress {
    fn event(&self, event: Event<'_>) {
        match event {
            Event::Started { id, line, log, .. } => self.start(id, line, log.map(Into::into)),
            Event::Finished {
                id,
                result,
                elapsed,
            } => self.finish(id, result, elapsed),
            _ => {}
        }
    }
}
