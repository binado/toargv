# toargv-spec

`toargv-spec` is the pure library behind
[`toargv`](https://crates.io/crates/toargv). It provides:

- a validated command specification built from a `serde_json::Value`; and
- its expansion into an ordered argument vector.

The crate performs no filesystem access and does not spawn processes. See the
[`toargv` repository](https://github.com/binado/toargv) for the file format and
CLI documentation.

## License

Licensed under the MIT License.
