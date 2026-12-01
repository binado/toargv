# vai

`vai` turns a TOML or JSON file into a command line.

## Installation

```sh
cargo install vai
```

## Usage

Given `build.toml`:

```toml
command = ["external-cli", "build"]
args = ["in.txt", "out.txt"]

[opts]
versions = { value = [1, 2, 3], list = { join = "," } }
verbose = true

[style]
separator = true
```

Print the command, or run it:

```console
$ vai build.toml
external-cli build --versions '1,2,3' --verbose -- in.txt out.txt
$ vai build.toml --exec
```

```text
vai <CONFIG> [--format toml|json] [--check | --exec[=PROGRAM] [-n]] [-- EXTRA...]
```

Run `vai --help` for the options.

## Features

- Top-level keys: `command`, `opts`, `args`, and `style`. Unknown keys are errors.
- Output order: `command`, `opts` in file order, EXTRA arguments, `--`, `args`.
- A one-character option key becomes `-k`; a longer key becomes `--key`.
- Strings and numbers emit a flag and value; booleans, lists, and styled options
  follow the `bool`, `list`, and `assign` styles.
- A styled option such as `output = { value = "out.txt", assign = "equals" }`
  overrides the file's `[style]` for that option, and also accepts `flag`.
- `list`: `"repeat"`, `"spread"`, or `{ join = "," }`. `bool`: `"flag"`,
  `"negate"`, or `"value"`. `assign`: `"space"` or `"equals"`.
- Programs are spawned directly, without a shell. Printed output is shell-quoted.
- `-` reads standard input; `--format` is required for it and for paths without a
  `.toml` or `.json` extension.

## Caveats

- Numbers are parsed and then printed, so `version = 1.10` becomes `1.1`. Quote
  values whose spelling matters.
- In TOML, `command` and `args` must come before the first table header.
- If the last option that emits anything is a `spread`, nonempty `args` need
  `style.separator`, and the first EXTRA argument must start with `-`.
- Printed output contains every value in the file. Keep secrets out of it.

## License

Licensed under the MIT License. See [LICENSE](LICENSE) for details.
