# toargv

`toargv` turns a TOML or JSON file into a command line. The file describes the
whole invocation: the program, its options, and its positional arguments. It can
be tracked, diffed, and layered like any other configuration.

## Example

Given `build.toml`:

```toml
command = ["external-cli", "build"]
args = ["in.txt", "out.txt"]

[opts]
versions = [1, 2, 3]
verbose = true

[style]
separator = true

[style.opts]
versions = { list = { join = "," } }
```

Print the command, or run it:

```console
$ toargv build.toml
external-cli build --versions '1,2,3' --verbose -- in.txt out.txt
$ toargv build.toml --run
```

## Installation

```sh
cargo install toargv
```

To install a checkout instead:

```sh
cargo install --path crates/toargv
```

## File format

The top level accepts four keys, all optional. Any other key is an error, and
so is an unknown key inside `style`.

| Key | Value |
| --- | --- |
| `command` | Nonempty array of strings. The first is the program and cannot be empty. |
| `opts` | Table of options. |
| `args` | Array of strings and numbers: the positional arguments. |
| `style` | How options are written. |

The output order is always:

1. `command`
2. `opts`, in file order
3. EXTRA arguments from the command line
4. `--`, if `style.separator` is true and `args` is nonempty
5. `args`

In TOML, `command` and `args` must come before the first table header.
Otherwise they belong to that table: `opts.command` and `opts.args` are always
errors. If the program has a real `--args` option, use another key with
`flag = "--args"` in its style.

JSON null for a top-level or style key means unset.

### Options

A one-character key becomes `-k`; any longer key becomes `--key`. Underscores
and dashes are not converted. Keys cannot be empty or start with `-`.

| Value | Output |
| --- | --- |
| String or number | The flag and the value. An empty string is kept. |
| Boolean | Depends on the `bool` style. |
| Array of strings, numbers, and booleans | Depends on the `list` style. Booleans become `true` or `false`. |
| Empty array or null | Nothing. |
| Table, nested array, or null inside an array | Error. |

TOML dates and times are strings. Non-finite TOML floats are errors.

Numbers are parsed and then printed, so `version = 1.10` becomes `1.1`. Quote
values whose spelling matters: `version = "1.10"`.

### Style

Keys in `[style]` apply to the whole file. Keys in `[style.opts.<name>]` apply to
`opts.<name>` and take precedence.

| Key | Scope | Values (default first) |
| --- | --- | --- |
| `list` | file, option | `"repeat"`, `"spread"`, `{ join = "," }` |
| `bool` | file, option | `"flag"`, `"negate"`, `"value"` |
| `assign` | file, option | `"space"`, `"equals"` |
| `separator` | file | `false`, `true` |
| `flag` | option | The exact flag to write |

| Style | Input | Output |
| --- | --- | --- |
| `list = "repeat"` | `x1 = ["a", "b"]` | `--x1 a --x1 b` |
| `list = "spread"` | `x1 = ["a", "b"]` | `--x1 a b` |
| `list = { join = "," }` | `x1 = ["a", "b"]` | `--x1 a,b` |
| `bool = "flag"` | `x1 = true` / `false` | `--x1` / nothing |
| `bool = "negate"` | `x1 = true` / `false` | `--x1` / `--no-x1` |
| `bool = "value"` | `x1 = true` / `false` | `--x1 true` / `--x1 false` |
| `assign = "equals"` | `x1 = "a"` | `--x1=a` |

- `spread` ignores `assign`.
- `join` needs a nonempty separator. An element containing the separator is an
  error.
- `negate` needs a flag starting with `--`. Only boolean options are checked, so
  `j = 4` still works when `negate` is set for the whole file.
- A flag must start with `-`, cannot be `-` or `--`, and cannot contain `=`,
  whitespace, or NUL.
- A `[style.opts.<name>]` entry is validated even if `opts.<name>` is absent.

A spread has no visible end. If the last emitted option is a spread, the next
token must be the `--` separator or an EXTRA argument starting with `-`. It is an
error for any other EXTRA argument, or for `args`, to follow it directly.

## Usage

```text
toargv [CONFIG] [--format toml|json] [--check | --run | --exec PROGRAM [-n]] [-- EXTRA...]
```

- `CONFIG` is a path, or `-` for standard input. If omitted, `KNF_CONFIG_PATH`
  is used.
- `--format` overrides the case-sensitive `.toml` or `.json` extension. It is
  required for `-` and for paths without an extension, such as `<(command)`.
- With no mode option, the command is printed as shell syntax. Without `command`
  in the file, only the arguments are printed.
- `--run` runs the file's `command`, which must be present.
- `-e`, `--exec PROGRAM` runs `PROGRAM` with the arguments. It is an error if the
  file sets `command`.
- `-n`, `--dry-run` prints the `--exec` command instead of running it.
- `-c`, `--check` validates the file and EXTRA without printing anything.
- Everything after `--` is EXTRA, passed through unchanged.

Programs are spawned directly, without a shell, so spaces and metacharacters stay
inside their arguments. The child's exit status is returned. Printed output is
quoted for a shell, so pasting it reproduces the same arguments.

Printed output contains every value in the file. Keep secrets out of it, and out
of argument lists in general, which other processes can read.

## Layering with knf

toargv reads one resolved document. Use [knf](https://github.com/binado/knf) to
merge a base file with case files, override values, and resolve references:

```sh
# run a case
knf base.toml case.toml --exec -- toargv --run

# print it (bash and zsh)
toargv <(knf base.toml case.toml) --format toml

# drop an option
knf base.toml -c opts.output=false --exec -- toargv

# replace the positional arguments
knf base.toml -c 'args=["x"]' --exec -- toargv
```

`toargv --run -- EXTRA` appends one-off arguments after the options.

- **Removing an option:** knf cannot delete keys, and TOML has no null, so set
  the option to `false`. This works for any option under the default
  `bool = "flag"`. Under `negate` or `value`, `false` emits something; use `[]`
  instead, which always emits nothing.
- **Arrays:** knf replaces arrays, including `args`, instead of appending.
- **Order:** options follow file order. Formatters that sort keys change the
  resulting command.

## Migrating from 0.1

Version 0.2 removes templates. Arguments after `--` are now passed through
unchanged, and placeholders are not expanded. Move the template into the file:

| 0.1 template | 0.2 file |
| --- | --- |
| `--output '{output}'` | `opts.output = "..."` |
| `'--output={output}'` | Same, with `assign = "equals"` |
| `'{?verbose:-v}'` | `opts.v = true` |
| `'{*files:--file}'` | `opts.file = [...]` |
| `--files '{files...}'` | `opts.files = [...]` with `list = "spread"` |
| `'{input}'` | An element of `args` |
| `'{jobs:-4}'` | `opts.jobs = 4` in a base file, overridden with knf |
| `'{dir}/{name}.txt'` | `"${dir}/${name}.txt"` with `knf -i --with values.toml` |
| `--exec program -- sub` | `command = ["program", "sub"]` and `--run` |

Values other than `command`, `opts`, `args`, and `style` are no longer allowed at
the top level. Keep them in a separate file and refer to them with knf's
`--with`.

## License

Licensed under the MIT License. See [LICENSE](LICENSE) for details.
