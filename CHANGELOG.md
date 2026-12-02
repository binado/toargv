# Changelog

All notable changes to this project will be documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/),
and this project adheres to [Semantic Versioning](https://semver.org/).

## [Unreleased]

### Added

- `%{k:pattern}` renders the object key or array index matched by the pattern's one wildcard segment, and `%{v:pattern}` selects the value like a bare `%{pattern}`
- `--exec` prints each command to standard error, in the same form as `-n`, before running it ([#30](https://github.com/binado/vai/pull/30))
- `--keep-going` runs every command after a failure and exits with the status of the first one that failed ([#30](https://github.com/binado/vai/pull/30))
- `--jobs N` (`-j N`) runs up to N commands at once. Each command's output goes to its own log under `<UTC time>/` in the log directory, a progress display shows running and finished commands, and Ctrl-C stops new commands and exits with status 130 ([#31](https://github.com/binado/vai/pull/31))

### Changed

- Placeholders whose patterns parse to the same segments share one axis even when written differently, so `%{a.*}` and `%{\a.*}` no longer need a strategy ([#39](https://github.com/binado/vai/issues/39))
- **Breaking:** a placeholder that starts with `k:` or `v:` selects by key or value instead of reading a literal key with that prefix; write `%{k\:name}` for the literal key
- **Breaking:** the `cli` and `exec` modules are no longer part of the library API; they are private to the `vai` binary
- **Breaking:** `--jobs` no longer writes `.vai/logs/` into the working directory, and no longer creates `.vai/.gitignore`. Logs go to `--log-dir`, else `$VAI_LOG_DIR`, else `vai/logs` under the user's state directory (the local data directory where there is no state directory)
- Replace the command document with a parameter file and an argv template. A `*` placeholder runs one command per match, and `-s loop|matrix` combines varying placeholders ([#26](https://github.com/binado/vai/issues/26))
- **Breaking:** placeholders are written `%{pattern}`. A pattern is dotted segments with `*`, `?`, `[abc]`, `{a,b}`, `\` escapes, and `**` for any depth. Bare braces are literal text and `{{`/`}}` no longer escape them; `%%{` is a literal `%{`
- **Breaking:** the `command`, `opts`, `args`, and `style` file format is gone, along with `--exec=PROGRAM` and the extra arguments after the file. Everything after `--` is the template
- `-s loop` pairs placeholders by the keys or indices their wildcard segments matched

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
