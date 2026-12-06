package main

import (
	"bytes"
	"os"
	"path/filepath"
	"strings"
	"testing"
)

const (
	testServerDir = "../../vendor/github.com/nats-io/nats-server/v2/server"
	testModules   = "../../vendor/modules.txt"
	testRustFile  = "../../../src/config/generated.rs"
	testManifest  = "../../testdata/config_keys.txt"
)

// TestGeneratedFilesAreUpToDate fails when the vendored nats-server changed
// without regenerating. Fix with: cd go && go run ./cmd/gen-config
func TestGeneratedFilesAreUpToDate(t *testing.T) {
	out, err := generate(testServerDir, testModules)
	if err != nil {
		t.Fatal(err)
	}
	for _, c := range []struct {
		path string
		want []byte
	}{{testRustFile, out.rust}, {testManifest, out.manifest}} {
		got, err := os.ReadFile(c.path)
		if err != nil {
			t.Fatal(err)
		}
		if !bytes.Equal(got, c.want) {
			t.Errorf("%s is stale; run `cd go && go run ./cmd/gen-config` and review the diff", c.path)
		}
	}
}

func TestGenerationIsDeterministic(t *testing.T) {
	a, err := generate(testServerDir, testModules)
	if err != nil {
		t.Fatal(err)
	}
	b, err := generate(testServerDir, testModules)
	if err != nil {
		t.Fatal(err)
	}
	if !bytes.Equal(a.rust, b.rust) || !bytes.Equal(a.manifest, b.manifest) {
		t.Fatal("two runs produced different output")
	}
}

// copyServer copies the vendored server package into a temp dir, applying
// edit to opts.go.
func copyServer(t *testing.T, edit func(string) string) string {
	t.Helper()
	dst := t.TempDir()
	entries, err := os.ReadDir(testServerDir)
	if err != nil {
		t.Fatal(err)
	}
	for _, e := range entries {
		if e.IsDir() || !strings.HasSuffix(e.Name(), ".go") {
			continue
		}
		data, err := os.ReadFile(filepath.Join(testServerDir, e.Name()))
		if err != nil {
			t.Fatal(err)
		}
		if e.Name() == "opts.go" {
			data = []byte(edit(string(data)))
		}
		if err := os.WriteFile(filepath.Join(dst, e.Name()), data, 0o644); err != nil {
			t.Fatal(err)
		}
	}
	return dst
}

func TestUnclassifiedKeyFailsGeneration(t *testing.T) {
	const anchor = "\tcase \"server_name\":\n"
	dir := copyServer(t, func(src string) string {
		if !strings.Contains(src, anchor) {
			t.Fatal("anchor not found in opts.go")
		}
		return strings.Replace(src, anchor,
			"\tcase \"brand_new_key\":\n\t\t_ = v\n"+anchor, 1)
	})
	_, err := generate(dir, testModules)
	if err == nil {
		t.Fatal("expected generation to fail for an unclassified key")
	}
	if !strings.Contains(err.Error(), "brand_new_key") {
		t.Fatalf("error does not name the key: %v", err)
	}
}

func TestNewTypedKeyIsPickedUp(t *testing.T) {
	const anchor = "\tcase \"server_name\":\n"
	dir := copyServer(t, func(src string) string {
		return strings.Replace(src, anchor,
			"\tcase \"brand_new_key\":\n\t\t_ = v.(bool)\n"+anchor, 1)
	})
	out, err := generate(dir, testModules)
	if err != nil {
		t.Fatal(err)
	}
	if !strings.Contains(string(out.rust), "pub brand_new_key: Option<bool>") {
		t.Fatal("new bool key was not generated")
	}
}

func TestStalePreferredEntryFailsGeneration(t *testing.T) {
	preferred["processConfigFileLine.no_such_key"] = "whatever"
	defer delete(preferred, "processConfigFileLine.no_such_key")
	_, err := generate(testServerDir, testModules)
	if err == nil || !strings.Contains(err.Error(), "no_such_key") {
		t.Fatalf("expected a stale preferred error, got %v", err)
	}
}

func TestPreferredSpellingIsCanonical(t *testing.T) {
	out, err := generate(testServerDir, testModules)
	if err != nil {
		t.Fatal(err)
	}
	for _, want := range []string{
		"pub leafnodes: Option<LeafNodes>",
		"pub publish: Option<SubjectPermission>",
		"pub store_dir: Option<String>",
	} {
		if !strings.Contains(string(out.rust), want) {
			t.Errorf("generated Rust lacks %q", want)
		}
	}
}
