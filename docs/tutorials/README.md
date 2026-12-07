# Tutorials

## Run your first embedded server

By the end you will have a nats-server running inside your Rust process and a client URL to connect to.

1. Install a Go toolchain (Go 1.26 or newer) and make sure it is on `PATH`.
1. Register the TrogonStack registry in `.cargo/config.toml`:

   ```toml
   [registries.trogonstack]
   index = "sparse+https://trogonstack.github.io/cargo-registry/"
   ```

1. Add the crate to your `Cargo.toml`:

   <!-- x-release-please-start-version -->
   ```toml
   [dependencies]
   embedded_nats_server = { version = "0.1.0", registry = "trogonstack" }
   ```
   <!-- x-release-please-end -->

1. Start a server with JetStream enabled:

   ```rust
   use embedded_nats_server::{JetStream, NatsServer};

   let server = NatsServer::builder()
       .jetstream(
           JetStream::new().store_dir("/var/lib/myapp/jetstream")
               .max_memory(256 << 20)
               .max_store(10 << 30),
       )
       .start()?;

   // Connect with any NATS client, for example async-nats.
   println!("{}", server.client_url());

   // Dropping `server` shuts it down and blocks until it exits.
   ```

1. Connect any NATS client to the printed URL.

Next steps:

- [Configure the server and JetStream](../how-tos/configure-server.md)
- [How the embedding works](../explanations/how-it-works.md)
- [Build requirements](../references/build-requirements.md)
