# How typed configuration works

The config renders to nats-server's native config text and is loaded by the same parser as `nats-server -c`, so defaults and validation are nats-server's.

The typed config is generated from the config parser of the vendored nats-server, which keeps it in step with the server. That is why a nats-server bump requires regeneration and why CI fails if the generated files are stale.

See [Typed configuration and precedence](../references/typed-configuration.md) and [Regenerate the typed configuration](../how-tos/regenerate-typed-config.md).
