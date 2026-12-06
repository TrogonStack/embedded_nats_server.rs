# Limit memory use

Without explicit limits JetStream sizes its memory budget at 75% of system memory.

1. Set `JetStream::max_memory`.
1. Optionally set the process-wide Go limit with `embedded_nats_server::set_go_memory_limit`.

See [Memory](../explanations/memory.md) for why the Go heap needs its own limits.
