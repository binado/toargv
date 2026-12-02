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
$ vai params.toml -- cargo build --target '{target.*}'
cargo build --target wasm32-unknown-unknown
cargo build --target x86_64-unknown-linux-gnu
$ vai params.toml -s loop -- cargo build --target '{target.*}' --profile '{profile.*}'
$ vai params.toml --exec -s loop -- cargo build --target '{target.*}' --profile '{profile.*}'
```

```text
vai <CONFIG> [--format toml|json] [--check | --exec [-n]] [-s loop|matrix] [-- TEMPLATE...]
```

Run `vai --help` for the options. Quote placeholders when the invoking shell would otherwise expand them.

## Features

- The file is data. Only paths named by the template are read. Each template word stays one argument.
- `{a.b}` reads a string, number, or boolean. `*` matches each value of an object, in file order, or each element of an array. `{builds.*.target}` reads `target` inside each child.
- A path with no `*`, and a `*` that matches once, is repeated on every command. The same path twice is one axis.
- One varying placeholder needs no flag and produces one command per match. Two or more require `-s loop` (pair objects by key or arrays by index) or `-s matrix` (cross the value lists; the last placeholder varies fastest).
- `{{` and `}}` are literal braces. A placeholder contains at most one `*`, and `*` must be its own segment.
- The first template word is the program. The first `--` ends vai's options; a later `--` is an ordinary template word.
- Programs are spawned directly, without a shell, in template order. `--exec` stops at the first nonzero status. Printed output is shell-quoted, one line per command. `-n` prints the commands `--exec` would run.
- `-` reads standard input. `--format` is required for standard input and for paths without a `.toml` or `.json` extension.

## Caveats

- Numbers are parsed and then printed, so `version = 1.10` becomes `1.1`. Quote values whose spelling matters.
- Placeholders split on `.`. A key that contains `.`, and a key whose text is `*`, cannot be named. Array elements are addressed only by `*`.
- An empty object or array at a `*`, a missing key, null, or a non-scalar terminal is an error.
- `matrix` fails when the number of commands does not fit in a `usize`, instead of wrapping or yielding none.
- Quoting is the caller's job. The invoking shell pathname-expands an unquoted `{target.*}` before `vai` sees it.
- Printed output contains every selected value. Keep secrets out of it.

## License

Licensed under the MIT License. See [LICENSE](LICENSE) for details.
