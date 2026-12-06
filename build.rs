use std::env;
use std::path::PathBuf;
use std::process::Command;

fn main() {
    let manifest_dir = PathBuf::from(env::var("CARGO_MANIFEST_DIR").unwrap());
    let out_dir = PathBuf::from(env::var("OUT_DIR").unwrap());
    let go_dir = manifest_dir.join("go");
    let target = env::var("TARGET").unwrap();
    let target_env_key = target.replace('-', "_");

    for file in ["main.go", "go.mod", "go.sum", "vendor/modules.txt"] {
        println!("cargo:rerun-if-changed={}", go_dir.join(file).display());
    }
    println!("cargo:rerun-if-changed=csrc/musl_init.c");
    println!("cargo:rerun-if-env-changed=EMBEDDED_NATS_SERVER_OBJCOPY");
    for var in [
        "EMBEDDED_NATS_SERVER_GO".to_string(),
        "DOCS_RS".to_string(),
        "CC".to_string(),
        "TARGET_CC".to_string(),
        format!("CC_{target}"),
        format!("CC_{target_env_key}"),
    ] {
        println!("cargo:rerun-if-env-changed={var}");
    }

    // docs.rs has no Go toolchain and rustdoc does not link.
    if env::var_os("DOCS_RS").is_some() {
        return;
    }

    let target_os = env::var("CARGO_CFG_TARGET_OS").unwrap();
    let target_arch = env::var("CARGO_CFG_TARGET_ARCH").unwrap();
    let goos = match target_os.as_str() {
        "macos" => "darwin",
        other => other,
    };
    let little_endian = env::var("CARGO_CFG_TARGET_ENDIAN").as_deref() == Ok("little");
    let goarch = match target_arch.as_str() {
        "x86_64" => "amd64",
        "aarch64" => "arm64",
        "x86" => "386",
        "loongarch64" => "loong64",
        "powerpc64" if little_endian => "ppc64le",
        "powerpc64" => "ppc64",
        other => other,
    };
    // Go defaults GOARM to 7 when cross compiling, which would be wrong for
    // ARMv6 targets such as `arm-unknown-linux-gnueabihf`.
    let goarm = (goarch == "arm").then(|| {
        let triple_arch = target.split('-').next().unwrap_or("");
        match triple_arch {
            a if a.starts_with("armv7") || a.starts_with("thumbv7") => "7",
            a if a.starts_with("armv5") => "5",
            _ => "6",
        }
    });

    let go = env::var("EMBEDDED_NATS_SERVER_GO").unwrap_or_else(|_| "go".to_string());
    let lib = out_dir.join("libnatsserver.a");

    let mut cmd = Command::new(&go);
    cmd.current_dir(&go_dir)
        .env("CGO_ENABLED", "1")
        .env("GOOS", goos)
        .env("GOARCH", goarch)
        // Vendored sources: no network access at build time.
        .env("GOFLAGS", "-mod=vendor")
        .env("GOTOOLCHAIN", "local");

    // Use the same C compiler Cargo would use for this target, so cross builds work.
    let host = env::var("HOST").unwrap();
    let cc = [format!("CC_{target}"), format!("CC_{target_env_key}")]
        .into_iter()
        .chain((host != target).then(|| "TARGET_CC".to_string()))
        .chain(["CC".to_string()])
        .find_map(|key| env::var(key).ok());
    if let Some(cc) = cc {
        cmd.env("CC", cc);
    }

    if let Some(goarm) = goarm {
        cmd.env("GOARM", goarm);
    }

    cmd.arg("build");
    if target_os == "linux" {
        // Pure-Go DNS resolver and user lookup: no calls into libc NSS, which
        // would otherwise load glibc shared objects at runtime in static builds.
        cmd.arg("-tags=netgo,osusergo");
    }
    let status = cmd
        .args(["-buildmode=c-archive", "-trimpath", "-ldflags=-s -w", "-o"])
        .arg(&lib)
        .arg(".")
        .status()
        .unwrap_or_else(|e| panic!("failed to run `{go}` (install Go 1.26+ or set EMBEDDED_NATS_SERVER_GO): {e}"));
    assert!(status.success(), "go build of nats-server c-archive failed");

    if target_os == "linux" && env::var("CARGO_CFG_TARGET_ENV").as_deref() == Ok("musl") {
        patch_for_musl(&lib, &out_dir, goarch);
    }

    println!("cargo:rustc-link-search=native={}", out_dir.display());
    println!("cargo:rustc-link-lib=static=natsserver");

    match target_os.as_str() {
        "macos" | "ios" => {
            println!("cargo:rustc-link-lib=framework=CoreFoundation");
            println!("cargo:rustc-link-lib=framework=Security");
            println!("cargo:rustc-link-lib=resolv");
        }
        "linux" | "android" => {
            println!("cargo:rustc-link-lib=pthread");
            println!("cargo:rustc-link-lib=dl");
            println!("cargo:rustc-link-lib=m");
            println!("cargo:rustc-link-lib=resolv");
        }
        "windows" => {
            for lib in ["ws2_32", "winmm", "ntdll", "userenv", "bcrypt", "advapi32"] {
                println!("cargo:rustc-link-lib={lib}");
            }
        }
        _ => {}
    }
}

/// musl does not pass (argc, argv, envp) to global constructors, which Go's
/// c-archive startup requires. Remove Go's constructor from the archive and
/// start the runtime from `csrc/musl_init.c` instead.
fn patch_for_musl(lib: &std::path::Path, out_dir: &std::path::Path, goarch: &str) {
    let entry = format!("_rt0_{goarch}_linux_lib");
    let work = out_dir.join("musl-patch");
    let _ = std::fs::remove_dir_all(&work);
    std::fs::create_dir_all(&work).unwrap();

    let ar = cc::Build::new().get_archiver();
    let ar_program = ar.get_program().to_owned();
    let objcopy = env::var("EMBEDDED_NATS_SERVER_OBJCOPY").unwrap_or_else(|_| "objcopy".to_string());

    let run = |mut cmd: Command, what: &str| {
        let status = cmd.status().unwrap_or_else(|e| panic!("failed to run {what}: {e}"));
        assert!(status.success(), "{what} failed");
    };

    let mut extract = Command::new(&ar_program);
    extract.current_dir(&work).arg("x").arg(lib).arg("go.o");
    run(extract, "ar x go.o");

    let mut strip_ctor = Command::new(&objcopy);
    strip_ctor
        .current_dir(&work)
        .arg(format!("--globalize-symbol={entry}"))
        .args(["--remove-section=.init_array", "--remove-section=.rela.init_array"])
        .arg("go.o");
    run(
        strip_ctor,
        "objcopy (set EMBEDDED_NATS_SERVER_OBJCOPY for cross builds)",
    );

    let mut replace = Command::new(&ar_program);
    replace.current_dir(&work).arg("r").arg(lib).arg("go.o");
    run(replace, "ar r go.o");

    // Nothing references this object, so it must be linked whole or the
    // constructor would be dropped.
    cc::Build::new()
        .file("csrc/musl_init.c")
        .cargo_metadata(false)
        .compile("natsmuslinit");
    println!("cargo:rustc-link-lib=static:+whole-archive=natsmuslinit");
}
