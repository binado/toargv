# Changelog

All notable changes to this project will be documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/),
and this project adheres to [Semantic Versioning](https://semver.org/).

## [Unreleased]

### Added

- The `vai-template` and `vai-exec` library crates. The `vai` package is now only the binary; use `vai-template` for loading and expansion and `vai-exec` for running commands ([#53](https://github.com/binado/vai/pull/53))
- `--jobs N` (`-j N`) runs up to N commands at once, and `-j 1` runs them one at a time, in order. Like GNU `parallel`, each command's output is held until it finishes and then written whole, so output of different commands never mixes ([#31](https://github.com/binado/vai/pull/31), [#57](https://github.com/binado/vai/pull/57))
- `--keep-going` runs every command after a failure and exits with the status of the first one that failed ([#30](https://github.com/binado/vai/pull/30))
- `--progress` (`-p`) shows running and finished commands instead of their output ([#44](https://github.com/binado/vai/pull/44))
- `--log-dir DIR` or `$VAI_LOG_DIR` also writes each command's output to its own file under `<DIR>/<UTC time>/`. Nothing is written to disk without them ([#34](https://github.com/binado/vai/pull/34), [#44](https://github.com/binado/vai/pull/44))
- Ctrl-C, SIGTERM or SIGHUP stops new commands, sends SIGTERM to each running command's process group and SIGKILL 5 seconds later, and exits with status 130. A second signal sends SIGKILL at once ([#46](https://github.com/binado/vai/pull/46))
- `-n` prints the commands `-j` would run ([#55](https://github.com/binado/vai/pull/55))
- `--json` prints the commands as a JSON array of argv arrays ([#36](https://github.com/binado/vai/pull/36))
- Inline lists: `%{a,b,c}` expands like a shell brace group, one command per value ([#50](https://github.com/binado/vai/pull/50))
- `%{file:pattern|key}` renders the object key or array index matched by the pattern's one wildcard segment ([#37](https://github.com/binado/vai/pull/37), [#49](https://github.com/binado/vai/pull/49))
- When a pattern matches an array or object, the error says what it found and suggests a pattern that selects its elements ([#43](https://github.com/binado/vai/pull/43))
- Errors, warnings, failures and `--help` are colored, honoring `NO_COLOR` and `CLICOLOR` ([#45](https://github.com/binado/vai/pull/45))

### Changed

- **Breaking:** replace the command document with an optional parameter file and an argv template. Everything after `--` is the template, and a placeholder that matches several values runs one command per match ([#27](https://github.com/binado/vai/pull/27), [#50](https://github.com/binado/vai/pull/50))
- **Breaking:** placeholders are written `%{file:pattern}`. A pattern is `/`-separated segments matched by globset, with `*`, `?`, `[abc]`, `{a,b}`, `\` escapes and `**` for any depth; `.` is an ordinary key character. Bare braces are literal text, and `%%{` is a literal `%{` ([#41](https://github.com/binado/vai/pull/41), [#50](https://github.com/binado/vai/pull/50))
- **Breaking:** two or more varying placeholders need `-s loop` or `-s matrix`. `loop` pairs them by the keys or indices their wildcard segments matched; `matrix` crosses them ([#27](https://github.com/binado/vai/pull/27), [#37](https://github.com/binado/vai/pull/37))
- **Breaking:** the file format is read from a `.toml` or `.json` extension, else from the content, so standard input and process substitution work ([#48](https://github.com/binado/vai/pull/48))
- Placeholders whose patterns compile to the same glob share one axis even when written differently ([#40](https://github.com/binado/vai/pull/40))
- A value that cannot be written as shell syntax, such as one containing a NUL byte, is an error before anything is printed or run ([#53](https://github.com/binado/vai/pull/53))

### Removed

- **Breaking:** the `command`, `opts`, `args` and `style` file keys, and the extra arguments after the file ([#27](https://github.com/binado/vai/pull/27))
- **Breaking:** `--exec` and `--exec=PROGRAM`; `-j` runs the commands ([#55](https://github.com/binado/vai/pull/55))
- **Breaking:** `--format`; the format is inferred ([#48](https://github.com/binado/vai/pull/48))
- **Breaking:** the `vai` library API; it moved to `vai-template` with no re-export ([#53](https://github.com/binado/vai/pull/53))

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
