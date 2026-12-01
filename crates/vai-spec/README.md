# vai-spec

`vai-spec` is the pure library behind
[`vai`](https://crates.io/crates/vai). It provides:

- a `Cmd` command specification built from a `serde_json::Value`
- expansion into an ordered argument vector with `Cmd::to_argv`

The crate performs no filesystem access and does not spawn processes. See the
[`vai` repository](https://github.com/binado/vai) for the file format and
CLI documentation.

## License

Licensed under the MIT License.
