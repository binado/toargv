# vai

`vai` turns a TOML or JSON file, and inline lists, into commands.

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
$ vai params.toml -- cargo build --target '%{file:target/*}'
cargo build --target wasm32-unknown-unknown
cargo build --target x86_64-unknown-linux-gnu
$ vai params.toml -s loop -- cargo build --target '%{file:target/*}' --profile '%{file:profile/*}'
cargo build --target wasm32-unknown-unknown --profile dev
cargo build --target x86_64-unknown-linux-gnu --profile release
$ vai params.toml -j 1 -s loop -- cargo build --target '%{file:target/*}' --profile '%{file:profile/*}'
```

```text
vai [CONFIG] [--json | --check | -n | -j N [--keep-going] [--progress] [--log-dir DIR]] [-s loop|matrix] [-- TEMPLATE...]
```

Run `vai --help` for the options.

Use `--json` for machine-readable output. Each inner array starts with the program and contains one string per argument. An empty template produces `[[]]`.

```console
$ vai params.toml --json -- cargo build --target '%{file:target/*}'
[["cargo","build","--target","wasm32-unknown-unknown"],["cargo","build","--target","x86_64-unknown-linux-gnu"]]
```

## Placeholders

`%{file:pattern}` selects values from the file. A pattern is a path of segments separated by `/`. Each segment matches one level of the document: an object key, or an array element by its zero-based decimal index. Matching is done by [globset](https://docs.rs/globset), the glob library behind ripgrep.

| Segment | Matches |
|---|---|
| `name`, `0` | the key `name`, or array element `0` |
| `*` | any key or index |
| `?` | one character |
| `[abc]`, `[a-z]`, `[!abc]`, `[^abc]`, `[[:alpha:]]` | one character in, or not in, the set |
| `{gnu,musl}` | either alternative; alternatives nest and stay inside one segment |
| `**` | zero or more levels of the document; it must be followed by another segment, and a pattern holds at most one |
| `\*` `\?` `\[` `\{` `\}` `\,` `\\` | the character itself |

No segment matches across a `/`, and every `/` separates segments, even inside `[...]` or `{...}`. `.` is an ordinary character, so `%{file:python3.11/path}` reads the key `python3.11`.

`%{file:builds/*/target}` reads `target` inside each child of `builds`. `%{file:builds/{gnu,musl}/target}` reads two named children. `%{file:**/target}` reads every `target` at any depth. A pattern can hold several wildcards. Paths that do not match are skipped, and a matched value must be a string, number, or boolean. When a pattern matches an array or object, the error says what it found and suggests `pattern/*` for each element or value, and the first element or key as an example of selecting one.

`%{file:pattern|key}` renders the object key or array index matched by the pattern's one non-literal segment. The pattern must have exactly one segment that is not a plain key name (`*`, `?`, a class, or an alternation) and cannot contain `**`. It must still end on a string, number, or boolean. For example, `echo '%{file:builds/*/target|key}' '%{file:builds/*/target}'` pairs each child key with its target value. A `|key` and a plain placeholder with the same pattern share one axis. A pattern that matches once gives a constant key, and `*` over an array gives the index.

`file:` is the only selector, and `|key` the only modifier. A `|` outside `[...]` and `{...}` starts it, so escape a literal one, as in `%{file:a\|b}`. A `:` outside `[...]` and `{...}` ends a selector, so escape a literal one too, as in `%{file:a\:b}`.

`%{file:hello/*}` matches every element of an array, so each element becomes its own command:

```toml
hello = ["World", "Brazil"]
```

```console
$ vai hello.toml -- echo Hello, '%{file:hello/*}'
echo 'Hello,' World
echo 'Hello,' Brazil
```

## Inline lists

A placeholder without `file:` is a list of values, read like the inside of a shell brace group. It needs no file:

```console
$ vai -- cargo '%{fmt,clippy,test}'
cargo fmt
cargo clippy
cargo test
$ vai -- echo '%{fmt,clippy}' '%{fmt,clippy}.log'
echo fmt fmt.log
echo clippy clippy.log
```

`,` separates values and groups nest: `%{a-{x,y},b}` is `a-x`, `a-y`, `b`, and `%{{a,b}-{x,y}}` is four values. `\` escapes the next character. Equal lists, with the same values in the same order, share one axis. A list combines with the file like any other axis, and a list value is its own label under `--jobs`.

A list needs two or more values, and `*`, `?` and `[` are errors, since there is nothing to match. Both usually mean a forgotten `file:`, so `%{name}` and `%{target/*}` fail instead of printing `name` or `target/*`. `|key` cannot be used on a list.

`%%{` is a literal `%{`. Everything else outside a placeholder, braces and backslashes included, is literal, so JSON arguments need no escaping.

## Features

- The file is data. Each template word stays one argument.
- A pattern that matches once is repeated on every command. All placeholders with the same pattern share one axis. Patterns are the same when they compile to the same glob, so an escape that does not change the meaning is ignored: `%{file:a/*}` and `%{file:\a/*}` share one axis, but `%{file:a/\*}` (the key named `*`) does not. Different globs that happen to select the same keys, such as `{x,y}` and `{y,x}`, are different patterns.
- One varying axis needs no flag and produces one command per match, in file order. Two or more require `-s loop` or `-s matrix`.
- `loop` pairs axes by what their wildcard segments matched: the same keys or indices, and for `**` the same levels it spanned. An array and an object keyed `"0"`, `"1"`, … pair by index. `%{file:out/lib-*}` and `%{file:out/bin-*}` do not pair, because `lib-a` and `bin-a` are different keys. The first `file:` axis sets the row order. Inline lists have no keys, so they pair by position with that order and must have the same length; with only lists, the first list sets the order.
- `matrix` crosses the axes in template order. The last axis varies fastest, and matches are combined regardless of their captured keys or indices.
- The first template word is the program. The first `--` ends vai's options; a later `--` is an ordinary template word.
- Programs are spawned directly, without a shell, in template order. Printed output is shell-quoted, one line per command. `-n` prints the commands `-j` would run. A value that cannot be written as shell syntax, such as one containing a NUL byte, is an error in every mode, and nothing is printed or run.
- `-j 1` runs the commands one at a time, in order, in your terminal: standard input and output are inherited and nothing is prefixed. It prints each command to standard error, in the same form as `-n`, before running it. It stops at the first nonzero status and exits with it. `--keep-going` runs every command, including after one that cannot be spawned, and then exits with the status of the first one that failed (1 for a spawn failure).
- Without `-j`, vai only prints; nothing runs. `--jobs N` (`-j N`) with N above 1 runs up to N commands at once and streams their output live. Each line is prefixed with the command's label, such as `[World]`: the keys or indices that the varying placeholders matched, or the value of an inline list (several are joined with `,`, repeats dropped, so a `loop` over equal keys gives `[gnu]`). With no varying placeholder there is a single command and no prefix. Stdout lines go to stdout and stderr lines to stderr, and lines of different commands never split each other. A line longer than 64 KiB is shown in pieces, one prefixed line each. A command's output ends when its stdout and stderr close, so a background process that inherits them keeps the command's slot busy until it exits; redirect its output (`server >/dev/null 2>&1 &`) to avoid that. Standard input is closed. Nothing is written to disk unless you pass `--log-dir DIR` or set `$VAI_LOG_DIR`: then each command's raw, unprefixed output also goes to its own file under `<DIR>/<UTC time>/`, numbered in command order and starting with the command line, and vai prints `logs: <DIR>/<UTC time>/`. `$VAI_LOG_DIR` is ignored without `--jobs` and with `-j 1`; passing `--log-dir` there is a usage error. After a failure, counted from the moment the failed command exits, no new command starts and running ones finish; vai then prints one `✗ <command> (<status>)` line per failed command to stderr. "First failure" means the first to finish, and with `--keep-going` vai exits with its status. On unix each command runs in its own process group. Ctrl-C, SIGTERM or SIGHUP stops new commands, sends SIGTERM to every running command's process group (so grandchildren are reached too), waits up to 5 seconds, then sends SIGKILL to what is left, and vai exits with status 130. A second signal sends SIGKILL at once and exits. A command in its own process group that opens `/dev/tty` is stopped by SIGTTIN; `--jobs` already closes standard input and pipes the output, so this is rare.
- `--progress` (with `--jobs`, and also with `-j 1`, which then runs on the piped path with one worker) replaces the streamed output with a spinner per running command, which becomes ✓ or ✗ with its elapsed time; without a terminal one plain line is printed per finished command. Output is not shown: it goes to the logs when `--log-dir` or `$VAI_LOG_DIR` is set, and vai then repeats the last lines of each failed log. Without a log directory the output is discarded, vai warns about it on stderr before starting, and after a failure it suggests rerunning with `--log-dir`.
- `-n` prints the same lines with or without `--jobs`.
- Errors, warnings, failure lines, and `--help` are colored when the stream is a terminal. Set `NO_COLOR` (or `CLICOLOR=0`) to turn the colors off; output that is piped or redirected is never colored.
- The file is optional; a `file:` placeholder without one is an error. `-` reads standard input. A `.toml` or `.json` extension names the format, and any other extension is an error. Standard input and paths without an extension, such as `<(generator)`, are read by content: a document starting with `{` is JSON, one starting with `[` is JSON if it parses as JSON and TOML otherwise, and anything else is TOML.

## Caveats

- Numbers are parsed and then printed, so `version = 1.10` becomes `1.1`. Quote values whose spelling matters.
- Paths that do not match are skipped. `%{file:items/*/name}` gives no command for an item without `name`, and a pattern fails only when it matches nothing. Null or a container at the end of a match is an error.
- A key that contains `/` (or `\` on Windows) cannot be told apart from two keys, so a match whose path goes through one is an error. Such keys elsewhere in the file are fine.
- `matrix` fails when the number of commands does not fit in a `usize` or in memory, instead of wrapping or yielding none.
- Patterns hundreds of kilobytes long can be too large for the glob matcher to compile; vai then stops with an error instead of matching.
- Quoting is the caller's job. `*`, `?`, `[`, and `{a,b}` also mean something to the invoking shell, so single-quote a placeholder that contains them. Under zsh an unquoted `%{file:target/*}` stops with `no matches found`. Unquoted, bash and zsh turn `%{a,b}` into the two words `%a` and `%b`.
- Printed output contains every selected value. Keep secrets out of it.

## Libraries

The placeholder expansion and the command runner are published separately: [`vai-template`](crates/vai-template) and [`vai-exec`](crates/vai-exec). This crate is the command line that joins them.

## License

Licensed under the MIT License. See [LICENSE](LICENSE) for details.
