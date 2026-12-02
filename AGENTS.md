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

- **`pattern`** — the glob language of one pattern and `Pattern::parse`.
  It stays free of `Value`, the filesystem, and clap.
- **`template`** — finding `%{...}` in words and interning equal patterns into
  slots. It stays free of `Value`, the filesystem, and clap.
- **`lookup`** — one `Pattern` against one `Value`, returning matches with their
  captures. It does not decide how axes combine.
- **`expand`** — slots, `Strategy`, and `Vec<Cmd>`. It stays free of clap and processes.
- **`load`** — TOML or JSON into one ordered `serde_json::Value`.
- **`command`** — `Cmd` and the conversion to `Command`.

The binary declares `cli` and `exec` as private modules; they are not part of the
library API and use only its public items:

- **`exec`** — running a `Vec<Cmd>`: echo, spawn, wait, and `Outcome`. It stays
  free of clap parsing; it receives the resolved `ExecOptions`.
- **`cli`** — clap and `Mode`. It does not walk paths. Its strategy enum maps onto
  `expand::Strategy`.
- **`main`** — load once, parse once, expand once, then print or spawn. It does not
  contain parsing rules.

vai reads one complete document. The file is data: the template selects values from
it and nothing is executed or interpreted. Merging and overrides are out of scope. It works with any generator through
standard input and `--format`; do not add behavior specific to one tool.

### The pipeline

```text
text ──▶ Value                          load_config
words ─▶ Template                       Template::parse
Value + Template + Strategy ─▶ Vec<Cmd> expand
Cmd ──▶ Command                         TryFrom
```

`load_config` runs before the template is parsed. Loading can also fail with `Read`,
`UnsupportedConfigFormat`, and `MissingFormat`. Each conversion has its own error:

| Stage | Conversion | Error |
|---|---|---|
| Syntax | text → `Value` (`load_config`) | `ParseConfig` |
| Template | words → `Template` (`Template::parse`; a body goes through `Pattern::parse`) | `TemplateError` |
| Lookup | one `Pattern` against one `Value` | `LookupError` |
| Combine | slots and `Strategy` → `Vec<Cmd>` (`expand`) | `ExpandError` |
| Process | `Cmd` → `Command` (`TryFrom`) | `MissingCommand` |

Everything downstream of loading operates on `serde_json::Value`, including TOML
input: `load.rs` converts TOML into JSON values (datetimes become strings,
non-finite floats are errors). Format comes from `--format`, else the
case-sensitive `.toml`/`.json` extension. Standard input (`-`) and extensionless
paths require `--format`.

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

A body is an optional selector followed by a pattern. `Template::parse` strips a
leading `k:` or `v:` before `Pattern::parse`; `v:` and no prefix select the match's
value, and `k:` renders the one key or index captured by its pattern. A `k:` pattern
must have exactly one non-literal segment that is not `**`, checked at parse time
(`KeyPatternWithoutWildcard`, `KeyPatternWithManyWildcards`, `KeyPatternWithGlobStar`).
`\:` escapes the prefix. Equal patterns share one slot whatever their selectors.

A pattern is segments separated by unescaped `.`. A segment is literal text, `*`, `?`,
a `[abc]`/`[a-z]`/`[!a]` class, `{x,y}` alternation of piece sequences, and `\c`
escapes. A segment that is exactly `**` spans zero or more levels; it is never
trailing and never adjacent to another `**`. An unescaped `.` inside an alternation
is a parse error, so alternatives stay within one segment.

Only a segment that is exactly `*` or `**` applies to an array, and it matches
elements by index. Every other segment, including a numeric literal, applies only to
objects. A literal-only segment is a direct `get`; other segments walk children in
file order. A match must end on a string, number, or bool; null or a container is an
error. Before the first `**` a missing key, a wrong container, or an empty collection
is an immediate error. After it these are non-matches, and a pattern that matched
nothing reports the deepest failure as `NoMatch`. Matches are deduplicated by node, so
overlapping `**` placements never repeat a value.

Each match carries captures, one per non-literal segment: the key or index it
matched, or for `**` the list of segments it spanned. A single match is a constant,
not a varying axis. Equal patterns are interned into one slot; equality is over parsed segments, not source text (`a` and `\a` are equal, `{x,y}` and `{y,x}` are not). So the same pattern
used twice is one axis; two different patterns are two axes even when their keys
coincide.

Zero or one varying axis needs no strategy: one axis produces one command per
match, and loop and matrix agree. Passing a strategy in that case does not change
the result. Two or more varying axes require `Strategy`. `Loop` pairs axes whose
capture lists are equal, with row order from the first axis; any difference,
including an object axis against an array axis, is one `LoopMismatch`. `Matrix`
crosses the value lists in template order, last axis varying fastest, and ignores
captures. The product of the axis lengths is checked, and reserving the rows can
fail; both are `MatrixTooLarge`.

`Cmd` splits each argv into a program and its arguments, so a wildcard in the first
word changes the program per command. An empty template is one command with no
program: print emits one blank line, `--check` succeeds, and `--exec` and `-n` fail.

Lookup errors carry the pattern and a `Location` (`builds.gnu.target`,
`builds[0].target`) that formats lazily; the document root is an empty location.
Keep the fields of `Template`, `Pattern`, and `Cmd` private, and keep matches inside
the crate exhaustive. Public error types are `#[non_exhaustive]`.

### The CLI surface

One flat command, no subcommands (`cli.rs`):

```text
vai <CONFIG> [--format toml|json] [--check | --exec [-n] [--keep-going] [-j N [--log-dir DIR]]] [-s loop|matrix] [-- TEMPLATE...]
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

- **Execution never goes through a shell.** `Cmd` becomes a `Command` that takes
  each argument as one argument, and `exec` spawns it directly. Spaces and
  metacharacters remain inside their argv entries. Unix signal termination maps to
  `128 + signal`.
- **Parallel mode (`--jobs`) captures output to files.** `exec::run_parallel` runs
  workers in `std::thread::scope`, each child with stdin closed and stdout/stderr on
  one log file under `<log dir>/<UTC stamp>/`, so there are no pipes to drain. The
  log directory is `--log-dir`, else `VAI_LOG_DIR` (both clap), else
  `exec::default_log_dir` (`dirs::state_dir`, then `dirs::data_local_dir`;
  `Error::NoLogDir` when neither exists). `main` resolves it and passes it to
  `run_parallel`. The live view is an indicatif `MultiProgress` on stderr; when it
  is hidden (no terminal) a plain line is printed per finished command. A `ctrlc` handler, only
  installed in this mode, stops new commands and yields `Outcome::Interrupted`
  (exit 130). Execution still never goes through a shell.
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
