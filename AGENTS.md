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
cargo test -p vai --test expand

# run the CLI without installing
cargo run -p vai -- params.toml -- echo '%{name}'
```

## Architecture

One crate, `crates/vai`, with a library and the CLI binary. The library modules are:

- **`pattern`** — `Pattern::parse`: splits on `/`, validates each segment and the
  whole pattern with `globset`, and records which segments capture. It stays free of
  `Value`, the filesystem, and clap, and keeps `globset` types out of its public API.
- **`source`** — `SourceName`, the validated name a placeholder uses to select a
  document. It stays free of `Value`.
- **`template`** — finding `%{...}` in words, resolving each body to a source's
  pattern or an inline list, and interning equal ones into slots. It receives the
  declared source names and stays free of `Value`, the filesystem, and clap.
- **`list`** (private) — `expand_braces` for `%{lit:...}` bodies.
- **`lookup`** — the patterns of one source against its `Value` in a single pre-order
  walk, returning matches with their captures. `Matcher` holds the patterns with one
  `GlobSet` built from them, so each path is tested once. It does not decide how
  axes combine.
- **`expand`** — slots, `Strategy`, and `Vec<Cmd>`. It stays free of clap and processes.
- **`load`** — one TOML or JSON source into an ordered `serde_json::Value`.
- **`command`** — `Cmd` and the conversion to `Command`.

The binary declares `cli`, `exec`, `pool`, `children` and `style` as private modules;
they are not part of the library API and use only its public items:

- **`pool`** — the worker pool: `run_pool` drains a queue on N scoped threads, and
  `Stop` is the shared two-level flag (`request`: start nothing new; `interrupt`:
  also end what runs). It is free of `Cmd`, `Error`, clap and indicatif.
- **`children`** — the registry of running children for `--jobs`. On unix each child
  leads its own process group (`process_group(0)`); the first SIGINT, SIGTERM or
  SIGHUP sends SIGTERM to every registered group, waits a fixed 5 s grace period,
  then SIGKILLs. A group stays registered until it is empty, since a grandchild can
  outlive its leader. A second signal SIGKILLs at once and exits 130. It signals
  groups with `nix::killpg`, so the crate has no `unsafe`. `run_sequential` does not
  use it: it inherits the terminal.
- **`exec`** — running a `Vec<Cmd>`: echo, spawn, wait, labels, streaming, logs, the
  progress view and `Outcome`. It no longer owns the worker pool or signal handling.
  It stays free of clap parsing; it receives the resolved `ExecOptions`.
- **`style`** — the colors of messages on stderr and of `--help`. Every style
  goes through `console` with `for_stderr`, so `NO_COLOR` and non-terminals get plain text.
- **`cli`** — clap and `Mode`. It does not walk paths. Its strategy enum maps onto
  `expand::Strategy`.
- **`main`** — load once, parse once, expand once, then print or spawn. It does not
  contain parsing rules.

Each source is one complete document. Files are data: the template selects values from
it and nothing is executed or interpreted. Merging and overrides are out of scope. It works with any generator through
standard input and process substitution; do not add behavior specific to one tool.

### The pipeline

```text
text ──▶ Value (per source)             load_config
words + names ─▶ Template               Template::parse
sources + Template + Strategy ─▶ Vec<Cmd> expand
Cmd ──▶ Command                         TryFrom
```

`main` checks the `-f` names (`DuplicateSource`, `StdinTwice`) and loads every source
before the template is parsed. Loading can also fail with `Read` and
`UnsupportedConfigFormat`. Each conversion has its own error:

| Stage | Conversion | Error |
|---|---|---|
| Syntax | text → `Value` (`load_config`) | `ParseConfig` |
| Template | words → `Template` (`Template::parse`; a body goes through `Pattern::parse`) | `TemplateError` |
| Lookup | each source's patterns against its `Value` (`find_all`) | `LookupError` |
| Combine | slots and `Strategy` → `Vec<Cmd>` (`expand`) | `ExpandError` |
| Process | `Cmd` → `Command` (`TryFrom`) | `MissingCommand` |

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

A body is an optional `name:` prefix, then a pattern or list, then an optional
modifier. The prefix ends at the first `:` outside escapes, `[...]` and `{...}`:
`lit` makes the rest an inline list; a declared name selects that source; any other
name is `UnknownSource` and a non-name is `InvalidSourceName` (`\:` is a literal
`:`). Without a prefix the pattern selects the only declared source, else
`MissingSource`. A list body is literal text with `{a,b}` groups expanded like shell
braces into one ordered list (`ListWildcard`, `ListCommaOutsideGroup`,
`ListTooLarge`, `KeyOnList`).

The modifier comes first: `Template::parse` splits at
the first `|` outside escapes, `[...]` and `{...}` (`find_top_level`) before
`Pattern::parse`; no modifier selects the match's value, and `|key` renders the one
key or index captured by its pattern. Any other modifier is `UnknownModifier`. A
`|key` pattern must have exactly one non-literal segment and no `**`, checked at parse
time (`KeyPatternWithoutWildcard`, `KeyPatternWithManyWildcards`,
`KeyPatternWithGlobStar`). `\|` is a literal `|`. Equal placeholders share one slot
whatever their selectors: the same pattern on the same source, or the same ordered
list. A slot keeps its first spelling for messages.

A pattern is a globset glob built with `literal_separator(true)` and
`backslash_escape(true)`; `.` is an ordinary character. `Pattern::parse` splits the
source on every `/`, so a `/` inside `[...]`, `{...}` or after `\` leaves a piece that
fails to compile on its own (`PatternErrorKind::Glob`, at that segment's offset).
Empty segments, a second `**`, and a trailing `**` are rejected. A segment is a
literal when it has no unescaped `*?[{`, `**` when it is exactly `**`, and a wildcard
otherwise. `tests/globset.rs` pins the globset behaviour these rules rely on.

`expand` builds one `Matcher` per referenced source, in template order, and walks
that source's document once; a source missing from its input is
`ExpandError::UnknownSource`. List slots become matches without captures. Building the `GlobSet` fails only when the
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
capture lists are equal, with row order from the first document axis; list axes have
no captures and pair by position, so a length difference is a `LoopMismatch`; any
other difference is one `LoopMismatch` too. With only list axes the first sets the
order. `Matrix` crosses the value lists in template order, last axis
varying fastest, and ignores captures. The product of the axis lengths is checked, and reserving the rows can
fail; both are `MatrixTooLarge`.

`Cmd` splits each argv into a program and its arguments, so a wildcard in the first
word changes the program per command. An empty template is one command with no
program: print emits one blank line, `--check` succeeds, and `--exec` and `-n` fail.

Lookup errors carry the source name, the placeholder as written, and a `Location` (`builds/gnu/target`,
`builds/0/target`) that formats lazily; the document root is an empty location.
Keep the fields of `Template`, `Pattern`, and `Cmd` private, and keep matches inside
the crate exhaustive. Public error types are `#[non_exhaustive]`.

### The CLI surface

One flat command, no subcommands (`cli.rs`):

```text
vai [-f [NAME=]PATH]... [--json | --check | --exec [-n] [--keep-going] [-j N [--progress] [--log-dir DIR]]] [-s loop|matrix] [-- TEMPLATE...]
```

`last = true` is the clap boundary. The first `--` ends vai's options. A later `--`
is an ordinary template word. Placeholders are not parsed by a clap value parser:
value parsers run per word, before the file is loaded and before the other words
exist. `-s` is expansion input, not a mode. `-f` is repeatable and parsed by
`parse_file` into a `FileArg`: `NAME=PATH` when the text before the first `=` is a
source name (`lit` is a usage error), else the whole argument is the path, named
`stdin` for `-` and `file` otherwise. Zero `-f` is allowed.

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

- **Execution never goes through a shell.** `Cmd` becomes a `Command` that takes
  each argument as one argument, and `exec` spawns it directly. Spaces and
  metacharacters remain inside their argv entries. Unix signal termination maps to
  `128 + signal`.
- **Parallel mode (`--jobs`) streams prefixed output.** `exec::run_parallel` runs
  workers in `std::thread::scope`. Each child has stdin closed and stdout/stderr
  piped; two reader threads per child write `[label] line` under one shared lock,
  stdout lines to stdout and stderr lines to stderr, so lines never split each
  other and the readers end at EOF. The label is `Cmd::label()`: the captures of
  the row's varying axes (each joined with `/`) or a list axis's value, axes joined with `,` without
  repeats; no varying axis means no label and no prefix. Logs are opt-in: only with
  `--log-dir` or `VAI_LOG_DIR` (both clap) does `main` pass a directory, and each
  command's raw, unprefixed lines are also teed to `<dir>/<UTC stamp>/<NNN>.log`.
  There is no default log directory. At the end one `✗ <line> (<status>)` per failed
  command goes to stderr. The `ctrlc` handler (with its `termination` feature), only installed in this mode,
  terminates the running process groups and yields `Outcome::Interrupted` (exit 130). Execution still never goes
  through a shell. `--progress` is the other, exclusive presentation: an indicatif
  `MultiProgress` on stderr (plain `✓`/`✗` lines when hidden) and no streaming, so
  the bars never share the screen with output. Output goes to the log files, or to
  null with a start-up warning when no log directory is set; failed logs get their
  tail repeated, and a hint follows when output was discarded.
- **Printing is deliberately shell syntax.** `render_shell` quotes each argument with
  `shlex::try_quote`. Use only the `try_*` API; deprecated plain quoting APIs have
  security issues. Per-argument quoting lets `Error::Unquotable` identify values
  containing NUL.

`--exec` runs the `Command` that `-n` prints (`render_command`), so the two cannot
drift apart. The `--exec` echo is that same rendered line, written to stderr in bold
(`console` disables styling when stderr is not a terminal or `NO_COLOR` is set).
`exec` builds and renders every command before spawning the first. Default printing renders `Cmd::argv`, including a blank line when the
template is empty. Render every line before writing any, so a later unquotable
argument leaves stdout empty.

## Testing conventions

Tests are integration tests under `tests/`, not `#[cfg(test)]` modules in `src/`.
Pure tests cover parsing, lookup, and expansion through public APIs and assert error
paths. CLI tests spawn the real binary with `env!("CARGO_BIN_EXE_vai")` and tempfile
configs, covering argv boundaries, output, errors, exit statuses, and clap separation.

## Documentation

`README.md` is the user-facing file format and CLI specification. Any placeholder,
strategy, argv-boundary, or execution behavior change requires a matching README update.
