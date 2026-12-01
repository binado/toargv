<coding_guidelines>
# CLAUDE.md

This file provides guidance to AI agents when working with code in this repository.

## Commands

```sh
cargo build --workspace
cargo test --workspace
cargo fmt --all
cargo clippy --workspace --all-targets -- -D warnings

# single test / single file
cargo test -p toargv --test cli prints_the_full_command
cargo test -p toargv-spec --test spec

# run the CLI without installing
cargo run -p toargv -- config.toml
```

Pre-commit hooks are managed by [prek](https://github.com/j178/prek) (`prek.toml`, not
`.pre-commit-config.yaml`): `prek run --all-files` runs the fmt and clippy hooks above.

Rust edition 2024 with an MSRV of Rust 1.88.

## Architecture

Two crates, split by whether they touch the outside world:

- **`crates/toargv-spec`** — pure library. No filesystem or process spawning. Owns
  the command specification model, its validation, and its expansion into argv.
- **`crates/toargv`** — CLI plus I/O: config loading, format detection, `Command`
  spawning, exit-code mapping, and shell rendering. Re-exports the spec library as
  `toargv::spec` so callers see one surface.

toargv reads one complete document. Merging, overrides, and interpolation are out of
scope. It works with any generator through standard input and `--format`; do not add
behavior specific to one tool.

### The pipeline

```text
config ──load_config──▶ Value ──Spec::from_value──▶ Spec ──arguments(extra)──▶ argv
```

Everything downstream of loading operates on `serde_json::Value`, including TOML
input: `load.rs` converts TOML into JSON values (datetimes become strings,
non-finite floats are errors). Format comes from `--format`, else the
case-sensitive `.toml`/`.json` extension. Standard input (`-`) and extensionless
paths require `--format`.

Options are emitted in file order. Both crates therefore enable `preserve_order` on
`serde_json`, and the CLI on `toml`. Tests use non-alphabetical keys to catch its loss.

### The spec model

`Spec::from_value` validates the whole document and resolves every option to its
arguments, so an invalid `Spec` cannot be constructed. Only the spread guard, which
depends on EXTRA, waits for `Spec::arguments`.

- `spec.rs`: top-level schema, `command`, `opts` keys, and `args`.
- `style.rs`: `style` schema, per-option resolution, and the `Flag` validator shared
  by derived and overridden flags.
- `expand.rs`: option values to arguments, output order, and the spread guard.
- `path.rs`: configuration paths for errors.

Output order is `command`, `opts`, EXTRA, optional `--`, `args`. Unknown keys are
errors at every fixed-schema level. Null means unset for top-level and style keys.
Style fields are deserialized one at a time so that errors carry the field's path.

Errors are structured and carry the configuration path (`opts.versions[1]`).
Preserve those diagnostics when adding keys.

**Adding a style key means touching four places:** `style.rs`, `expand.rs`, the
integration tests, and the README tables. Keep model fields private and matches
exhaustive.

### The CLI surface

One flat command, no subcommands (`cli.rs`):

```text
toargv <CONFIG> [--format toml|json] [--check | --exec[=PROGRAM] [-n]] [-- EXTRA...]
```

`--` separates EXTRA, which is passed through unchanged; clap must not consume flags
after it. `--exec` takes its program only with `=`, so a bare `--exec` cannot consume
CONFIG.

All modes load and expand once, then use `Cli::mode`:

- default prints the full command, or only the arguments without `command`;
- `--check` expands silently;
- `--exec` spawns the file's `command`, which must be set;
- `--exec=PROGRAM` spawns the program, and conflicts with `command`;
- `-n` prints what `--exec` would spawn, and fails when it has nothing to spawn.

Do not re-read raw CLI booleans in `main.rs`; resolve combinations in `Cli::mode`.
clap waives `requires` when the required flag conflicts with a present one, so any
flag conflicting with `--exec` must also conflict with `--dry-run`.

### Output modes and the shell

- **Execution never goes through a shell.** `execute.rs` appends expanded arguments
  and spawns the program directly. Spaces and metacharacters remain inside their argv
  entries. Unix signal termination maps to `128 + signal`.
- **Printing is deliberately shell syntax.** `render_shell` quotes each argument with
  `shlex::try_quote`. Use only the `try_*` API; deprecated plain quoting APIs have
  security issues. Per-argument quoting lets `Error::Unquotable` identify values
  containing NUL.

`full_argv` and `execute` must remain in step for dry-run output. `command_prefix`
supplies the prefix for both.

## Testing conventions

Tests are integration tests under `tests/`, not `#[cfg(test)]` modules in `src/`.
Pure tests cover validation and expansion through public APIs and assert error paths.
CLI tests spawn the real binary with `env!(\"CARGO_BIN_EXE_toargv\")` and tempfile configs, covering
argv boundaries, output, errors, exit statuses, and clap separation.

## Documentation

`README.md` is the user-facing file format and CLI specification. Any schema, style,
type, argv-boundary, or execution behavior change requires a matching README update.
</coding_guidelines>
