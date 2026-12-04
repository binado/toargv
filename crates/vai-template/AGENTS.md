# vai-template

Loading, templates, matching and expansion. A default-on `load` feature (which
enables `toml`) gates `load_config`; the rest builds without it. Free of `Command`,
argv, processes and clap.

## Modules

- **`pattern`** — `Pattern::parse`: splits on `/`, validates each segment and the
  whole pattern with `globset`, and records which segments capture. Free of `Value`,
  the filesystem and clap; keeps `globset` types out of its public API.
- **`template`** — finding `%{...}` in words, resolving each body to a `file:`
  pattern or an inline list, and interning equal ones into slots. Free of `Value`,
  the filesystem and clap.
- **`list`** (private) — `expand_braces` for inline list bodies.
- **`lookup`** — every slot's `Pattern` against one `Value` in a single pre-order
  walk, returning matches with their captures. `Matcher` holds the patterns with one
  `GlobSet`, so each path is tested once. It does not decide how axes combine.
- **`expand`** — `Expander` (a builder over a `Template` with an optional `source` and
  `strategy`), slots, `Strategy`, and `Vec<Expansion>`.
- **`expansion`** — `Expansion`: the expanded `words()` and `varying()`, one entry per
  varying placeholder in template order (a `file:` axis lists what each wildcard
  captured, a list axis its value). Turning that into a label is the caller's job.
- **`load`** — the optional TOML or JSON file into one ordered `serde_json::Value`.

## Pipeline and errors

```text
text ──▶ Value                          load_config
words ─▶ Template                       Template::parse
Template + Option<Value> + Option<Strategy> ─▶ Vec<Expansion> Expander::expand
```

| Stage | Conversion | Error |
|---|---|---|
| Syntax | text → `Value` (`load_config`) | `ParseConfig` |
| Template | words → `Template` (`Template::parse`; a body goes through `Pattern::parse`) | `TemplateError` |
| Lookup | the template's patterns against one `Value` (`find_all`) | `LookupError` |
| Combine | slots and `Strategy` → `Vec<Expansion>` (`Expander::expand`) | `ExpandError` |

Loading can also fail with `Read` and `UnsupportedConfigFormat`. Lookup errors carry
the pattern and a lazily formatted `Location` (`builds/gnu/target`, `builds/0/target`);
the document root is an empty location. Keep matches inside the crate exhaustive.

## Loading

Everything downstream of loading operates on `serde_json::Value`, including TOML:
`load.rs` converts TOML into JSON values (datetimes become strings, non-finite floats
are errors). Format comes from the case-sensitive `.toml`/`.json` extension; any other
extension is `UnsupportedConfigFormat`. Standard input (`-`) and extensionless paths
are read by content: `{` is JSON, `[` is JSON when it parses and TOML otherwise (on
double failure the error of the parser the text resembles), anything else is TOML.

Object keys are visited in file order, so the crate enables `preserve_order` on
`serde_json` and `toml`. Tests use non-alphabetical keys to catch its loss.

## Template syntax

A template word is one argument on every command. Expansion changes how many commands
exist, never how many arguments a command has. A placeholder opens at `%{` and closes
at the matching `}`: the scan counts braces so alternation nests, skips `\x`, and
skips `[...]` classes. `%%{` is a literal `%{`. A lone `{`, `}` or `%` outside a
placeholder is literal, and backslash is not special there. Parsing does not look at
the document. Parse errors carry the argument index and byte offset; an unclosed
placeholder reports the opener, and a bad pattern reports the offset inside the body
shifted to the word.

A body is a list or a `file:` pattern, optionally followed by a modifier. After the
modifier is split off, a `:` outside escapes, `[...]` and `{...}` ends a selector:
`file` makes the rest a pattern, and any other prefix is `UnknownSelector` (`\:` is a
literal `:`). Without a selector the body is an inline list, read like the inside of a
shell brace group (`list::expand_braces`): `,` separates values, groups nest and
multiply, `\` escapes. A list needs two or more values (`ListSingleValue`) and no
`*?[` (`ListWildcard`), since both usually mean a forgotten `file:`; `ListTooLarge`
and `KeyOnList` complete its errors.

The modifier comes first: `Template::parse` splits at the first `|` outside escapes,
`[...]` and `{...}` (`find_top_level`) before `Pattern::parse`. No modifier selects the
match's value; `|key` renders the one key or index captured by its pattern. Any other
modifier is `UnknownModifier`. A `|key` pattern must have exactly one non-literal
segment and no `**`, checked at parse time (`KeyPatternWithoutWildcard`,
`KeyPatternWithManyWildcards`, `KeyPatternWithGlobStar`). `\|` is a literal `|`.
Equal placeholders share one slot whatever their selectors: the same pattern, or the
same ordered list. A slot keeps its first spelling, `file:` included, for messages.

## Patterns

A pattern is a globset glob built with `literal_separator(true)` and
`backslash_escape(true)`; `.` is an ordinary character. `Pattern::parse` splits the
source on every `/`, so a `/` inside `[...]`, `{...}` or after `\` leaves a piece that
fails to compile on its own (`PatternErrorKind::Glob`, at that segment's offset).
Empty segments, a second `**`, and a trailing `**` are rejected. A segment is a
literal when it has no unescaped `*?[{`, `**` when it is exactly `**`, and a wildcard
otherwise. `tests/globset.rs` pins the globset behaviour these rules rely on.

## Lookup

`Expander::expand` turns list slots into matches without captures, then builds the
`Matcher` from the `file:` patterns; with patterns and no source it is
`ExpandError::MissingSource`. Building the `GlobSet` fails only when the combined regex
exceeds globset's size limit: `ExpandError::PatternsTooLarge`, whose message gives the
pattern count, not the patterns.

Lookup visits every node below the root in file order. A node's path is its keys and
decimal array indices joined by `/`, so arrays are not special: `items/0` and `[0-9]`
match elements. A path that does not match is skipped; a pattern with no matches is
`NoMatch` at the root. A matched node must be a string, number, or bool (`NotScalar`),
and no key on its path may contain a path separator (`SeparatorInKey`). Each node is
visited once, so matches are in file order and never repeat.

Each match carries captures, one per non-literal segment, taken by position from the
matched path, which is exact because a pattern has at most one `**`. A capture is the
list of path segments it spanned, so a zero-level `**` and an empty key differ; `|key`
renders its one segment. A single match is a constant, not a varying axis. Equal
patterns are interned into one slot. Equality compares the globs' regexes, not source
text: `a` and `\a` are equal, `{x,y}` and `{y,x}` are not. So the same pattern used
twice is one axis; two different patterns are two axes even when their keys coincide.

## Strategies

Zero or one varying axis needs no strategy: one axis produces one command per match,
and loop and matrix agree. Passing a strategy then does not change the result. Two or
more varying axes require `Strategy`, or it is `StrategyRequired`:

- `Loop` pairs axes whose capture lists are equal, with row order from the first
  `file:` axis. List axes have no captures and pair by position, so a length
  difference is a `LoopMismatch`, as is any other difference. With only list axes the
  first sets the order.
- `Matrix` crosses the value lists in template order, last axis varying fastest, and
  ignores captures. The product of the axis lengths is checked, and reserving the rows
  can fail; both are `MatrixTooLarge`.

## Testing

Tests cover parsing, lookup, expansion and loading through public APIs and assert
error paths. Run them also with `--no-default-features`.
