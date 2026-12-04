# Agent guidelines

This file provides guidance to AI agents when working with code in this repository.

## Conventions

- Commit messages with conventional commits format
- Code comments should not enforce invariants. Those should be enforced by the code design.

## Commands

```sh
mise run ci # format-check + lint + test + build + doc

cargo build --workspace
cargo test --workspace
cargo fmt --all
cargo clippy --workspace --all-targets -- -D warnings

# single test / single file
cargo test -p vai --test cli prints_one_line_per_command
cargo test -p vai-template --test expand
cargo test -p vai-template --no-default-features

# run the CLI without installing
cargo run -p vai -- params.toml -- echo '%{file:name}'
```

## Architecture

Three crates under `crates/`. Neither library knows the other; only the binary
joins them:

```text
vai (bin) ──▶ vai-template   Value + Template + Strategy ─▶ Vec<Expansion>
          └─▶ vai-exec       Vec<Job> + Options + Observer ─▶ Report
```

Invariants: `vai-template` is free of `Command`, argv, processes and clap.
`vai-exec` is free of templates, `Value`, clap, indicatif and console. Check with
`cargo tree -p vai-template` and `cargo tree -p vai-exec`. All three share
`version.workspace` and release together.

### `vai-template`

Loading, templates, matching and expansion. A default-on `load` feature (which
enables `toml`) gates `load_config`; the rest builds without it. Modules:

- **`pattern`** — `Pattern::parse`: splits on `/`, validates each segment and the
  whole pattern with `globset`, and records which segments capture. It stays free of
  `Value`, the filesystem, and clap, and keeps `globset` types out of its public API.
- **`template`** — finding `%{...}` in words, resolving each body to a `file:`
  pattern or an inline list, and interning equal ones into slots. It stays free of
  `Value`, the filesystem, and clap.
- **`list`** (private) — `expand_braces` for inline list bodies.
- **`lookup`** — every slot's `Pattern` against one `Value` in a single pre-order
  walk, returning matches with their captures. `Matcher` holds the patterns with one
  `GlobSet` built from them, so each path is tested once. It does not decide how
  axes combine.
- **`expand`** — `Expander` (a builder over a `Template` with an optional `source` and
  `strategy`), slots, `Strategy`, and `Vec<Expansion>`.
- **`expansion`** — `Expansion`: the expanded `words()` and `varying()`, one entry per
  varying placeholder in template order (a `file:` axis lists what each wildcard
  captured, a list axis its value). Turning that into a label is the caller's job.
- **`load`** — the optional TOML or JSON file into one ordered `serde_json::Value`.

### `vai-exec`

Running commands and reporting what happens, through `run(jobs, &Options, &dyn Observer)`:

- **`Job`**, **`Event`** (`Started`, `Output`, `Finished`), **`Observer`** (a blanket
  impl covers `Fn(Event) + Sync`), **`Options`** (`keep_going`, `Mode`),
  **`Mode`** (`Sequential`, `Parallel { workers, capture, log_dir, cancel }`), **`Capture`**
  (`Lines` pipes output into `Output` events; `Log` writes to the log file or null),
  and **`Report`** (`outcome`, `finished`, `run_dir`). `Output` never fires in
  `Sequential`. It does no printing, signal handling or `process::exit`.
- **`cancel`** — `Cancel` and the private `Registry` of running children and its
  interrupt flag, which never resets. On unix each child leads its own process group
  (`process_group(0)`). `terminate()` returns at once: it sends SIGTERM to every
  registered group, and after a 5 s grace period (only the test-only `VAI_GRACE_MS`
  changes it) SIGKILLs what is left; `kill()` SIGKILLs at once. A group stays
  registered until it is empty, since a grandchild can outlive its leader. It signals
  groups with `nix::killpg`; the crate is `#![forbid(unsafe_code)]`. It lives in
  `Mode::Parallel`: `Sequential` inherits the terminal. A failure without
  `keep_going` stops only its own run, through a flag local to that run, so a
  `Cancel` is reusable until it is cancelled.
- **`pool`** — `run_pool` drains a queue on N scoped threads while a `stopped`
  predicate is false.
