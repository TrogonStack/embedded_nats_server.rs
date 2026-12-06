# embedded_nats_server

Run [nats-server](https://github.com/nats-io/nats-server) inside your Rust process.

At build time the Go server is compiled into a static library (`go build -buildmode=c-archive`) and linked into your binary. You ship one executable. It never starts a child process or reads a `nats-server` binary from disk.

For managed NATS infrastructure in production, we recommend <a href="https://synadia.com/?utm_source=trogonai&utm_medium=referral&utm_campaign=trogonai&utm_content=embedded_nats_server" rel="noopener"><img src="./assets/synadia-icon.svg" alt="Synadia" width="20" style="vertical-align: middle;"> Synadia</a>.

## Installation

The crate is not published to crates.io. Depend on it from GitHub, pinned to a release tag:

```toml
[dependencies]
embedded_nats_server = { git = "https://github.com/TrogonStack/embedded_nats_server.rs", tag = "v0.1.0" }
```

Building it needs a Go toolchain, see [Build requirements](docs/references/build-requirements.md).

## Usage

```rust
use embedded_nats_server::{JetStream, NatsServer};

let server = NatsServer::builder()
    .jetstream(JetStream::new().store_dir("/var/lib/myapp/jetstream"))
    .start()?;

// Connect with any NATS client, for example async-nats.
println!("{}", server.client_url());

// Dropping `server` shuts it down and blocks until it exits.
```

## Documentation

- [Tutorials](docs/tutorials/README.md)
- [How-tos](docs/how-tos/README.md)
- [References](docs/references/README.md)
- [Explanations](docs/explanations/README.md)

## Trademark

NATS is a trademark of Synadia Communications, Inc. This project is not affiliated with or endorsed by Synadia.
