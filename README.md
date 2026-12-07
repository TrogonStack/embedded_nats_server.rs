# embedded_nats_server

Run [nats-server](https://github.com/nats-io/nats-server) inside your Rust process.

At build time the Go server is compiled into a static library (`go build -buildmode=c-archive`) and linked into your binary. You ship one executable. It never starts a child process or reads a `nats-server` binary from disk.

For managed NATS infrastructure in production, we recommend <img src="./assets/synadia-icon.svg" alt="Synadia" width="20" align="absmiddle"> <a href="https://synadia.com/?utm_source=trogonai&utm_medium=referral&utm_campaign=trogonai&utm_content=embedded_nats_server" rel="noopener">Synadia</a>.

## Installation

The crate is published to the [TrogonStack registry](https://github.com/TrogonStack/cargo-registry), not crates.io. Register it once in `.cargo/config.toml`:

```toml
[registries.trogonstack]
index = "sparse+https://trogonstack.github.io/cargo-registry/"
```

Then add the dependency:

<!-- x-release-please-start-version -->
```toml
[dependencies]
embedded_nats_server = { version = "0.1.0", registry = "trogonstack" }
```
<!-- x-release-please-end -->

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
