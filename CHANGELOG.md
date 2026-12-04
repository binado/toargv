# Changelog

All notable changes to this project will be documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/),
and this project adheres to [Semantic Versioning](https://semver.org/).

## [Unreleased]

vai 0.3.0 is a command runner only. The template expander that the unreleased
development versions carried moved to its own project,
[axes](https://github.com/binado/axes) (binary `axes`, library `axes-template`).

### Changed

- **Breaking:** vai reads its commands as JSON Lines, one JSON array of strings per line (the program, then its arguments), from standard input or from a file given as the optional `INPUT` argument (`-` is standard input), and runs them. Blank lines are skipped; `[]`, malformed JSON, a non-string element or a NUL byte is an error naming the line, and nothing runs. Pipe `axes --json` or any other producer of argv arrays, such as `jq -c`, into it
- **Breaking:** the configuration file, its `command`, `opts`, `args` and `style` keys, and the trailing arguments are gone; to generate commands from TOML or JSON, use axes

### Added

- `--jobs N` (`-j N`) runs up to N commands at once. The default, 1, runs them one at a time, in input order. Like GNU `parallel`, each command's output is held until it finishes and then written whole, so output of different commands never mixes ([#31](https://github.com/binado/vai/pull/31), [#57](https://github.com/binado/vai/pull/57))
- `--keep-going` runs every command after a failure and exits with the status of the first one that failed ([#30](https://github.com/binado/vai/pull/30))
- `--progress` (`-p`) shows running and finished commands instead of their output ([#44](https://github.com/binado/vai/pull/44))
- `--log-dir DIR` or `$VAI_LOG_DIR` also writes each command's output to its own file under `<DIR>/<UTC time>/`. Nothing is written to disk without them ([#34](https://github.com/binado/vai/pull/34), [#44](https://github.com/binado/vai/pull/44))
- Ctrl-C, SIGTERM or SIGHUP stops new commands, sends SIGTERM to each running command's process group and SIGKILL 5 seconds later, and exits with status 130. A second signal sends SIGKILL at once ([#46](https://github.com/binado/vai/pull/46))
- Errors, warnings, failures and `--help` are colored, honoring `NO_COLOR` and `CLICOLOR` ([#45](https://github.com/binado/vai/pull/45))
- The `vai-exec` library crate, which runs the commands. The `vai` package is now only the binary ([#53](https://github.com/binado/vai/pull/53))

### Removed

- **Breaking:** printing commands as shell lines; vai only runs. `--exec` and `--exec=PROGRAM` are gone, since running is the only mode ([#55](https://github.com/binado/vai/pull/55))
- **Breaking:** the `vai` library API, with no re-export. Command generation is in `axes-template`; execution is in `vai-exec` ([#53](https://github.com/binado/vai/pull/53))
- **Breaking:** `--format`

## [0.2.0](https://github.com/binado/vai/compare/v0.1.2...v0.2.0) - 2026-12-01

### Changed

- Rename the package and repository from `toargv` to `vai` ([#15](https://github.com/binado/vai/pull/15))
- Describe the whole command in the config file: the `command`, `opts`, `args`, and `style` keys replace templates, and `--exec` runs the configured command while `--exec=PROGRAM` runs another program ([#12](https://github.com/binado/vai/pull/12))
- Model command options with inline styles; a final spread followed by `args` now needs `style.separator`, and the library error and module surface changed ([#20](https://github.com/binado/vai/pull/20))

## [0.1.2](https://github.com/binado/vai/compare/v0.1.1...v0.1.2) - 2026-08-14

### Other

- bump toml to 1.0 ([#7](https://github.com/binado/vai/pull/7))

## [0.1.1](https://github.com/binado/vai/compare/v0.1.0...v0.1.1) - 2026-08-14

### Other

- bump shlex to 2.0 ([#5](https://github.com/binado/vai/pull/5))

### Changed

- Raise the MSRV from 1.85 to 1.88 so let-chains in `if` conditions compile.
- Drop template-argument indexes from missing-value and type-expansion error
  messages. The configuration path already identifies the placeholder.
- Replace grammar files, inline grammars, and layering with passthrough argv
  templates supporting interpolation, defaults, array spread, conditional
  options, and repeated option/value pairs.
- Replace trailing-command execution with `--exec PROGRAM -- TEMPLATE...`.
- Rename the pure `toargv-grammar` crate to `toargv-template`.

### Removed

- Remove `--json` output and `render_json`. Expanded argv is printed as shell
  syntax; programmatic callers use the library or `--exec`.
- Remove the bracket grammar, grammar codecs, `-f/--grammar-file`,
  `-g/--grammar`, join/count actions, and TextMate grammar.

## [0.1.0] - 2026-08-13

### Added

- Translate TOML and JSON configuration values into ordered argument vectors.
- Load and layer inline grammars from files and command-line arguments.
- Support named and positional `auto`, `value`, `repeat`, and `join` actions.
- Support named `flag` and `count` actions and required named values.
- Print shell-quoted or JSON output, validate inputs, dry-run commands, or
  execute commands directly.
- Publish the pure grammar model, codec, and emitter as `toargv-grammar`.

[Unreleased]: https://github.com/binado/vai/compare/v0.2.0...HEAD
[0.1.0]: https://github.com/binado/vai/releases/tag/v0.1.0
