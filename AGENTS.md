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
cargo test -p vai --test cli prints_the_full_command
cargo test -p vai --test spec

# run the CLI without installing
cargo run -p vai -- config.toml
```

## Architecture

One crate, `crates/vai`, with a library and the CLI binary:

- **`src/spec/`** (`vai::spec`) — the command specification model, its
  validation, and its expansion into arguments. It does no I/O: keep it free of the
  filesystem, process, and clap types.
- **The rest of the library** — config loading and format detection (`load.rs`),
  building the process (`command.rs`), shell rendering, and the CLI types (`cli.rs`).
- **`main.rs`** — spawns the process and maps its exit status.

vai reads one complete document. Merging, overrides, and interpolation are out of
scope. It works with any generator through standard input and `--format`; do not add
behavior specific to one tool.

### The pipeline

```text
text ─▶ Value ─▶ CmdConfig ─(+ program, EXTRA)─▶ Cmd ─▶ std::process::Command
```

Each conversion has its own error, and a value of each type has passed the checks
of the stages before it:

| Stage | Conversion | Error |
|---|---|---|
| Syntax | text → `Value` (`load_config`) | `ParseConfig` |
| Schema | `Value` → `CmdConfig` (`CmdConfig::from_value`) | `SchemaError` |
| Expansion | `CmdConfig` + EXTRA → `Expansion` (`CmdConfig::expand`) | `SemanticError` |
| Invocation | `Invocation` → `Cmd` (`TryFrom`) | `Error::Semantic`, `CommandConflict` |
| Process | `Cmd` → `Command` (`TryFrom`) | `MissingCommand` |

`CmdConfig` is the file as written; `Cmd` is a complete command, an optional program
and its arguments. An `Invocation` is a `CmdConfig` with what the command line adds:
EXTRA and the program from `--exec=PROGRAM`.

Put a check in the schema stage if it concerns only the shape of the document:
types, required keys, and unknown keys. Checks on what a value means belong in
`expand`. The whole schema is checked before any semantic rule. Checks on what the
command line adds, such as program conflicts, belong in the `Invocation` conversion.

Everything downstream of loading operates on `serde_json::Value`, including TOML
input: `load.rs` converts TOML into JSON values (datetimes become strings,
non-finite floats are errors). Format comes from `--format`, else the
case-sensitive `.toml`/`.json` extension. Standard input (`-`) and extensionless
paths require `--format`.

Options are emitted in file order. The crate therefore enables `preserve_order` on
`serde_json` and `toml`. Tests use non-alphabetical keys to catch its loss.

### The command model

`CmdConfig::from_value` reads the document without interpreting it. `expand` then
validates the whole document and expands every option, so a successful `Expansion`
is complete. Nothing is cached between calls, since EXTRA can change the result.

- `spec/config.rs`: the schema, `CmdConfig`. Structure only. `Table` requires a
  table for the root and `style`, because derived structs also accept arrays.
  `#[serde(untagged, expecting = "...")]` is used only for leaf enums (`Scalar`)
  that have no nested containers; container enums (`Opt`, `Leaf`) use
  hand-written visitors so nested errors and `serde_path_to_error` paths are
  preserved without exposing serde internals.
- `spec/expansion.rs`: `expand`, in order: `command`, file style, options in file
  order, `args`, the spread rules, then the output.
- `spec/expand.rs`: validation of one option and its expansion into a group of
  arguments. An option that emits nothing is validated all the same.
- `spec/style.rs`: style types, their validation, and the `Flag` validator shared by
  derived and overridden flags.
- `spec/error.rs`: the schema and semantic errors.
- `spec/path.rs`: configuration paths for errors.
- `command.rs`: `Invocation`, `Cmd`, and the conversion to `Command`.

Output order is `command`, `opts`, EXTRA, optional `--`, `args`. Unknown keys are
errors at every fixed-schema level. Null means unset for top-level keys, style
keys, and style overrides. An option or `value` that is null emits nothing. A styled
option must have a `value` key, and arrays cannot contain null.

Errors are structured and carry the configuration path (`opts.versions[1]`).
Preserve those diagnostics when adding keys.

**Adding a style key means touching these places:** `spec/style.rs`,
`spec/config.rs` (a per-option override is a field of `Styled`), `spec/expand.rs`,
the integration tests, and the README tables. A file-wide value that needs
validation is also checked in `spec/expansion.rs`. Keep model fields private and
matches exhaustive.

### The CLI surface

One flat command, no subcommands (`cli.rs`):

```text
vai <CONFIG> [--format toml|json] [--check | --exec[=PROGRAM] [-n]] [-- EXTRA...]
```

`--` separates EXTRA, which is passed through unchanged; clap must not consume flags
after it. `--exec` takes its program only with `=`, so a bare `--exec` cannot consume
CONFIG.

All modes load once and build one `Cmd`, then use `Cli::mode`:

- default prints the full command, or only the arguments without `command`;
- `--check` expands silently;
- `--exec` spawns the file's `command`, which must be set;
- `--exec=PROGRAM` spawns the program, and conflicts with `command`;
- `-n` prints what `--exec` would spawn, and fails when it has nothing to spawn.

Do not re-read raw CLI booleans in `main.rs`; resolve combinations in `Cli::mode`.
clap waives `requires` when the required flag conflicts with a present one, so any
flag conflicting with `--exec` must also conflict with `--dry-run`.

### Output modes and the shell

- **Execution never goes through a shell.** `Cmd` becomes a `Command` that takes
  each argument as one argument, and `main.rs` spawns it directly. Spaces and
  metacharacters remain inside their argv entries. Unix signal termination maps to
  `128 + signal`.
- **Printing is deliberately shell syntax.** `render_shell` quotes each argument with
  `shlex::try_quote`. Use only the `try_*` API; deprecated plain quoting APIs have
  security issues. Per-argument quoting lets `Error::Unquotable` identify values
  containing NUL.

`--exec` runs the `Command` that `-n` prints (`render_command`), so the two cannot
drift apart. Default printing may have no program to build one for, so it renders
`Cmd::argv`.

## Testing conventions

Tests are integration tests under `tests/`, not `#[cfg(test)]` modules in `src/`.
Pure tests cover validation and expansion through public APIs and assert error paths.
CLI tests spawn the real binary with `env!(\"CARGO_BIN_EXE_vai\")` and tempfile configs, covering
argv boundaries, output, errors, exit statuses, and clap separation.

## Documentation

`README.md` is the user-facing file format and CLI specification. Any schema, style,
type, argv-boundary, or execution behavior change requires a matching README update.
