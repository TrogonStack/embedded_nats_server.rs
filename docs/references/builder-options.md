# Builder options and defaults

Builder options: `host`, `port`, `random_port`, `server_name`, `jetstream`, `token`, `user_password`, `max_payload`, `debug`, `trace`, `ready_timeout`.

- Every option left unset uses the nats-server default.
- The server listens on `0.0.0.0:4222`.
- JetStream is off unless a `JetStream` value is passed. Without `store_dir`, its data goes to `nats/jetstream` under the system temp directory.
- With the `tokio` feature, `Builder::start_async` and `NatsServer::shutdown_async` run the blocking calls on Tokio's blocking pool.
- Dropping the `NatsServer` shuts it down and blocks until it exits.
- `JetStream` setters include `store_dir`, `max_memory` and `max_store`.
- `embedded_nats_server::set_go_memory_limit` sets the process-wide Go memory limit.

See [Configure the server and JetStream](../how-tos/configure-server.md).
