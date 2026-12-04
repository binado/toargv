//! How `--exec` looks: echoed commands, prefixed output, spinners and the
//! failure report. Everything here listens to the runner's events or reads its
//! report; none of it decides what runs.

mod echo;
mod progress;
mod report;
mod stream;

pub use echo::Echo;
pub use progress::Progress;
pub use report::{discarded_hint, report_failures};
pub use stream::Stream;
