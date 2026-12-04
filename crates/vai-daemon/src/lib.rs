//! The vai daemon: the jobs it knows about, the policy that decides which
//! queued jobs start, and where it keeps its files.
//!
//! [`schedule`] is a pure function over [`State`], so the policy is tested
//! without sockets, processes or an async runtime.
#![warn(missing_docs)]
#![forbid(unsafe_code)]

mod paths;
mod schedule;
mod state;
mod store;

pub use paths::{Paths, PathsError};
pub use schedule::{Start, schedule};
pub use state::{Cancellation, End, Job, State, StateError};
pub use store::{Scan, Store, StoreError};
