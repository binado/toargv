# vai (binary)

The CLI around `vai-exec`: it reads the command list, runs it, and shows what
happens. All modules are private.

## Modules

- **`cli`** — clap. `Cli` holds a `Command` subcommand. `RunArgs::input` resolves the
  positional (`None` or `-` is `Input::Stdin`), and `RunArgs::mode` resolves the flags
  into `Run` (private fields), which builds `vai_exec::Options`. It does not walk
  paths. `cli::planned` holds the daemon subcommands' arguments, parsed with
  `vai-proto`'s `FromStr` types (`Target`, `SweepName`, `Threads`) and the private
  `duration` parser; it carries `#![allow(dead_code)]` until the daemon reads them (not `expect`: whether
  the lint fires depends on the toolchain).
- **`input`** — `parse`: JSON Lines → `Vec<Command>`. Every line is parsed before any
  command is returned. Each line that is not blank (only ASCII whitespace) must be a
  JSON array of strings with at least one element; each argument is also checked with
  `render_shell`, since `Command` hides a NUL from rendering. `InputError` names the
  1-based line, counting blank lines, and the column for JSON errors.
- **`execute`** — takes the commands, returns at once when there are none, picks the observer, installs the `ctrlc` handler (first signal `terminate`;
  second `kill`, then exit 130 after a short grace so held output can be written;
  third exit at once), runs, and prints the failure report.
- **`ui`** — observers and reports: `Stream` (holds a command's output in temporary
  files until it finishes, then writes it whole), `Progress` (indicatif), and
  `report_failures`/`tail`.
- **`style`** — colors of messages on stderr and of `--help`. Every style goes through
  `console` with `for_stderr`, so `NO_COLOR` and non-terminals get plain text.
- **`error`** — the CLI `Error`: `ReadStdin`, `ReadFile`, `Input`, `Exec`,
  `NotImplemented`.
- **`main`** — dispatch on the subcommand. For `run`: read the whole input once,
  parse once, then run. Every other subcommand is `Error::NotImplemented` (exit 1).
  It contains no parsing rules.

## CLI surface

```text
vai run [INPUT] [-j N] [--keep-going] [--progress] [--log-dir DIR]
vai submit | resubmit | ps | show | logs | wait | cancel | daemon   # not implemented yet
```

A bare `vai` prints the subcommands and exits 2. `run` is the only working mode. `-j`
defaults to 1 (sequential, in input order). Every `run` flag combination is valid;
`--log-dir` and `VAI_LOG_DIR` (both clap) are the only way to get a log directory,
and there is no default one. `run` has no template, no printing mode and no
`--`-delimited trailing argv. The planned subcommands follow `DESIGN.md`'s CLI
section; their argument errors are usage errors (exit 2).

## Behavior

- **Input** is read to the end before anything runs, so a bad line anywhere runs
  nothing; parse errors exit 1, usage errors 2. Empty input runs nothing, creates no
  log directory and exits 0. The commands' stdin is closed (`vai-exec`), which also
  keeps them off vai's own input.
- **Output** is grouped by the `Stream` observer. Each stream of each command is a
  `Slot`: empty, held in an unnamed `tempfile`, or direct. On `Finished` the held files
  are written, stdout then stderr, under the `output` lock, which is separate from the
  lock on the files so other commands keep appending. When a file cannot be created or
  written, vai warns once and the slot turns direct, after writing what it held. At the
  end one `✗ <line> (<status>)`, or `✗ <line>: <error>` when it could not run, per
  failed command goes to stderr.
- **Interrupts**: the first SIGINT, SIGTERM or SIGHUP calls `Cancel::terminate`, and
  `run` reports `Outcome::Interrupted` (exit 130). A second calls `Cancel::kill`: the
  pipes close, `Finished` writes the held output and `run` returns, with a thread that
  exits 130 after `FLUSH_GRACE` in case it does not. A third exits 130 at once.
- **`--progress`** is the other, exclusive presentation: an indicatif `MultiProgress`
  on stderr (plain `✓`/`✗` lines when hidden) and no command output. Output goes to
  the log files, or to null with a start-up warning when no log directory is set;
  failed logs get their tail repeated, and a hint follows when output was discarded.

## Testing

CLI tests spawn the real binary with `env!("CARGO_BIN_EXE_vai")` and feed it JSON
Lines (built with `serde_json`) on stdin or from a tempfile, covering the input
contract and its errors, argv boundaries, output grouping, logs, exit statuses,
signals, and usage errors. `command()` prepends `run`; `bare()` runs `vai` with
exactly the given arguments, for the subcommand tests.
