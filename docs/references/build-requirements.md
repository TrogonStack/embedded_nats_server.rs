# Build requirements

- Go 1.26 or newer on `PATH`, or its path in `EMBEDDED_NATS_SERVER_GO`.
- A C compiler for cgo. For cross builds the target compiler is taken from `CC_<target>`, `TARGET_CC` or `CC`.
- No network access: Go dependencies are vendored in `go/vendor`.
- On musl, `objcopy` (binutils). Set `EMBEDDED_NATS_SERVER_OBJCOPY` for cross builds.
- For 32-bit ARM, `build.rs` sets `GOARM` from the target triple (`armv7*` is 7, other `arm*` is 6).

The nats-server version is pinned in `go/go.mod`. The embedded Go runtime adds about 15 to 20 MB to a release binary.

See [Cross compile](../how-tos/cross-compile.md) and [Platform support](platform-support.md).
