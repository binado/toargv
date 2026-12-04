# vai (binary)

The CLI that joins `vai-template` and `vai-exec`. All modules are private. It reads
at most one complete document; merging and overrides are out of scope.

## Modules

- **`cli`** — clap and `Mode`; `Cli::mode` resolves the flags. `Run` has private
  fields and only builds `vai_exec::Mode::Parallel`, so the CLI cannot ask for a
  sequential run. It does not walk paths. Its strategy enum maps onto
  `vai_template::Strategy`.
- **`job`** — `Expansion` → `Job` (the first word is the program; none is
  `MissingCommand`); it sets no label.
- **`execute`** — `-j`: builds the jobs, picks the observer, installs the `ctrlc`
  handler (first signal `terminate`; second `kill`, then exit 130 after a short grace
  so held output can be written; third exit at once), runs, and prints the failure
  report.
- **`ui`** — observers and reports: `Stream` (holds a command's output in temporary
  files until it finishes, then writes it whole), `Progress` (indicatif), and
  `report_failures`/`tail`.
- **`style`** — colors of messages on stderr and of `--help`. Every style goes through
  `console` with `for_stderr`, so `NO_COLOR` and non-terminals get plain text.
- **`error`** — the CLI `Error`: `Template`, `Exec`, `MissingCommand`.
- **`main`** — load once, parse once, expand once, then print or spawn. It contains no
  parsing rules.

`Expansion` → `Job` (`job::job`) has its own errors: `MissingCommand`, `Unquotable`.

## CLI surface

One flat command, no subcommands:

```text
vai [CONFIG] [--json | --check | -n | -j N [--keep-going] [--progress] [--log-dir DIR]] [-s loop|matrix] [-- TEMPLATE...]
```

`last = true` is the clap boundary. The first `--` ends vai's options; a later `--` is
an ordinary template word. Placeholders are not parsed by a clap value parser: value
parsers run per word, before the file is loaded and before the other words exist.
`-s` is expansion input, not a mode. An explicit `--log-dir` without `-j` is a usage
error; `VAI_LOG_DIR` is ignored there.

All modes load once and expand once, then use `Cli::mode`:

- default prints one shell-quoted line per command;
- `--json` prints the argv arrays as one JSON array, and conflicts with every other mode;
- `--check` expands and discards the result;
- `-j N` runs up to N commands at once through the worker pool, and `-j 1` is one
  worker, so the output has the same form for every N; it stops at the first failure,
  or with `--keep-going` runs every command. `--progress` only changes the
  presentation. There is no `--exec`: `-j` is what runs;
- `-n` prints what `-j` would spawn, and fails when a command has no program.

clap waives `requires` when the required flag conflicts with a present one, so any flag
that `requires = "jobs"` must also conflict with whatever conflicts with `--jobs`
(`--check`).

The CLI splits each expansion's words into a program and its arguments, so a wildcard
in the first word changes the program per command. An empty template is one expansion
with no words: print emits one blank line, `--check` succeeds, and `-j` and `-n` fail.

## Output modes

- **Printing** renders `Expansion::words` as shell syntax, including a blank line when
  the template is empty. Render every line before writing any, so a later unquotable
  argument leaves stdout empty.
- **`-j` runs the `Command` that `-n` prints** (`render_command`), so the two cannot
  drift apart. `job::job` renders the words with `render_shell` first, so a NUL value
  fails `-n` and `-j` before anything runs.
- **`-j` output** is grouped by the `Stream` observer. Each stream of each command is a
  `Slot`: empty, held in an unnamed `tempfile`, or direct. On `Finished` the held files
  are written, stdout then stderr, under the `output` lock, which is separate from the
  lock on the files so other commands keep appending. When a file cannot be created or
  written, vai warns once and the slot turns direct, after writing what it held. At the
  end one `✗ <line> (<status>)`, or `✗ <line>: <error>` when it could not run, per
  failed command goes to stderr.
- **Logs are opt-in**: only with `--log-dir` or `VAI_LOG_DIR` (both clap) does
  `Cli::mode` pass a directory. There is no default log directory.
- **Interrupts**: the first SIGINT, SIGTERM or SIGHUP calls `Cancel::terminate`, and
  `run` reports `Outcome::Interrupted` (exit 130). A second calls `Cancel::kill`: the
  pipes close, `Finished` writes the held output and `run` returns, with a thread that
  exits 130 after `FLUSH_GRACE` in case it does not. A third exits 130 at once.
- **`--progress`** is the other, exclusive presentation: an indicatif `MultiProgress`
  on stderr (plain `✓`/`✗` lines when hidden) and no command output. Output goes to
  the log files, or to null with a start-up warning when no log directory is set;
  failed logs get their tail repeated, and a hint follows when output was discarded.

## Testing

CLI tests spawn the real binary with `env!("CARGO_BIN_EXE_vai")` and tempfile configs,
covering argv boundaries, output, errors, exit statuses, and clap separation.
