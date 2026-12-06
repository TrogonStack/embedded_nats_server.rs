// Package defaults snapshots the nats-server option defaults, so a nats-server
// upgrade that changes a default shows up as a reviewable golden file diff.
package defaults

import (
	"bytes"
	"flag"
	"fmt"
	"os"
	"reflect"
	"testing"
	"time"

	"github.com/nats-io/nats-server/v2/server"
)

var update = flag.Bool("update", false, "rewrite the golden file")

const golden = "../testdata/options_defaults.golden"

// snapshot builds a server from empty options, which is where nats-server
// applies its baseline defaults in place, and dumps the exported scalar
// fields. The server is never started.
func snapshot(t *testing.T) []byte {
	t.Helper()
	opts := &server.Options{NoLog: true, NoSigs: true}
	if _, err := server.NewServer(opts); err != nil {
		t.Fatal(err)
	}
	var buf bytes.Buffer
	v := reflect.ValueOf(opts).Elem()
	for i := 0; i < v.NumField(); i++ {
		f := v.Type().Field(i)
		if !f.IsExported() {
			continue
		}
		if s, ok := describe(v.Field(i)); ok {
			fmt.Fprintf(&buf, "%s = %s\n", f.Name, s)
		}
	}
	return buf.Bytes()
}

// describe renders scalars, durations and slices of scalars. Runtime objects,
// callbacks and structs are skipped: they are not config.
func describe(v reflect.Value) (string, bool) {
	if v.Type() == reflect.TypeOf(time.Duration(0)) {
		return time.Duration(v.Int()).String(), true
	}
	switch v.Kind() {
	case reflect.Bool, reflect.Int, reflect.Int8, reflect.Int16, reflect.Int32, reflect.Int64,
		reflect.Uint, reflect.Uint8, reflect.Uint16, reflect.Uint32, reflect.Uint64, reflect.Float32, reflect.Float64:
		return fmt.Sprintf("%v", v.Interface()), true
	case reflect.String:
		return fmt.Sprintf("%q", v.String()), true
	case reflect.Slice:
		switch v.Type().Elem().Kind() {
		case reflect.String, reflect.Bool, reflect.Int, reflect.Int64, reflect.Uint8:
			return fmt.Sprintf("%v", v.Interface()), true
		}
	}
	return "", false
}

func TestOptionDefaultsGolden(t *testing.T) {
	got := snapshot(t)
	if *update {
		if err := os.WriteFile(golden, got, 0o644); err != nil {
			t.Fatal(err)
		}
		return
	}
	want, err := os.ReadFile(golden)
	if err != nil {
		t.Fatalf("%v; create it with: go test ./defaults -update", err)
	}
	if !bytes.Equal(got, want) {
		t.Errorf("option defaults changed; review and run: go test ./defaults -update\n--- got ---\n%s", got)
	}
}
