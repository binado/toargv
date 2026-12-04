# vai-daemon

The daemon's core, built bottom-up from `DESIGN.md`. Today it has no socket, no
processes and no async runtime: it is the state, the scheduling policy and the file
layout, tested with plain `#[test]`s. Depends on `vai-proto` and `thiserror`.
`publish = false` until the binary uses it. `#![forbid(unsafe_code)]`.

## Modules

- **`state`** — `State`: CPU capacity, ids counting from 1, jobs by id, and a set of
  queued ids so a scheduling pass never walks finished jobs. `submit(cpus)` refuses a
  job larger than the whole budget (`StateError::TooLarge`); `finish(id, End)`
  releases the reservation of a `Running` or `Orphaned` job. `End` lists only final
  states. The reserved CPUs never exceed the capacity; `start` asserts it.
- **`schedule`** — `schedule(&mut State) -> Vec<Start>`: FIFO with backfill over the
  queued jobs. It decides with a local free-CPU count, then calls the crate-private
  `State::start` for each job it picked.
- **`paths`** — `Paths`: `$XDG_STATE_HOME/vai` (absolute only) or
  `~/.local/state/vai`, and the files under it (`vai.sock`, `daemon.lock`,
  `daemon.log`, `next_id`, `jobs/<id>`, `sweeps/<name>.json`). `from_vars` is pure;
  `from_env` reads the process environment.

## Not yet

GPUs, sweep `max_running`, pause/resume, cancelling queued jobs, persistence,
recovery, the two tokio loops and spawning. Add each with its tests, following
`DESIGN.md`.

## Testing

`tests/schedule.rs` drives `State` and `schedule` directly; `tests/paths.rs` calls
`Paths::from_vars`, never mutating the process environment.
