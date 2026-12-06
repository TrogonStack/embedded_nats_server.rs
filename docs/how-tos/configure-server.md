# Configure the server and JetStream

Every option you leave unset uses the nats-server default.

## Keep the server local or run several servers

The server listens on `0.0.0.0:4222` by default. Set `host` and `port` (or `random_port`) to keep it local or to run several servers in one process.

## Enable JetStream

JetStream is off unless you pass a `JetStream` value. Without `store_dir`, its data goes to `nats/jetstream` under the system temp directory.

```rust
use embedded_nats_server::{JetStream, NatsServer};

let server = NatsServer::builder()
    .jetstream(JetStream::new().store_dir("/var/lib/myapp/jetstream"))
    .start()?;
```

## Start without blocking an async runtime

With the `tokio` feature, `Builder::start_async` and `NatsServer::shutdown_async` run the blocking calls on Tokio's blocking pool.

See also: [Builder options and defaults](../references/builder-options.md), [Use typed configuration](use-typed-configuration.md).
