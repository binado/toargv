# vai

`vai run` runs commands read as JSON Lines, one argv array per line, up to N at once, with each command's output grouped like GNU `parallel`.

vai is growing into a per-user daemon that runs jobs under a shared CPU budget (see [DESIGN.md](DESIGN.md)). Its subcommands are listed under [Planned subcommands](#planned-subcommands) and are not implemented yet.

vai used to expand command templates over TOML and JSON files as well. That expander now lives in its own project, [axes](https://github.com/binado/axes), and writes the format vai reads.

## Installation

```sh
cargo install vai
```

## Usage

```text
vai run [INPUT] [-j N] [--keep-going] [--progress] [--log-dir DIR]
```

Run `vai run --help` for the options. A bare `vai` prints the list of subcommands and exits 2. Generate the commands with `axes` and run four at a time:

```console
$ axes params.toml --json -- cargo build --target '%{file:target/*}' | vai run -j4
```

Any program that writes argv arrays works, for example `jq -c`:

```console
$ jq -c '.targets[] | ["cargo", "build", "--target", .]' targets.json | vai run -j4
$ printf '%s\n' '["echo","a b"]' '["echo","c"]' | vai run
a b
c
```

## Input

vai reads its commands from the file `INPUT`, or from standard input when `INPUT` is absent or `-`. It reads all of it, and checks every line, before running anything.

- The input is [JSON Lines](https://jsonlines.org/): lines are separated by `\n`, and whitespace around a line's array, such as a `\r` before the `\n`, is ignored.
- Each line is one JSON array of strings. The first string is the program, and each other string is one argument, passed to the program as is: it is never split, globbed or expanded, and nothing runs through a shell. JSON escapes such as `\n` and `é` are decoded, so an argument can hold any character but NUL.
- A blank line, empty or holding only whitespace, is skipped. It still counts when lines are numbered.
- Empty input, or only blank lines, runs nothing and exits 0.
- These are errors, reported with the 1-based line number; vai then exits 1 and runs nothing, even from earlier lines:
  - `[]`: the line has no program;
  - a line that is not a JSON array, holds an element that is not a string, or is malformed or truncated JSON; the error also gives the column where parsing failed;
  - an argument holding a NUL byte (`\u0000`), which no program can receive.
- An input file that cannot be read is an error too.

Since vai's own standard input carries the command list, the commands' standard input is closed.

## Running

- `--jobs N` (`-j N`) runs up to N commands at once. The default is 1: one at a time, in input order. The output has the same form for every N.
- Like GNU `parallel`, vai groups output: each command's output is held in unnamed temporary files until it finishes, then written unprefixed, its stdout to stdout and then its stderr to stderr, so the output of different commands never mixes. If a temporary file cannot be created or written, vai warns once and writes that output as it arrives instead, after what was already held, so nothing is lost but commands may mix. Commands appear in the order they finish, which for `-j 1` is the order they run, and nothing is shown for a command while it runs; use `--progress` to watch progress. A command whose output does not end in a newline gets one. A line longer than 64 KiB is shown in pieces, one line each.
- A command's output ends when its stdout and stderr close, so a background process that inherits them keeps the command's slot busy, and its output held, until it exits; redirect its output (`server >/dev/null 2>&1 &`) to avoid that.
- Nothing is written to disk unless you pass `--log-dir DIR` or set `$VAI_LOG_DIR` (the flag wins): then each command's raw output also goes to its own file under `<DIR>/<UTC time>/`, numbered in input order and starting with `$ ` and the command as shell syntax, and vai prints `logs: <DIR>/<UTC time>/` on stderr. Empty input creates no directory.
- After a failure, counted from the moment the failed command exits, no new command starts and running ones finish; vai then prints one `✗ <command> (<status>)` line per failed command to stderr and exits with the status of the first failure, meaning the first to finish. A command killed by a signal counts as `128 + signal`; a program that cannot be started is a failure with status 1.
- `--keep-going` runs every command even after a failure, then exits with the status of the first failure.
- `--progress` (`-p`) replaces the commands' output with a spinner per running command, which becomes ✓ or ✗ with its elapsed time; without a terminal one plain line is printed per finished command. Output is not shown: it goes to the logs when `--log-dir` or `$VAI_LOG_DIR` is set, and vai then repeats the last lines of each failed log. Without a log directory the output is discarded, vai warns about it on stderr before starting, and after a failure it suggests rerunning with `--log-dir`.
- On unix each command runs in its own process group. Ctrl-C, SIGTERM or SIGHUP stops new commands, sends SIGTERM to every running command's process group (so grandchildren are reached too), waits up to 5 seconds, then sends SIGKILL to what is left, and vai exits with status 130; the output the commands produced is written as each one ends. A second signal sends SIGKILL at once and exits after writing the held output, or after one second if that takes longer; a third exits at once. A command in its own process group that opens `/dev/tty` is stopped by SIGTTIN; vai already closes standard input and pipes the output, so this is rare.
- Errors, warnings, failure lines, and `--help` are colored when the stream is a terminal. Set `NO_COLOR` (or `CLICOLOR=0`) to turn the colors off; output that is piped or redirected is never colored.

## Planned subcommands

These parse their arguments, so usage errors exit 2, but otherwise exit 1 with `` `vai <name>` is not implemented yet ``:

```text
vai submit [--cpus N] [--threads auto|N|off] [--label L] [--session ID] -- ARGV…
vai submit --sweep NAME [--max-running N] [--cpus N] [--threads …] < jobs.jsonl
vai resubmit TARGET…|--stale
vai ps [TARGET] [--all] [--json]
vai show TARGET
vai logs TARGET [--tail N] [--follow] [--stderr]
vai wait TARGET… [--timeout DURATION] [--json]
vai cancel TARGET…
vai daemon [start|stop [--force]|restart|status]
```

A `TARGET` is a job id (`12`), a job of a sweep (`grid.3`, counting from 0) or a whole sweep (`grid`). Sweep names use ASCII letters, digits, `-` and `_`, and are not only digits. `--session` defaults to `$VAI_SESSION`. `DURATION` is a number of seconds, optionally followed by `s`, `m` or `h`.

## Caveats

- Commands, as shown in logs and failure lines, contain every argument. Keep secrets out of them.
- vai waits for the end of its input before running anything, so it does not start commands while a producer is still writing.

## Library

The runner is published separately as [`vai-exec`](crates/vai-exec). This crate is the command line around it.

## License

Licensed under the MIT License. See [LICENSE](LICENSE) for details.
