# Logging

Server logs are `tracing` events with target `nats_server` and a `server` field. Fatal errors carry `fatal = true`.

- The global `tracing` level filter is read when a server starts. The Go side skips formatting for levels it excludes.
- `debug(true)` and `trace(true)` make the server produce those levels at all. Trace is expensive.
- A global subscriber must be installed before starting servers. A thread-local subscriber (`set_default`) does not see the events.

See [Collect server logs](../how-tos/collect-server-logs.md) and [How the embedding works](../explanations/how-it-works.md).
