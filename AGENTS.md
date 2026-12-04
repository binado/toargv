# Agent guidelines

vai reads one TOML or JSON document and expands a command template against it:
`%{file:builds/*/target}` and inline lists like `%{a,b,c}` become one command per
match. It prints the commands as shell lines, or runs them (`-j`), sequentially
or in parallel. The file is data: nothing in it is executed or interpreted. It
works with any generator through standard input and process substitution; do not
add behavior specific to one tool. `README.md` is the user-facing specification.

Three crates under `crates/`, each with its own `AGENTS.md`. Neither library
knows the other; only the binary joins them:

```text
vai (bin) ──▶ vai-template   Value + Template + Strategy ─▶ Vec<Expansion>
          └─▶ vai-exec       Vec<Job> + Options + Observer ─▶ Report
```

`vai-template` is free of `Command`, argv, processes and clap. `vai-exec` is free
of templates, `Value`, clap, indicatif and console. Check with
`cargo tree -p vai-template` and `cargo tree -p vai-exec`. All three share
`version.workspace` and release together.

## Conventions

- Commit messages use conventional commits.
- Code comments should not enforce invariants. Those should be enforced by the code design.
- Keep the fields of public types private; public error types are `#[non_exhaustive]`.
- Execution never goes through a shell. Printing is deliberately shell syntax, quoted
  with the `shlex::try_*` API only (the plain quoting APIs are deprecated for security).
- Do not re-read raw CLI booleans in `main.rs`; resolve flag combinations in `Cli::mode`.

## Commands

```sh
mise run ci # format-check + lint + test + test-minimal + build + doc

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

## Testing

Tests are integration tests under each crate's `tests/`, not `#[cfg(test)]` modules
in `src/`. They go through public APIs and assert error paths. Per-crate details are
in each crate's `AGENTS.md`.

## Documentation

`README.md` is the user-facing file format and CLI specification;
`crates/vai-template/README.md` and `crates/vai-exec/README.md` are checked as
doctests. Any placeholder, strategy, argv-boundary, or execution behavior change
requires a matching README update.
