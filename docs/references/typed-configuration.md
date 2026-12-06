# Typed configuration and precedence

Every key the nats-server config parser reads has a typed field in `embedded_nats_server::config::Config`. Pass it with `Builder::options`.

## Field rules

- Every field is optional and an unset field is omitted.
- Durations are `std::time::Duration`, sizes are `Size`.
- Strings are quoted and escaped.
- Runtime objects and callbacks are not configuration and have no field. TLS is configured through the `tls` block.
- Fields use the spelling from the nats-server documentation (for example `leafnodes`, `store_dir`, `max_memory_store`, `password`). Other spellings the parser accepts are listed in each field's doc comment.
- Some keys accept several shapes in nats-server (for example `jetstream: enabled`, `ocsp: true` or the list form of `accounts`). The typed config covers the block form. Use `config(...)` for the rest, or `Value` for free form entries.
- Logging, signal handling and process exit stay under this crate's control whatever the config says.

## Precedence

Lowest to highest:

1. Raw text from `config(...)`.
1. The typed `Config` from `options(...)`. A top level key set there replaces the same key in the raw text wholesale (blocks are replaced, not merged), and only identical key spellings match, so an alias in raw text is a different key.
1. The dedicated setters (`host`, `port`, `server_name`, `jetstream`, `token`, `user_password`, `max_payload`, `debug`, `trace`).

See [Use typed configuration](../how-tos/use-typed-configuration.md).
