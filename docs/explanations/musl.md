# Static linking on musl

Go's c-archive startup expects the C runtime to pass `argc`, `argv` and `envp` to global constructors. glibc does, musl does not, and unpatched Go crashes at load time.

On musl, `build.rs` removes Go's constructor from the archive with `objcopy` and starts the Go runtime from `csrc/musl_init.c` with a correctly laid out argument block. musl builds therefore need `objcopy` (binutils); set `EMBEDDED_NATS_SERVER_OBJCOPY` for cross builds.

See [Build a fully static musl binary](../how-tos/build-static-musl.md).
