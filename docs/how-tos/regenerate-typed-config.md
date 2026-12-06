# Regenerate the typed configuration after a nats-server bump

The typed config is generated from the config parser of the vendored nats-server. A bump is: update the vendored module, then

```sh
cd go
go run ./cmd/gen-config   # rewrites src/config/generated.rs and go/testdata/config_keys.txt
go test ./defaults -update   # only if the defaults golden changed on purpose
```

and review the diff.

## The generator reports an unclassified key

The generator exits non-zero and lists the keys when it meets a key it cannot classify. Add each one to the override table in `go/cmd/gen-config/tables.go`.

## CI

CI fails if the generated files are stale.
