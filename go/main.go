// Package main is compiled with -buildmode=c-archive and linked into the Rust
// crate. It exposes a small C ABI over nats-server so the server runs inside
// the host process with no external binary.
package main

/*
#include <stddef.h>
#include <stdint.h>
#include <stdlib.h>

typedef void (*nats_log_cb)(uint64_t server, int32_t level, const char *msg, size_t len);

static nats_log_cb log_cb = NULL;

static void set_log_cb(nats_log_cb cb) { log_cb = cb; }

static void emit_log(uint64_t server, int32_t level, const char *msg, size_t len) {
	if (log_cb != NULL) {
		log_cb(server, level, msg, len);
	}
}
*/
import "C"

import (
	"encoding/json"
	"errors"
	"fmt"
	"runtime/debug"
	"strings"
	"sync"
	"sync/atomic"
	"time"
	"unsafe"

	"github.com/nats-io/nats-server/v2/server"
)

// Log levels shared with the Rust side.
const (
	levelFatal int32 = iota
	levelError
	levelWarn
	levelNotice
	levelDebug
	levelTrace
)

type config struct {
	Config         string     `json:"config,omitempty"`
	TypedConfig    string     `json:"typed_config,omitempty"`
	Host           *string    `json:"host,omitempty"`
	Port           *int       `json:"port,omitempty"`
	ServerName     *string    `json:"server_name,omitempty"`
	JetStream      *jetstream `json:"jetstream,omitempty"`
	Debug          *bool      `json:"debug,omitempty"`
	Trace          *bool      `json:"trace,omitempty"`
	MaxPayload     *int32     `json:"max_payload,omitempty"`
	Token          *string    `json:"token,omitempty"`
	Username       *string    `json:"username,omitempty"`
	Password       *string    `json:"password,omitempty"`
	ReadyTimeoutMs int64      `json:"ready_timeout_ms"`
	// Highest level forwarded to the host; lower-priority levels are not formatted.
	LogLevel int32 `json:"log_level"`
}

type jetstream struct {
	StoreDir  *string `json:"store_dir,omitempty"`
	MaxMemory *int64  `json:"max_memory,omitempty"`
	MaxStore  *int64  `json:"max_store,omitempty"`
}

type entry struct {
	id       uint64
	s        *server.Server
	maxLevel int32
	fatal    atomic.Pointer[string]
}

func (e *entry) fatalErr() string {
	if p := e.fatal.Load(); p != nil {
		return *p
	}
	return ""
}

// logger forwards nats-server logs to the host. It never exits the process:
// a fatal log records the error and shuts down only this server.
type logger struct{ e *entry }

func (l logger) emit(level int32, format string, v []any) {
	if level > l.e.maxLevel {
		return
	}
	msg := fmt.Sprintf(format, v...)
	if len(msg) == 0 {
		return
	}
	// The pointer is only borrowed for the duration of the call (cgo rules allow
	// passing Go memory that holds no Go pointers).
	C.emit_log(C.uint64_t(l.e.id), C.int32_t(level),
		(*C.char)(unsafe.Pointer(unsafe.StringData(msg))), C.size_t(len(msg)))
}

func (l logger) Noticef(format string, v ...any) { l.emit(levelNotice, format, v) }
func (l logger) Warnf(format string, v ...any)   { l.emit(levelWarn, format, v) }
func (l logger) Errorf(format string, v ...any)  { l.emit(levelError, format, v) }
func (l logger) Debugf(format string, v ...any)  { l.emit(levelDebug, format, v) }
func (l logger) Tracef(format string, v ...any)  { l.emit(levelTrace, format, v) }

func (l logger) Fatalf(format string, v ...any) {
	msg := fmt.Sprintf(format, v...)
	if l.e.fatal.CompareAndSwap(nil, &msg) {
		if s := l.e.s; s != nil {
			go s.Shutdown()
		}
	}
	l.emit(levelFatal, "%s", []any{msg})
}

var (
	mu      sync.Mutex
	nextID  uint64 = 1
	servers        = map[uint64]*entry{}
)

func buildOptions(cfg *config) (*server.Options, error) {
	opts := &server.Options{}
	// Raw text first, typed text last: a top-level key in the typed text
	// replaces the same key from the raw text.
	if text := cfg.Config + "\n" + cfg.TypedConfig; strings.TrimSpace(text) != "" {
		if err := opts.ProcessConfigString(text); err != nil {
			return nil, fmt.Errorf("invalid config: %w", err)
		}
	}
	if cfg.Host != nil {
		opts.Host = *cfg.Host
	}
	if cfg.Port != nil {
		opts.Port = *cfg.Port
	}
	if cfg.ServerName != nil {
		opts.ServerName = *cfg.ServerName
	}
	if js := cfg.JetStream; js != nil {
		opts.JetStream = true
		if js.StoreDir != nil {
			opts.StoreDir = *js.StoreDir
		}
		if js.MaxMemory != nil {
			opts.JetStreamMaxMemory = *js.MaxMemory
		}
		if js.MaxStore != nil {
			opts.JetStreamMaxStore = *js.MaxStore
		}
	}
	if cfg.MaxPayload != nil {
		opts.MaxPayload = *cfg.MaxPayload
	}
	if cfg.Token != nil {
		opts.Authorization = *cfg.Token
	}
	if cfg.Username != nil {
		opts.Username = *cfg.Username
	}
	if cfg.Password != nil {
		opts.Password = *cfg.Password
	}
	if cfg.Debug != nil {
		opts.Debug = *cfg.Debug
	}
	if cfg.Trace != nil {
		opts.Trace = *cfg.Trace
	}
	// Logging goes through our logger only; never the built-in stderr/file logger.
	opts.NoLog = true
	// Never install signal handlers in the host process.
	opts.NoSigs = true
	return opts, nil
}