- **`render`** — `render_shell` and `render_command`, quoting with `shlex::try_quote`.
- **`logs`** — the timestamped run directory (`jiff`) and log files.
- **`Error`** — `Execute`, `Log`, `Unquotable`.

### `vai` (binary only)

Modules, all private:

- **`cli`** — clap and `Mode`; `Cli::mode` maps flags to `vai_exec::Options`. It does
  not walk paths. Its strategy enum maps onto `vai_template::Strategy`.
- **`job`** — `Expansion` → `Job` (the first word is the program; none is
  `MissingCommand`) and the label function (`varying` entries joined with `/`, axes
  joined with `,` without repeats).
- **`execute`** — `--exec`: builds the jobs, picks the observer, installs the `ctrlc`
  handler (first signal `terminate`, second `kill` and exit 130), runs, and prints the
  failure report. Only parallel runs get the handler.
- **`ui`** — observers and reports: `Echo` (bold line on stderr, sequential only),
  `Stream` (`[label] ` prefixes under one lock), `Progress` (indicatif), and
  `report_failures`/`tail`.
- **`style`** — the colors of messages on stderr and of `--help`. Every style
  goes through `console` with `for_stderr`, so `NO_COLOR` and non-terminals get plain text.
- **`error`** — the CLI `Error`: `Template`, `Exec`, `MissingCommand`.
- **`main`** — load once, parse once, expand once, then print or spawn. It does not
  contain parsing rules.

vai reads at most one complete document. The file is data: the template selects values from
it and nothing is executed or interpreted. Merging and overrides are out of scope. It works with any generator through
standard input and process substitution; do not add behavior specific to one tool.

### The pipeline

```text
text ──▶ Value                          load_config
words ─▶ Template                       Template::parse
Template + Option<Value> + Option<Strategy> ─▶ Vec<Expansion> Expander::expand
Expansion ──▶ Job                       job::job (CLI)
```

`load_config` runs before the template is parsed. Loading can also fail with `Read` and
`UnsupportedConfigFormat`. Each conversion has its own error:

| Stage | Conversion | Error |
|---|---|---|
| Syntax | text → `Value` (`load_config`) | `ParseConfig` |
| Template | words → `Template` (`Template::parse`; a body goes through `Pattern::parse`) | `TemplateError` |
| Lookup | the template's patterns against one `Value` (`find_all`) | `LookupError` |
| Combine | slots and `Strategy` → `Vec<Expansion>` (`Expander::expand`) | `ExpandError` |
| Process | `Expansion` → `Job` (CLI) | `MissingCommand`, `Unquotable` |

Everything downstream of loading operates on `serde_json::Value`, including TOML
input: `load.rs` converts TOML into JSON values (datetimes become strings,
non-finite floats are errors). Format comes from the
case-sensitive `.toml`/`.json` extension; any other extension is
`UnsupportedConfigFormat`. Standard input (`-`) and extensionless paths are read by
content: `{` is JSON, `[` is JSON when it parses and TOML otherwise (on double failure
the error of the parser the text resembles), anything else is TOML.

Object keys are visited in file order. The crate therefore enables `preserve_order`
on `serde_json` and `toml`. Tests use non-alphabetical keys to catch its loss.

### The command model

A template word is one argument on every command. Expansion changes how many
commands exist, never how many arguments a command has. A placeholder opens at `%{`
and closes at the matching `}`: the scan counts braces so alternation nests, skips
`\x`, and skips `[...]` classes. `%%{` is a literal `%{`. A lone `{`, `}` or `%`
outside a placeholder is literal, and backslash is not special there. Parsing does not
look at the document. Parse errors carry the argument index and byte offset; an
unclosed placeholder reports the opener, and a bad pattern reports the offset inside
the body shifted to the word.

