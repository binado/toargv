# Changelog

All notable changes to this crate will be documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/),
and this project adheres to [Semantic Versioning](https://semver.org/).

## [Unreleased]

### Added

- First release, split out of `vai` ([#53](https://github.com/binado/vai/pull/53)). Loads a TOML or JSON document with `load_config` (behind the default `load` feature), parses `%{...}` placeholders into a `Template`, and expands it with `Expander` and a `Strategy` into rows of words ([#54](https://github.com/binado/vai/pull/54))
