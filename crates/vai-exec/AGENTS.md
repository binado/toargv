# vai-exec

Running commands and reporting what happens, through
`run(jobs, &Options, &dyn Observer)`. Free of templates, `Value`, clap, indicatif and
console. It does no printing, signal handling or `process::exit`. The crate is
`#![forbid(unsafe_code)]`.

## API

- **`Job`**, **`Event`** (`Started`, `Output`, `Finished`), **`Observer`** (a blanket
  impl covers `Fn(Event) + Sync`), **`Options`** (`keep_going`, `Mode`).
- **`Mode`**: `Sequential`, or `Parallel { workers, capture, log_dir, cancel }`.
  `Sequential` inherits the terminal and never fires `Output`.
- **`Capture`**: `Lines` pipes output into `Output` events; `Log` writes to the log
  file or null.
- **`Report`**: `outcome`, `finished`, `run_dir`.
- **`Error`**: `Execute`, `Log`, `Unquotable`.

## Modules

- **`cancel`** — `Cancel` and the private `Registry` of running children and its
  interrupt flag, which never resets. On unix each child leads its own process group
  (`process_group(0)`). `terminate()` returns at once: it sends SIGTERM to every
  registered group, and after a 5 s grace period (only the test-only `VAI_GRACE_MS`
  changes it) SIGKILLs what is left; `kill()` SIGKILLs at once. A group stays
  registered until it is empty, since a grandchild can outlive its leader. Signals go
  through `nix::killpg`. It lives in `Mode::Parallel`. A failure without `keep_going`
  stops only its own run, through a flag local to that run, so a `Cancel` is reusable
  until it is cancelled.
- **`pool`** — `run_pool` drains a queue on N scoped threads while a `stopped`
  predicate is false.
- **`render`** — `render_shell` and `render_command`, quoting with `shlex::try_quote`.
  Use only the `try_*` API. Per-argument quoting lets `Error::Unquotable` identify
  values containing NUL.
- **`logs`** — the timestamped run directory (`jiff`) and log files.

## Behavior

- Execution never goes through a shell: each argument is one argument, spawned
  directly. Unix signal termination maps to `128 + signal`.
- In parallel mode each child has stdin closed and stdout/stderr piped; two reader
  threads per child emit `Output` events, and the readers end at EOF. A line over
  64 KiB arrives in pieces.
- With a `log_dir`, each command's raw lines are teed to `<dir>/<UTC stamp>/<n>.log`
  (`n` from 1, zero-padded to the width of the job count; the stamp gains `-2`, `-3`
  on a clash).
- `run` renders every command before spawning the first. `Command` hides a NUL byte
  from rendering, so callers render the words with `render_shell` first.

## Testing

Tests call `run` with a recording observer over `sh`.