A body is a list or a `file:` pattern, optionally followed by a modifier. After the
modifier is split off, a `:` outside escapes, `[...]` and `{...}` ends a selector:
`file` makes the rest a pattern, and any other prefix is `UnknownSelector` (`\:` is a
literal `:`). Without a selector the body is an inline list, read like the inside of
a shell brace group (`list::expand_braces`): `,` separates values, groups nest and
multiply, `\` escapes. A list needs two or more values (`ListSingleValue`) and no
`*?[` (`ListWildcard`), since both usually mean a forgotten `file:`; `ListTooLarge`
and `KeyOnList` complete its errors.

The modifier comes first: `Template::parse` splits at
the first `|` outside escapes, `[...]` and `{...}` (`find_top_level`) before
`Pattern::parse`; no modifier selects the match's value, and `|key` renders the one
key or index captured by its pattern. Any other modifier is `UnknownModifier`. A
`|key` pattern must have exactly one non-literal segment and no `**`, checked at parse
time (`KeyPatternWithoutWildcard`, `KeyPatternWithManyWildcards`,
`KeyPatternWithGlobStar`). `\|` is a literal `|`. Equal placeholders share one slot
whatever their selectors: the same pattern, or the same ordered list. A slot keeps
its first spelling, `file:` included, for messages.

A pattern is a globset glob built with `literal_separator(true)` and
`backslash_escape(true)`; `.` is an ordinary character. `Pattern::parse` splits the
source on every `/`, so a `/` inside `[...]`, `{...}` or after `\` leaves a piece that
fails to compile on its own (`PatternErrorKind::Glob`, at that segment's offset).
Empty segments, a second `**`, and a trailing `**` are rejected. A segment is a
literal when it has no unescaped `*?[{`, `**` when it is exactly `**`, and a wildcard
otherwise. `tests/globset.rs` pins the globset behaviour these rules rely on.

`Expander::expand` turns list slots into matches without captures, then builds the `Matcher`
from the `file:` patterns; with patterns and no source it is `ExpandError::MissingSource`.
Building the `GlobSet` fails only when the
combined regex exceeds globset's size limit (patterns hundreds of kilobytes long);
that is `ExpandError::PatternsTooLarge`, whose message gives the pattern count, not
the patterns. Lookup visits every node below the root in file order. A node's path is its keys and
decimal array indices joined by `/`, so arrays are not special: `items/0` and
`[0-9]` match elements. A path that does not match is skipped; a pattern with no
matches is `NoMatch` at the root. A matched node must be a string, number, or bool
(`NotScalar`), and no key on its path may contain a path separator
(`SeparatorInKey`). Each node is visited once, so matches are in file order and never
repeat.

Each match carries captures, one per non-literal segment, taken by position from
the matched path, which is exact because a pattern has at most one `**`. A capture is
the list of path segments it spanned, so a zero-level `**` and an empty key differ;
`|key` renders its one segment. A single match is a constant, not a varying
axis. Equal patterns are interned into one slot. Equality compares the globs'
regexes, not source text: `a` and `\a` are equal, `{x,y}` and `{y,x}` are not. So
the same pattern used twice is one axis; two different patterns are two axes even
when their keys coincide.

Zero or one varying axis needs no strategy: one axis produces one command per
match, and loop and matrix agree. Passing a strategy in that case does not change
the result. Two or more varying axes require `Strategy`. `Loop` pairs axes whose
capture lists are equal, with row order from the first `file:` axis; list axes have
no captures and pair by position, so a length difference is a `LoopMismatch`, as is
any other difference. With only list axes the first sets the order. `Matrix` crosses the value lists in template order, last axis
varying fastest, and ignores captures. The product of the axis lengths is checked, and reserving the rows can
fail; both are `MatrixTooLarge`.

The CLI splits each expansion's words into a program and its arguments, so a wildcard
in the first word changes the program per command. An empty template is one expansion
with no words: print emits one blank line, `--check` succeeds, and `--exec` and `-n` fail.

Lookup errors carry the pattern and a `Location` (`builds/gnu/target`,
`builds/0/target`) that formats lazily; the document root is an empty location.
Keep the fields of `Template`, `Pattern`, and `Expansion` private, and keep matches inside
the crate exhaustive. Public error types are `#[non_exhaustive]`.

### The CLI surface

One flat command, no subcommands (`cli.rs`):

```text
vai [CONFIG] [--json | --check | --exec [-n] [--keep-going] [-j N [--progress] [--log-dir DIR]]] [-s loop|matrix] [-- TEMPLATE...]
```

`last = true` is the clap boundary. The first `--` ends vai's options. A later `--`
is an ordinary template word. Placeholders are not parsed by a clap value parser:
value parsers run per word, before the file is loaded and before the other words
exist. `-s` is expansion input, not a mode.

All modes load once and expand once, then use `Cli::mode`:

- default prints one shell-quoted line per command;
- `--check` expands and discards the result;
- `--exec` echoes each command to stderr, then spawns it, in order, and stops at the
  first nonzero status; with `--keep-going` it runs every command and exits with the
  first failure's status; with `--jobs N` it runs up to N at once (see below);
- `-n` prints what `--exec` would spawn, and fails when a command has no program.

Do not re-read raw CLI booleans in `main.rs`; resolve combinations in `Cli::mode`.
clap waives `requires` when the required flag conflicts with a present one, so any
flag conflicting with `--exec` must also conflict with `--dry-run`.

### Output modes and the shell

- **Execution never goes through a shell.** An `Expansion` becomes a `Command` that takes
  each argument as one argument, and `vai-exec` spawns it directly. Spaces and
  metacharacters remain inside their argv entries. Unix signal termination maps to
  `128 + signal`.
- **Parallel mode (`--jobs`) streams prefixed output.** `vai_exec::run` with `Mode::Parallel` runs
  workers in `std::thread::scope`. Each child has stdin closed and stdout/stderr
  piped; two reader threads per child emit `Output` events, which the CLI's `Stream` observer writes as `[label] line` under one shared lock,
  stdout lines to stdout and stderr lines to stderr, so lines never split each
  other (a line over 64 KiB arrives in pieces) and the readers end at EOF. The label is `job::label`: the captures of
  the row's varying axes (each joined with `/`) or a list axis's value, axes joined with `,` without
  repeats; no varying axis means no label and no prefix. Logs are opt-in: only with
  `--log-dir` or `VAI_LOG_DIR` (both clap) does `Cli::mode` pass a directory, and each
  command's raw, unprefixed lines are also teed to `<dir>/<UTC stamp>/<n>.log`
  (`n` from 1, zero-padded to the width of the job count; the stamp gains `-2`, `-3`
  on a clash). There is no default log directory. At the end one `✗ <line> (<status>)`,
  or `✗ <line>: <error>` when it could not run, per failed command goes to stderr. The `ctrlc` handler (with its `termination` feature) lives in the CLI and is only installed in this mode:
  the first signal calls `Cancel::terminate`, and `run` then reports `Outcome::Interrupted`
  (exit 130); a second calls `Cancel::kill` and exits 130 at once. Execution still never goes
  through a shell. `--progress` is the other, exclusive presentation: an indicatif
  `MultiProgress` on stderr (plain `✓`/`✗` lines when hidden) and no streaming, so
  the bars never share the screen with output. Output goes to the log files, or to
  null with a start-up warning when no log directory is set; failed logs get their
  tail repeated, and a hint follows when output was discarded.
- **Printing is deliberately shell syntax.** `render_shell` quotes each argument with
  `shlex::try_quote`. Use only the `try_*` API; deprecated plain quoting APIs have
  security issues. Per-argument quoting lets `vai_exec::Error::Unquotable` identify values
  containing NUL.

`--exec` runs the `Command` that `-n` prints (`render_command`), so the two cannot
drift apart. The `--exec` echo is that same rendered line, written to stderr in bold
(`console` disables styling when stderr is not a terminal or `NO_COLOR` is set).
`run` renders every command before spawning the first. `Command` hides a NUL byte
from rendering, so `job::job` renders the words with `render_shell` first: a NUL
value fails `-n` and `--exec` before anything runs. Default printing renders `Expansion::words`, including a blank line when the
template is empty. Render every line before writing any, so a later unquotable
argument leaves stdout empty.

## Testing conventions

Tests are integration tests under each crate's `tests/`, not `#[cfg(test)]` modules in `src/`.
`vai-template` tests cover parsing, lookup, expansion and loading through public APIs and
assert error paths; run them also with `--no-default-features`. `vai-exec` tests call `run`
with a recording observer over `sh`. CLI tests spawn the real binary with `env!("CARGO_BIN_EXE_vai")` and tempfile
configs, covering argv boundaries, output, errors, exit statuses, and clap separation.

## Documentation

`README.md` is the user-facing file format and CLI specification; `crates/vai-template/README.md` and `crates/vai-exec/README.md` are checked as doctests. Any placeholder,
strategy, argv-boundary, or execution behavior change requires a matching README update.