func unregister(id uint64) *entry {
	mu.Lock()
	defer mu.Unlock()
	e := servers[id]
	delete(servers, id)
	return e
}

func stop(s *server.Server) {
	s.Shutdown()
	s.WaitForShutdown()
}

func start(raw string) (id uint64, err error) {
	defer func() {
		if r := recover(); r != nil {
			err = fmt.Errorf("nats-server panicked during start: %v", r)
		}
	}()

	cfg := &config{}
	if err := json.Unmarshal([]byte(raw), cfg); err != nil {
		return 0, fmt.Errorf("invalid options payload: %w", err)
	}
	opts, err := buildOptions(cfg)
	if err != nil {
		return 0, err
	}
	s, err := server.NewServer(opts)
	if err != nil {
		return 0, err
	}

	mu.Lock()
	e := &entry{id: nextID, s: s, maxLevel: cfg.LogLevel}
	nextID++
	servers[e.id] = e
	mu.Unlock()

	s.SetLoggerV2(logger{e}, opts.Debug, opts.Trace, false)
	go s.Start()

	timeout := time.Duration(cfg.ReadyTimeoutMs) * time.Millisecond
	if timeout <= 0 {
		timeout = 10 * time.Second
	}
	deadline := time.Now().Add(timeout)
	for {
		if f := e.fatalErr(); f != "" {
			unregister(e.id)
			stop(s)
			return 0, errors.New(f)
		}
		if s.ReadyForConnections(25 * time.Millisecond) {
			break
		}
		if time.Now().After(deadline) {
			unregister(e.id)
			stop(s)
			return 0, errors.New("nats-server not ready for connections before timeout")
		}
	}
	return e.id, nil
}

func lookup(h C.uint64_t) *entry {
	mu.Lock()
	defer mu.Unlock()
	return servers[uint64(h)]
}

// nats_set_log_callback registers the process-wide log sink. Call it before
// starting any server.
//
//export nats_set_log_callback
func nats_set_log_callback(cb C.nats_log_cb) {
	C.set_log_cb(cb)
}

// nats_server_start starts a server from a JSON options payload. On success it
// writes the handle to out and returns NULL. On failure it returns an error
// message that the caller must free with nats_string_free.
//
//export nats_server_start
func nats_server_start(opts *C.char, out *C.uint64_t) *C.char {
	id, err := start(C.GoString(opts))
	if err != nil {
		return C.CString(err.Error())
	}
	*out = C.uint64_t(id)
	return nil
}

// nats_server_client_url returns the client URL, or NULL for an unknown handle.
// The caller must free the result with nats_string_free.
//
//export nats_server_client_url
func nats_server_client_url(h C.uint64_t) *C.char {
	e := lookup(h)
	if e == nil {
		return nil
	}
	return C.CString(e.s.ClientURL())
}

//export nats_server_is_running
func nats_server_is_running(h C.uint64_t) C.int {
	e := lookup(h)
	if e != nil && e.fatalErr() == "" && e.s.Running() {
		return 1
	}
	return 0
}

// nats_server_fatal_error returns the fatal error that stopped the server, or
// NULL. The caller must free the result with nats_string_free.
//
//export nats_server_fatal_error
func nats_server_fatal_error(h C.uint64_t) *C.char {
	e := lookup(h)
	if e == nil {
		return nil
	}
	if f := e.fatalErr(); f != "" {
		return C.CString(f)
	}
	return nil
}

// nats_server_shutdown stops the server, waits for it to exit, and releases
// the handle. Unknown handles are ignored.
//
//export nats_server_shutdown
func nats_server_shutdown(h C.uint64_t) {
	if e := unregister(uint64(h)); e != nil {
		stop(e.s)
	}
}

// nats_set_memory_limit sets the Go runtime soft memory limit for the whole
// process and returns the previous limit. A negative value only reads it.
//
//export nats_set_memory_limit
func nats_set_memory_limit(limit C.int64_t) C.int64_t {
	return C.int64_t(debug.SetMemoryLimit(int64(limit)))
}

//export nats_string_free
func nats_string_free(p *C.char) {
	C.free(unsafe.Pointer(p))
}

func main() {}
