# vai

`vai` turns a TOML or JSON file into commands.

## Installation

```sh
cargo install vai
```

## Usage

Given `params.toml`:

```toml
[target]
wasm = "wasm32-unknown-unknown"
gnu = "x86_64-unknown-linux-gnu"

[profile]
wasm = "dev"
gnu = "release"
```

Print one command per target, or pair each target with the profile of the same name:

```console
$ vai params.toml -- cargo build --target '%{target.*}'
cargo build --target wasm32-unknown-unknown
cargo build --target x86_64-unknown-linux-gnu
$ vai params.toml -s loop -- cargo build --target '%{target.*}' --profile '%{profile.*}'
cargo build --target wasm32-unknown-unknown --profile dev
cargo build --target x86_64-unknown-linux-gnu --profile release
$ vai params.toml --exec -s loop -- cargo build --target '%{target.*}' --profile '%{profile.*}'
```

```text
vai <CONFIG> [--format toml|json] [--json | --check | --exec [-n] [--keep-going] [-j N [--log-dir DIR]]] [-s loop|matrix] [-- TEMPLATE...]
```

Run `vai --help` for the options.

Use `--json` for machine-readable output. Each inner array starts with the program and contains one string per argument. An empty template produces `[[]]`.

```console
$ vai params.toml --json -- cargo build --target '%{target.*}'
[["cargo","build","--target","wasm32-unknown-unknown"],["cargo","build","--target","x86_64-unknown-linux-gnu"]]
```

## Placeholders

`%{pattern}` and `%{v:pattern}` both select values. A pattern consists of dotted segments that match object keys and, for some segments, array elements.

| Segment | Matches |
|---|---|
| `name` | the key `name` |
| `*` | any key, or every element of an array |
| `?` | one character |
| `[abc]`, `[a-z]`, `[!abc]` | one character in, or not in, the set |
| `{gnu,musl}` | either alternative; alternatives nest and stay inside one segment |
| `**` | zero or more levels of the document; it must be followed by another segment |
| `\.` `\*` `\?` `\[` `\{` `\}` `\,` `\\` | the character itself |

`%{builds.*.target}` reads `target` inside each child of `builds`. `%{builds.{gnu,musl}.target}` reads two named children. `%{**.target}` reads every `target` at any depth. A pattern can hold several wildcards, and a match must end on a string, number, or boolean.

`%{k:pattern}` renders the object key or zero-based decimal array index matched by the pattern's one non-literal segment. The pattern must have exactly one segment that is not a plain key name (`*`, `?`, a class, or an alternation) and cannot contain `**`. It must still end on a string, number, or boolean. For example, `echo '%{k:builds.*.target}' '%{v:builds.*.target}'` pairs each child key with its target value. A `k:` and a `v:` placeholder with the same pattern share one axis. A pattern that matches once gives a constant key, and `*` over an array gives the index.

The `k:` and `v:` prefixes are reserved at the start of a placeholder. Before this was added, `%{v:name}` selected the key `v:name`. Escape the colon to select a literal key starting with either prefix, as in `%{k\:name}` or `%{v\:name}`.

`%{hello.*}` matches every element of an array, so each element becomes its own command:

```toml
hello = ["World", "Brazil"]
```

```console
$ vai hello.toml -- echo Hello, '%{hello.*}'
echo 'Hello,' World
echo 'Hello,' Brazil
```

`%%{` is a literal `%{`. Everything else outside a placeholder, braces and backslashes included, is literal, so JSON arguments need no escaping.

## Features

- The file is data. Each template word stays one argument.
- A pattern that matches once is repeated on every command. All placeholders with the same pattern share one axis. Patterns are the same when they parse to the same segments, so an escape that does not change the meaning is ignored: `%{a.*}` and `%{\a.*}` share one axis, but `%{a.\*}` (the key named `*`) does not. Different globs that happen to select the same keys, such as `{x,y}` and `{y,x}`, are different patterns.
- One varying axis needs no flag and produces one command per match, in file order. Two or more require `-s loop` or `-s matrix`.
- `loop` pairs axes by what their wildcard segments matched: the same keys, or the same array indices. `%{out.lib-*}` and `%{out.bin-*}` do not pair, because `lib-a` and `bin-a` are different keys. The first axis sets the row order.
- `matrix` crosses the axes in template order. The last axis varies fastest, and matches are combined regardless of their captured keys or indices.
- The first template word is the program. The first `--` ends vai's options; a later `--` is an ordinary template word.
- Programs are spawned directly, without a shell, in template order. Printed output is shell-quoted, one line per command. `-n` prints the commands `--exec` would run.
- `--exec` prints each command to standard error, in the same form as `-n`, before running it. It stops at the first nonzero status and exits with it. `--keep-going` runs every command, including after one that cannot be spawned, and then exits with the status of the first one that failed (1 for a spawn failure).
- `--jobs N` (`-j N`) runs up to N commands at once. Each command's output goes to its own file under `<log dir>/<UTC time>/`, numbered in command order and starting with the command line. The log directory is `--log-dir DIR`, else `$VAI_LOG_DIR`, else `vai/logs` under the user's state directory (`$XDG_STATE_HOME`, default `~/.local/state`, on Linux; the local data directory, such as `~/Library/Application Support`, on macOS). Logs never go into the working directory unless you point `--log-dir` there. Without `--jobs`, `--log-dir` and `$VAI_LOG_DIR` are ignored. Standard input is closed for these commands. On a terminal, each running command shows a spinner that becomes ✓ or ✗; otherwise one line is printed per finished command. After a failure no new command starts, running ones finish, and vai repeats the last lines of each failed log. "First failure" means the first to finish, and with `--keep-going` vai exits with its status. Ctrl-C stops new commands, waits for running ones, and exits with status 130; a second Ctrl-C exits at once.
- `-n` prints the same lines with or without `--jobs`.
- `-` reads standard input. `--format` is required for standard input and for paths without a `.toml` or `.json` extension.

## Caveats

- Numbers are parsed and then printed, so `version = 1.10` becomes `1.1`. Quote values whose spelling matters.
- Only a segment that is exactly `*` or `**` applies to an array, and it addresses elements by position. `%{items.0}` is an error.
- Before the first `**`, a missing key, a wrong kind of value, or an empty object or array is an error, so `%{items.*.name}` fails if one item lacks `name`. After a `**` these are ordinary non-matches, and the pattern fails only when nothing matches. Null or a container at the end of a match is always an error.
- `matrix` fails when the number of commands does not fit in a `usize` or in memory, instead of wrapping or yielding none.
- Quoting is the caller's job. `*`, `?`, `[`, and `{a,b}` also mean something to the invoking shell, so single-quote a placeholder that contains them. Under zsh an unquoted `%{target.*}` stops with `no matches found`.
- Printed output contains every selected value. Keep secrets out of it.

## License

Licensed under the MIT License. See [LICENSE](LICENSE) for details.
