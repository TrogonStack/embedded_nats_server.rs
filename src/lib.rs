//! Run [nats-server](https://github.com/nats-io/nats-server) inside your Rust
//! process.
//!
//! The Go server is compiled to a static library at build time and linked into
//! your binary, so there is no external `nats-server` executable and no child
//! process.
//!
//! ```no_run
//! use embedded_nats_server::{JetStream, NatsServer};
//!
//! let server = NatsServer::builder()
//!     .jetstream(JetStream::new().store_dir("/var/lib/myapp/jetstream"))
//!     .start()?;
//! println!("connect to {}", server.client_url());
//! // The server shuts down when `server` is dropped.
//! # Ok::<(), embedded_nats_server::Error>(())
//! ```
//!
//! # Logging
//!
//! Server logs are emitted as [`tracing`] events with target `nats_server`.
//! The level filter is read once when a server starts, and levels it excludes
//! are never formatted on the Go side. Install your subscriber before starting
//! servers.
//!
//! # Crash domain
//!
//! The server shares your process. A fatal server error stops only that server
//! and is reported through [`Builder::start`] or [`NatsServer::fatal_error`],
//! but a Go panic inside nats-server aborts the whole process. See the README
//! for the full list of caveats.

use std::ffi::{CStr, CString, c_char, c_int};
use std::fmt;
use std::path::{Path, PathBuf};
use std::sync::Once;
use std::time::Duration;

pub mod config;

use serde::Serialize;
use tracing::level_filters::LevelFilter;

mod ffi {
    use super::{c_char, c_int};

    pub type LogCallback = extern "C" fn(server: u64, level: i32, msg: *const c_char, len: usize);

    unsafe extern "C" {
        pub fn nats_set_log_callback(cb: LogCallback);
        pub fn nats_server_start(opts: *const c_char, out: *mut u64) -> *mut c_char;
        pub fn nats_server_client_url(handle: u64) -> *mut c_char;
        pub fn nats_server_is_running(handle: u64) -> c_int;
        pub fn nats_server_fatal_error(handle: u64) -> *mut c_char;
        pub fn nats_server_shutdown(handle: u64);
        pub fn nats_set_memory_limit(limit: i64) -> i64;
        pub fn nats_string_free(p: *mut c_char);
    }
}

// Must match the level constants in go/main.go.
const LEVEL_OFF: i32 = -1;
const LEVEL_FATAL: i32 = 0;
const LEVEL_ERROR: i32 = 1;
const LEVEL_WARN: i32 = 2;
const LEVEL_NOTICE: i32 = 3;
const LEVEL_DEBUG: i32 = 4;
const LEVEL_TRACE: i32 = 5;

extern "C" fn log_sink(server: u64, level: i32, msg: *const c_char, len: usize) {
    // Never unwind into Go.
    let _ = std::panic::catch_unwind(|| {
        // SAFETY: Go passes a pointer to `len` initialized bytes that stay valid
        // for the duration of this call.
        let bytes = unsafe { std::slice::from_raw_parts(msg.cast::<u8>(), len) };
        let msg = String::from_utf8_lossy(bytes);
        match level {
            LEVEL_FATAL => tracing::error!(target: "nats_server", server, fatal = true, "{msg}"),
            LEVEL_ERROR => tracing::error!(target: "nats_server", server, "{msg}"),
            LEVEL_WARN => tracing::warn!(target: "nats_server", server, "{msg}"),
            LEVEL_NOTICE => tracing::info!(target: "nats_server", server, "{msg}"),
            LEVEL_DEBUG => tracing::debug!(target: "nats_server", server, "{msg}"),
            _ => tracing::trace!(target: "nats_server", server, "{msg}"),
        }
    });
}

fn current_log_level() -> i32 {
    let filter = LevelFilter::current().min(tracing::level_filters::STATIC_MAX_LEVEL);
    match filter.into_level() {
        None => LEVEL_OFF,
        Some(tracing::Level::ERROR) => LEVEL_ERROR,
        Some(tracing::Level::WARN) => LEVEL_WARN,
        Some(tracing::Level::INFO) => LEVEL_NOTICE,
        Some(tracing::Level::DEBUG) => LEVEL_DEBUG,
        Some(tracing::Level::TRACE) => LEVEL_TRACE,
    }
}

