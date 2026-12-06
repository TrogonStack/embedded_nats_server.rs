// Command gen-config generates Rust config types from the config parser
// of the vendored nats-server. Run it from the go directory:
//
//	go run ./cmd/gen-config
package main

import (
	"flag"
	"fmt"
	"os"
)

func main() {
	var (
		serverDir = flag.String("server", "vendor/github.com/nats-io/nats-server/v2/server", "nats-server package directory")
		rustOut   = flag.String("rust", "../src/config/generated.rs", "generated Rust file")
		manifest  = flag.String("manifest", "testdata/config_keys.txt", "key manifest snapshot")
		modules   = flag.String("modules", "vendor/modules.txt", "vendor/modules.txt, used for the version header")
	)
	flag.Parse()

	out, err := generate(*serverDir, *modules)
	if err != nil {
		fmt.Fprintln(os.Stderr, "gen-config:", err)
		os.Exit(1)
	}
	for path, data := range map[string][]byte{*rustOut: out.rust, *manifest: out.manifest} {
		if err := os.WriteFile(path, data, 0o644); err != nil {
			fmt.Fprintln(os.Stderr, "gen-config:", err)
			os.Exit(1)
		}
	}
	fmt.Fprint(os.Stderr, out.summary)
}
