//! The vocabulary shared by the vai daemon and its clients: job ids and
//! states, how a job names its threads, the handshake, and the requests sent
//! over the socket as JSON Lines.
//!
//! It does no I/O and has no async runtime, so every client can use it.
#![warn(missing_docs)]
#![forbid(unsafe_code)]

mod argv;
mod error;
mod handshake;
mod job;
mod request;
mod target;
mod threads;

pub use argv::Argv;
pub use error::ParseError;
pub use handshake::{Handshake, PROTOCOL_VERSION, VersionMismatch};
pub use job::{JobId, JobState};
pub use request::{Cancel, Request, Status, Submit, Wait};
pub use target::{SweepJob, SweepName, Target};
pub use threads::Threads;