/// Takes ownership of a string allocated by the Go side.
///
/// # Safety
/// `p` must be null or a pointer returned by the Go side that was not freed yet.
unsafe fn take_go_string(p: *mut c_char) -> Option<String> {
    if p.is_null() {
        return None;
    }
    // SAFETY: the caller guarantees `p` is a live, NUL-terminated C string from Go.
    let s = unsafe { CStr::from_ptr(p) }.to_string_lossy().into_owned();
    // SAFETY: `p` was allocated with C.CString and is freed exactly once here.
    unsafe { ffi::nats_string_free(p) };
    Some(s)
}

/// Sets the Go runtime soft memory limit in bytes and returns the previous one.
///
/// The limit is process-wide and covers every embedded server. JetStream also
/// caps its default memory budget at this limit. Pass a negative value to read
/// the current limit without changing it.
pub fn set_go_memory_limit(bytes: i64) -> i64 {
    // SAFETY: plain value call with no pointers.
    unsafe { ffi::nats_set_memory_limit(bytes) }
}

/// An error raised while starting the embedded server.
#[derive(Debug, Clone)]
pub struct Error {
    message: String,
}

impl Error {
    fn new(message: impl Into<String>) -> Self {
        Self {
            message: message.into(),
        }
    }
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.message)
    }
}

impl std::error::Error for Error {}

/// JetStream settings. Anything left unset uses the nats-server default.
#[derive(Debug, Clone, Default, Serialize)]
pub struct JetStream {
    store_dir: Option<PathBuf>,
    max_memory: Option<i64>,
    max_store: Option<i64>,
}

impl JetStream {
    /// Enables JetStream with nats-server defaults.
    pub fn new() -> Self {
        Self::default()
    }

    /// Stores JetStream data under `dir`. Without it nats-server uses
    /// `nats/jetstream` under the system temp directory, which every server
    /// in the process without its own `store_dir` shares.
    pub fn store_dir(mut self, dir: impl AsRef<Path>) -> Self {
        self.store_dir = Some(dir.as_ref().to_path_buf());
        self
    }

    /// Caps memory used by memory-backed streams, in bytes. Without it the
    /// server uses 75% of system memory, or of the Go memory limit if lower.
    pub fn max_memory(mut self, bytes: i64) -> Self {
        self.max_memory = Some(bytes);
        self
    }

    /// Caps disk used by file-backed streams, in bytes. Without it the server
    /// uses the free space available under the store directory.
    pub fn max_store(mut self, bytes: i64) -> Self {
        self.max_store = Some(bytes);
        self
    }
}

/// Configures and starts a [`NatsServer`].
///
/// Every option left unset uses the nats-server default: the server listens
/// on `0.0.0.0:4222`, with JetStream off.
#[derive(Debug, Clone, Serialize)]
pub struct Builder {
    #[serde(skip_serializing_if = "String::is_empty")]
    config: String,
    #[serde(skip)]
    options: Option<config::Config>,
    #[serde(skip_serializing_if = "String::is_empty")]
    typed_config: String,
    host: Option<String>,
    port: Option<i32>,
    server_name: Option<String>,
    jetstream: Option<JetStream>,
    debug: Option<bool>,
    trace: Option<bool>,
    max_payload: Option<i32>,
    token: Option<String>,
    username: Option<String>,
    password: Option<String>,
    ready_timeout_ms: u64,
    log_level: i32,
}

impl Default for Builder {
    fn default() -> Self {
        Self {
            config: String::new(),
            options: None,
            typed_config: String::new(),
            host: None,
            port: None,
            server_name: None,
            jetstream: None,
            debug: None,
            trace: None,
            max_payload: None,
            token: None,
            username: None,
            password: None,
            ready_timeout_ms: 10_000,
            log_level: LEVEL_OFF,
        }
    }
}

