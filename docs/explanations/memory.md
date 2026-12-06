# Memory

The Go heap is separate from Rust's allocator. Without explicit limits JetStream sizes its memory budget at 75% of system memory. Set `JetStream::max_memory`, and optionally the process-wide Go limit with `embedded_nats_server::set_go_memory_limit`.

See [Limit memory use](../how-tos/limit-memory.md).
