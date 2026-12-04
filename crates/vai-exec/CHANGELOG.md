# Changelog

All notable changes to this crate will be documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/),
and this project adheres to [Semantic Versioning](https://semver.org/).

## [Unreleased]

### Added

- First release, split out of `vai` ([#53](https://github.com/binado/vai/pull/53)). `run` executes commands up to N at once and reports `Event`s to an `Observer`, holding or streaming output and optionally logging it to a directory; `Cancel` terminates and kills running process groups; `render_shell` and `render_command` quote commands as shell syntax ([#57](https://github.com/binado/vai/pull/57))