impl Builder {
    /// Loads a nats-server configuration in the native config format.
    ///
    /// This is the escape hatch for anything [`Builder::options`] cannot
    /// express. See [Precedence](#precedence).
    ///
    /// # Precedence
    ///
    /// From lowest to highest:
    ///
    /// 1. Raw text from [`Builder::config`].
    /// 2. The typed [`config::Config`] from [`Builder::options`]. A top level
    ///    key set there replaces the same key in the raw text wholesale, so a
    ///    block is replaced, not merged. Only identical key spellings are
    ///    matched: an alias such as `leafnodes` in raw text is a different key
    ///    from the canonical `leaf` the typed config renders.
    /// 3. The dedicated builder setters ([`Builder::host`], [`Builder::port`],
    ///    [`Builder::server_name`], [`Builder::jetstream`], [`Builder::token`],
    ///    [`Builder::user_password`], [`Builder::max_payload`],
    ///    [`Builder::debug`], [`Builder::trace`]), the same way `nats-server`
    ///    flags override its config file.
    ///
    /// Logging, signal handling and process exit are always controlled by this
    /// crate, whatever the config says.
    pub fn config(mut self, config: impl Into<String>) -> Self {
        self.config = config.into();
        self
    }

    /// Sets the full typed nats-server configuration.
    ///
    /// The [`config::Config`] is rendered to nats-server's native config text
    /// when the server starts, and loaded by the same parser as `nats-server
    /// -c`. It overrides [`Builder::config`] and is overridden by the
    /// dedicated setters. See [`Builder::config`] for the precedence rules.
    ///
    /// ```no_run
    /// use embedded_nats_server::NatsServer;
    /// use embedded_nats_server::config::{Config, JetStreamConfig, Size};
    ///
    /// let server = NatsServer::builder()
    ///     .options(
    ///         Config::new()
    ///             .host("127.0.0.1")
    ///             .port(-1)
    ///             .jetstream(JetStreamConfig::new().max_memory_store(Size::mib(64))),
    ///     )
    ///     .start()?;
    /// # let _ = server;
    /// # Ok::<(), embedded_nats_server::Error>(())
    /// ```
    pub fn options(mut self, options: config::Config) -> Self {
        self.options = Some(options);
        self
    }

    /// Sets the client listen address. Defaults to `0.0.0.0`.
    pub fn host(mut self, host: impl Into<String>) -> Self {
        self.host = Some(host.into());
        self
    }

    /// Sets the client port. Defaults to 4222.
    pub fn port(mut self, port: u16) -> Self {
        self.port = Some(i32::from(port));
        self
    }

    /// Lets the server pick a free client port, like `nats-server -p -1`.
    /// Read the result from [`NatsServer::client_url`].
    pub fn random_port(mut self) -> Self {
        self.port = Some(-1);
        self
    }

    /// Sets the server name.
    pub fn server_name(mut self, name: impl Into<String>) -> Self {
        self.server_name = Some(name.into());
        self
    }

    /// Enables JetStream.
    pub fn jetstream(mut self, jetstream: JetStream) -> Self {
        self.jetstream = Some(jetstream);
        self
    }

    /// Makes the server produce debug logs. They still pass through your
    /// `tracing` filter.
    pub fn debug(mut self, enabled: bool) -> Self {
        self.debug = Some(enabled);
        self
    }

    /// Makes the server produce protocol trace logs. This is expensive; they
    /// still pass through your `tracing` filter.
    pub fn trace(mut self, enabled: bool) -> Self {
        self.trace = Some(enabled);
        self
    }

    /// Sets the maximum message payload size in bytes.
    pub fn max_payload(mut self, bytes: i32) -> Self {
        self.max_payload = Some(bytes);
        self
    }

    /// Requires clients to authenticate with this token.
    pub fn token(mut self, token: impl Into<String>) -> Self {
        self.token = Some(token.into());
        self
    }

    /// Requires clients to authenticate with this username and password.
    pub fn user_password(mut self, username: impl Into<String>, password: impl Into<String>) -> Self {
        self.username = Some(username.into());
        self.password = Some(password.into());
        self
    }

