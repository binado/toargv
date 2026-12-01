# vai-spec

`vai-spec` is the pure library behind
[`vai`](https://crates.io/crates/vai). It provides:

- a validated command specification built from a `serde_json::Value`; and
- its expansion into an ordered argument vector.

The crate performs no filesystem access and does not spawn processes. See the
[`vai` repository](https://github.com/binado/vai) for the file format and
CLI documentation.

## License

Licensed under the MIT License.
