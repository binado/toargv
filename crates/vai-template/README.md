# vai-template

Expand `%{...}` glob placeholders over a JSON value and inline lists into rows of words.

## Installation

```sh
cargo add vai-template
```

Disable the default `load` feature to drop the TOML dependency and `load_config`.

## Usage

```rust
use serde_json::json;
use vai_template::{Expander, Strategy, Template};

let value = json!({"target": {"zz": "wasm32", "aa": "x86_64"}});
let template = Template::parse(["cargo", "%{build,test}", "--target", "%{file:target/*}"])?;
let rows = Expander::new(&template)
    .source(&value)
    .strategy(Strategy::Matrix)
    .expand()?;

assert_eq!(rows[0].words(), ["cargo", "build", "--target", "wasm32"]);
assert_eq!(rows[3].words(), ["cargo", "test", "--target", "x86_64"]);
# Ok::<(), vai_template::Error>(())
```

## Features

- `%{file:pattern}` selects scalars from a document with a glob, in file order
- `%{a,b}` is an inline list, with nested brace groups
- `|key` renders the captured key or index instead of the value
- `loop` pairs varying placeholders by captured keys (inline lists by position), `matrix` crosses them
- Each expansion reports what varies, for labelling
- `load_config` reads TOML or JSON into one ordered `serde_json::Value`

## Caveats

The crate knows nothing about processes: it returns words, not commands. Pair it with [`vai-exec`](https://github.com/binado/vai/tree/main/crates/vai-exec) or any runner. The placeholder syntax is specified in the [vai README](https://github.com/binado/vai#readme).

## License

MIT, see [LICENSE](LICENSE).