    /// Sets how long [`Builder::start`] waits for the server to accept
    /// connections. Defaults to 10 seconds.
    pub fn ready_timeout(mut self, timeout: Duration) -> Self {
        self.ready_timeout_ms = u64::try_from(timeout.as_millis()).unwrap_or(u64::MAX);
        self
    }

    /// Starts the server and blocks until it accepts connections or fails.
    ///
    /// This blocks the calling thread; in async code use `start_async` (the
    /// `tokio` feature) or `spawn_blocking`.
    pub fn start(&self) -> Result<NatsServer, Error> {
        static LOG_INIT: Once = Once::new();
        // SAFETY: `log_sink` matches the callback signature and never unwinds.
        LOG_INIT.call_once(|| unsafe { ffi::nats_set_log_callback(log_sink) });

        let mut opts = self.clone();
        opts.log_level = current_log_level();
        if let Some(options) = &self.options {
            opts.typed_config = options.render().map_err(|e| Error::new(e.to_string()))?;
        }
        let payload = serde_json::to_string(&opts).map_err(|e| Error::new(e.to_string()))?;
        let payload = CString::new(payload).map_err(|_| Error::new("options contain a NUL byte"))?;

        let mut handle = 0u64;
        // SAFETY: `payload` is a valid C string for the call and `handle` is a valid out pointer.
        let err = unsafe { ffi::nats_server_start(payload.as_ptr(), &mut handle) };
        // SAFETY: `err` is null or a fresh string from Go.
        if let Some(message) = unsafe { take_go_string(err) } {
            return Err(Error::new(message));
        }

        // SAFETY: `handle` was just registered by a successful start.
        let url = unsafe { take_go_string(ffi::nats_server_client_url(handle)) };
        match url {
            Some(client_url) => Ok(NatsServer { handle, client_url }),
            None => {
                // SAFETY: shutting down a handle we own.
                unsafe { ffi::nats_server_shutdown(handle) };
                Err(Error::new("server started without a client URL"))
            }
        }
    }

    /// Starts the server on Tokio's blocking pool.
    #[cfg(feature = "tokio")]
    pub async fn start_async(&self) -> Result<NatsServer, Error> {
        let builder = self.clone();
        tokio::task::spawn_blocking(move || builder.start())
            .await
            .map_err(|e| Error::new(format!("start task failed: {e}")))?
    }
}

/// A nats-server running inside this process.
///
/// Dropping it shuts the server down and blocks until it exits.
pub struct NatsServer {
    handle: u64,
    client_url: String,
}

impl NatsServer {
    /// Returns a [`Builder`] with default settings.
    pub fn builder() -> Builder {
        Builder::default()
    }

    /// The URL clients use to connect, as nats-server reports it, for example `nats://0.0.0.0:4222`.
    pub fn client_url(&self) -> &str {
        &self.client_url
    }

    /// Reports whether the server is still running.
    pub fn is_running(&self) -> bool {
        // SAFETY: the handle stays registered until drop.
        unsafe { ffi::nats_server_is_running(self.handle) == 1 }
    }

    /// The fatal error that stopped the server after it started, if any.
    pub fn fatal_error(&self) -> Option<String> {
        // SAFETY: the handle stays registered until drop; the result is a fresh Go string.
        unsafe { take_go_string(ffi::nats_server_fatal_error(self.handle)) }
    }

    /// Shuts the server down and blocks until it exits.
    pub fn shutdown(self) {
        drop(self);
    }

    /// Shuts the server down on Tokio's blocking pool.
    #[cfg(feature = "tokio")]
    pub async fn shutdown_async(self) {
        let _ = tokio::task::spawn_blocking(move || drop(self)).await;
    }
}

impl Drop for NatsServer {
    fn drop(&mut self) {
        // SAFETY: the handle is owned by this value and released exactly once.
        unsafe { ffi::nats_server_shutdown(self.handle) };
    }
}

impl fmt::Debug for NatsServer {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("NatsServer")
            .field("client_url", &self.client_url)
            .finish()
    }
}
