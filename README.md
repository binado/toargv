# vai

`vai` turns a TOML or JSON file into a command line. The file describes the
whole invocation: the program, its options, and its positional arguments. It can
be tracked, diffed, and layered like any other configuration.

## Example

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

## Installation

```sh
cargo install vai
```

To install a checkout instead:

```sh
cargo install --path crates/vai
```

## File format

The top level accepts four optional keys. Unknown keys are errors at the top
level, in `style`, and in styled options.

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
`flag = "--args"` in the option's table.

JSON null for a top-level or style key means unset.

### Options

A one-character key becomes `-k`; any longer key becomes `--key`. Underscores
and dashes are not converted. Keys cannot be empty or start with `-`.

| Value | Output |
| --- | --- |
| String or number | The flag and the value. An empty string is kept. |
| Boolean | Depends on the `bool` style. |
| Array of strings, numbers, and booleans | Depends on the `list` style. Booleans become `true` or `false`. |
| Empty array or null | Nothing, under any style. |
| Table | A styled option: expands `value` using the option's effective style. |
| Nested array, or null or a table inside an array | Error. |

Every table under `opts` is a styled option. It requires `value`, which accepts
any of the other forms above, and allows only the style overrides listed below.
There are no nested option groups.

TOML dates and times are strings. Non-finite TOML floats are errors.

Numbers are parsed and then printed, so `version = 1.10` becomes `1.1`. Quote
values whose spelling matters: `version = "1.10"`.

### Style

Keys in `[style]` set defaults for the whole file. A styled option puts
overrides alongside its required `value` field. For example,
`output = { value = "out.txt", assign = "equals" }` emits `--output=out.txt`.
Omitted or JSON null overrides inherit the file defaults. In JSON, an option
with `"value": null` is skipped, just like a bare null.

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

A spread has no visible end, so two rules apply if the last option that emits
anything is a spread:

- **When the file is loaded:** nonempty `args` need `style.separator`. This holds
  whatever EXTRA contains, and also for `args` that start with `-`, including a
  literal `"--"`.
- **When EXTRA is added:** the first EXTRA argument, if any, must start with `-`.
  The separator does not help here, since it comes after EXTRA.

## Usage

```text
vai <CONFIG> [--format toml|json] [--check | --exec[=PROGRAM] [-n]] [-- EXTRA...]
```

- `CONFIG` is a path, or `-` for standard input.
- `--format` overrides the case-sensitive `.toml` or `.json` extension. It is
  required for `-` and for paths without an extension, such as `<(command)`.
- With no mode option, the command is printed as shell syntax. Without `command`
  in the file, only the arguments are printed.
- `--exec` runs the file's `command`, which must be present.
- `--exec=PROGRAM` runs `PROGRAM` with the arguments. It is an error if the file
  sets `command`. The `=` is required.
- `-n`, `--dry-run` prints the `--exec` command instead of running it.
- `-c`, `--check` validates the file and EXTRA without printing anything.
- Everything after `--` is EXTRA, passed through unchanged.

Programs are spawned directly, without a shell, so spaces and metacharacters stay
inside their arguments. The child's exit status is returned. Printed output is
quoted for a shell, so pasting it reproduces the same arguments.

Printed output contains every value in the file. Keep secrets out of it, and out
of argument lists in general, which other processes can read.

## Generated configurations

vai reads one complete document. It does not merge files, override values, or
interpolate. Any program that writes TOML or JSON can supply the document, through
standard input or a path:

```sh
generate | vai - --format json
vai <(generate) --format json --exec   # bash and zsh
```

Programs run from `-` inherit the consumed standard input; use a path if they
need to read it. A shell ignores the exit status of `<(generate)`, and empty TOML
is a valid document, so check that the generator succeeded where it matters.

For example, with [knf](https://github.com/binado/knf) to merge a base file with a
case file:

```sh
vai <(knf base.toml case.toml) --format toml --exec
```

To drop an option inherited from a base file, set it to `[]`, which emits nothing
under any style. `false` also works under the default `bool = "flag"`.

Options follow file order, so a formatter that sorts keys changes the command.

## Migrating from 0.1

Version 0.2 removes templates. Arguments after `--` are now passed through
unchanged, and placeholders are not expanded. Move the template into the file:

| 0.1 template | 0.2 file |
| --- | --- |
| `--output '{output}'` | `opts.output = "..."` |
| `'--output={output}'` | `opts.output = { value = "...", assign = "equals" }` |
| `'{?verbose:-v}'` | `opts.v = true` |
| `'{*files:--file}'` | `opts.file = [...]` |
| `--files '{files...}'` | `opts.files = { value = [...], list = "spread" }` |
| `'{input}'` | An element of `args` |
| `'{jobs:-4}'` | `opts.jobs = 4` |
| `'{dir}/{name}.txt'` | The complete string |
| `--exec program -- sub` | `command = ["program", "sub"]` and `--exec` |
| `--exec program` | `--exec=program` |

Values other than `command`, `opts`, `args`, and `style` are no longer allowed at
the top level. The `-e` short option is removed.

## License

Licensed under the MIT License. See [LICENSE](LICENSE) for details.
