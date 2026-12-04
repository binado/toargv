# vai-daemon

The core of the [vai](https://github.com/binado/vai) job daemon: the job state, the
scheduling policy that starts queued jobs under a shared CPU budget (FIFO with
backfill), and where the daemon keeps its files.

It is not published yet. There is no socket or process handling so far; see the
repository's `DESIGN.md` for the plan.

## License

Licensed under the MIT License. See [LICENSE](LICENSE) for details.
