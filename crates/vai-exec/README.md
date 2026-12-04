# vai-exec

Run commands on a pool of workers, and observe their output and exit statuses.

## Installation

```sh
cargo add vai-exec
```

## Usage

```rust
use std::num::NonZeroUsize;
use std::process::Command;
use vai_exec::{Cancel, Capture, Event, Options, run};

let commands = ["a", "b"].map(|name| {
    let mut command = Command::new("echo");
    command.arg(name);
    command
});
let options = Options {
    workers: NonZeroUsize::new(2).unwrap(),
    keep_going: false,
    capture: Capture::Lines,
    log_dir: None,
    cancel: Cancel::new(),
};

let report = run(commands.into(), &options, &|event: Event| {
    if let Event::Output { id, line, .. } = event {
        print!("{id}: {}", String::from_utf8_lossy(line));
    }
})?;
assert!(report.finished.iter().all(|done| !done.failed()));
# Ok::<(), vai_exec::Error>(())
```

## Features

- Up to N commands at once on a worker pool, in order with one worker
- Events for start, output lines and finish, delivered to an `Observer`
- Optional per-command log files under a timestamped run directory
- `keep_going` or stop at the first failure
- `Cancel` terminates process groups with SIGTERM, then SIGKILL after a grace period
- Commands are spawned directly, never through a shell; `render_shell` shows one as shell syntax

## Caveats

Process groups and signalling running commands are unix only; elsewhere `Cancel` only stops new commands from starting. The crate does not install signal handlers: call `Cancel` from yours.

## License

MIT, see [LICENSE](LICENSE).
