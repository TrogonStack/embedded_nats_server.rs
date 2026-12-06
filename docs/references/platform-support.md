# Platform support

Go's `c-archive` mode decides what can work. Every platform nats-server releases for is covered, except where Go cannot build a c-archive.

| Platform | Status |
| --- | --- |
| Linux x86_64, aarch64 (glibc) | Tested in CI on native runners, including `+crt-static` |
| Linux x86_64, aarch64 (musl) | Tested in CI on native runners, dynamic and `+crt-static` |
| macOS x86_64, aarch64 | Tested in CI on native runners |
| Windows x86_64 (`x86_64-pc-windows-gnu`) | Tested in CI with MSYS2 MinGW |
| Linux i686, armv7, powerpc64le, s390x, riscv64 (glibc) | Tested in CI under qemu-user with a cross gcc |
| Linux armv6 (`arm-unknown-linux-gnueabihf`), loongarch64 (glibc) | Experimental, built in CI under qemu-user, failures allowed |
| Windows i686 (`i686-pc-windows-gnu`), aarch64 (`aarch64-pc-windows-gnullvm`) | Experimental, failures allowed in CI |
| FreeBSD x86_64 | Experimental, built and tested in a CI VM, failures allowed |
| Linux mips64le | Unsupported: nats-server releases it, but Go has no `c-archive` support there |
| Windows MSVC targets (`*-pc-windows-msvc`) | Unsupported: Go's `c-archive` needs a GNU C toolchain |
| Other platforms | Unsupported: Go has no `c-archive` support, or nats-server does not release for them |

Cross builds need Go 1.26 or newer and a C compiler for the target, selected as described in [Build requirements](build-requirements.md). For 32-bit ARM, `build.rs` sets `GOARM` from the target triple (`armv7*` is 7, other `arm*` is 6).
