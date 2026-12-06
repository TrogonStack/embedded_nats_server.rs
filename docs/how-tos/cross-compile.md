# Cross compile

1. Install Go 1.26 or newer.
1. Provide a C compiler for the target. It is taken from `CC_<target>`, `TARGET_CC` or `CC`.
1. For musl targets, also provide `objcopy`, see [Build a fully static musl binary](build-static-musl.md).

For 32-bit ARM, `build.rs` sets `GOARM` from the target triple (`armv7*` is 7, other `arm*` is 6).

Check [Platform support](../references/platform-support.md) first: not every target can build a c-archive.
