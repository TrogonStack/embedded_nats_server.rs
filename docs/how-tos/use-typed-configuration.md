# Use typed configuration

Pass a typed `Config` with `Builder::options`:

```rust
use std::time::Duration;
use embedded_nats_server::NatsServer;
use embedded_nats_server::config::{Config, JetStreamConfig, Size};

let server = NatsServer::builder()
    .options(
        Config::new()
            .host("127.0.0.1")
            .port(-1)
            .ping_interval(Duration::from_secs(30))
            .jetstream(JetStreamConfig::new().max_file_store(Size::gib(10))),
    )
    .start()?;
```

## Use a feature the typed config cannot express

For anything the typed config cannot express, pass native config text with `config(...)`. Some keys accept several shapes in nats-server (for example `jetstream: enabled`, `ocsp: true` or the list form of `accounts`); the typed config covers the block form, so use `config(...)` for the rest, or `Value` for free form entries.

Mixing raw text, typed config and dedicated setters follows a fixed order, see [Typed configuration and precedence](../references/typed-configuration.md).

See also: [How typed configuration works](../explanations/typed-configuration.md).
