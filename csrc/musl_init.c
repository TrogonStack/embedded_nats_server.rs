/*
 * Go's c-archive runtime is started by a global constructor that expects the
 * C runtime to pass (argc, argv, envp) to it, as glibc does. musl calls
 * constructors with no arguments, so Go reads garbage and crashes.
 *
 * On musl, build.rs removes Go's constructor from the archive and this file
 * starts the Go runtime instead, with an argv block laid out the way Go
 * expects: argv, NULL, envp, NULL, auxv pairs, AT_NULL.
 */
#include <elf.h>
#include <stdint.h>
#include <stdlib.h>
#include <sys/auxv.h>

extern char **environ;

#if defined(__aarch64__)
extern void _rt0_arm64_linux_lib(int argc, char **argv);
#define GO_RT0 _rt0_arm64_linux_lib
#elif defined(__x86_64__)
extern void _rt0_amd64_linux_lib(int argc, char **argv);
#define GO_RT0 _rt0_amd64_linux_lib
#else
#error "embedded_nats_server: musl support is implemented for x86_64 and aarch64 only"
#endif

static const unsigned long auxv_keys[] = {
    AT_PAGESZ, AT_HWCAP, AT_HWCAP2, AT_RANDOM, AT_SYSINFO_EHDR,
    AT_PHDR,   AT_PHNUM, AT_SECURE, AT_MINSIGSTKSZ,
};

__attribute__((constructor)) static void embedded_nats_server_start_go_runtime(void) {
    size_t envc = 0;
    while (environ != NULL && environ[envc] != NULL) {
        envc++;
    }
    size_t nkeys = sizeof(auxv_keys) / sizeof(auxv_keys[0]);
    /* Intentionally never freed: Go keeps pointers into argv and envp. */
    uintptr_t *block = calloc(2 + envc + 1 + 2 * nkeys + 2, sizeof(uintptr_t));
    if (block == NULL) {
        abort();
    }
    size_t i = 0;
    block[i++] = (uintptr_t) "embedded_nats_server";
    block[i++] = 0;
    for (size_t e = 0; e < envc; e++) {
        block[i++] = (uintptr_t)environ[e];
    }
    block[i++] = 0;
    for (size_t k = 0; k < nkeys; k++) {
        unsigned long value = getauxval(auxv_keys[k]);
        if (value == 0 && auxv_keys[k] != AT_SECURE) {
            continue;
        }
        block[i++] = auxv_keys[k];
        block[i++] = value;
    }
    block[i++] = AT_NULL;
    block[i++] = 0;
    GO_RT0(1, (char **)block);
}
