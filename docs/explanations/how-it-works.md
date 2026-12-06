# How the embedding works

At build time the Go server is compiled into a static library (`go build -buildmode=c-archive`) and linked into your binary. You ship one executable. It never starts a child process or reads a `nats-server` binary from disk.

## Logging across the boundary

- Go hands each log line to Rust as a borrowed pointer and length. Nothing is copied across the boundary.
- Go calls back from its own threads, which is why logging needs a global `tracing` subscriber.

## Size

The embedded Go runtime adds about 15 to 20 MB to a release binary.

See [Failure behavior](failure-behavior.md), [Memory](memory.md) and [Platform support](../references/platform-support.md).
