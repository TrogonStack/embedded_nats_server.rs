# Build a fully static musl binary

musl targets are supported on aarch64 and x86_64, including fully static builds (`-C target-feature=+crt-static`). The result is a single `static-pie` ELF that runs in an empty `scratch` container.

1. Build for a musl target with `-C target-feature=+crt-static`.
1. Make sure `objcopy` (binutils) is available. For cross builds, set `EMBEDDED_NATS_SERVER_OBJCOPY`.

See [Static linking on musl](../explanations/musl.md) for why `objcopy` is needed, and [Cross compile](cross-compile.md) for the C compiler setup.
