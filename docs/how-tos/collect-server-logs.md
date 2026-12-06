# Collect server logs

1. Install a global `tracing` subscriber before starting any server. Go calls back from its own threads, so a thread-local subscriber (`set_default`) does not see the events.
1. Filter on target `nats_server`.
1. Call `debug(true)` or `trace(true)` on the builder if you need those levels. Trace is expensive.

See [Logging](../references/logging.md) for the event shape.
