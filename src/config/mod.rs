//! Typed nats-server configuration.
//!
//! [`Config`] and the block types it contains are generated from the config
//! parser of the vendored nats-server (see `go/cmd/gen-config`), so every key
//! the parser reads has a field. A [`Config`] renders to nats-server's native
//! config text, and the embedded server loads that text with the same parser
//! `nats-server -c` uses. Defaults, validation and value transforms are
//! therefore exactly nats-server's.
//!
//! Every field is optional. A field left unset is omitted from the rendered
//! text, so nats-server applies its own default.
//!
//! ```
//! use std::time::Duration;
//! use embedded_nats_server::config::{Config, JetStreamConfig, Size};
//!
//! let config = Config::new()
//!     .server_name("example")
//!     .ping_interval(Duration::from_secs(30))
//!     .jetstream(
//!         JetStreamConfig::new()
//!             .store_dir("/var/lib/example/jetstream")
//!             .max_file_store(Size::gib(10)),
//!     );
//! let text = config.render()?;
//! assert!(text.contains("ping_interval: \"30s\""));
//! assert!(text.contains("max_file_store: 10737418240"));
//! # Ok::<(), embedded_nats_server::config::RenderError>(())
//! ```

use std::fmt;
use std::time::Duration;

#[rustfmt::skip]
mod generated;

pub use generated::*;

/// An error raised while rendering a [`Config`] to nats-server config text.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RenderError {
    message: String,
}

impl fmt::Display for RenderError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.message)
    }
}

impl std::error::Error for RenderError {}

/// A size in bytes, rendered as a plain integer.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Default)]
pub struct Size(pub i64);

impl Size {
    /// A size of `n` bytes.
    pub const fn bytes(n: i64) -> Self {
        Self(n)
    }

    /// A size of `n` KiB (1024 bytes).
    pub const fn kib(n: i64) -> Self {
        Self(n.saturating_mul(1 << 10))
    }

    /// A size of `n` MiB.
    pub const fn mib(n: i64) -> Self {
        Self(n.saturating_mul(1 << 20))
    }

    /// A size of `n` GiB.
    pub const fn gib(n: i64) -> Self {
        Self(n.saturating_mul(1 << 30))
    }

    /// A size of `n` TiB.
    pub const fn tib(n: i64) -> Self {
        Self(n.saturating_mul(1 << 40))
    }
}

/// A free form config value, for keys whose shape is not fixed by the parser
/// (maps with user chosen keys, or values that accept several shapes).
#[derive(Debug, Clone, PartialEq)]
pub enum Value {
    /// A boolean.
    Bool(bool),
    /// An integer.
    Int(i64),
    /// A floating point number.
    Float(f64),
    /// A string, always rendered quoted.
    Str(String),
    /// A list.
    List(Vec<Value>),
    /// A map. Keys are always rendered quoted.
    Map(Vec<(String, Value)>),
}

impl From<bool> for Value {
    fn from(v: bool) -> Self {
        Self::Bool(v)
    }
}

impl From<i64> for Value {
    fn from(v: i64) -> Self {
        Self::Int(v)
    }
}

impl From<f64> for Value {
    fn from(v: f64) -> Self {
        Self::Float(v)
    }
}

impl From<&str> for Value {
    fn from(v: &str) -> Self {
        Self::Str(v.to_owned())
    }
}

impl From<String> for Value {
    fn from(v: String) -> Self {
        Self::Str(v)
    }
}

impl<T: Into<Value>> From<Vec<T>> for Value {
    fn from(v: Vec<T>) -> Self {
        Self::List(v.into_iter().map(Into::into).collect())
    }
}

/// A value that renders to config text.
pub(crate) trait ConfigValue {
    fn write(&self, e: &mut Emitter);
}

/// A block of config keys.
pub(crate) trait ConfigBlock {
    fn write_fields(&self, e: &mut Emitter);
}

/// Writes config text.
pub(crate) struct Emitter {
    out: String,
    depth: usize,
    error: Option<RenderError>,
}

impl Emitter {
    fn new() -> Self {
        Self {
            out: String::new(),
            depth: 0,
            error: None,
        }
    }

    fn finish(self) -> Result<String, RenderError> {
        match self.error {
            Some(error) => Err(error),
            None => Ok(self.out),
        }
    }

    fn fail(&mut self, message: String) {
        self.error.get_or_insert(RenderError { message });
    }

    fn indent(&mut self) {
        for _ in 0..self.depth {
            self.out.push_str("  ");
        }
    }

    /// Writes a key generated from the parser, which is always a plain word.
    fn static_key(&mut self, key: &str) {
        debug_assert!(
            !key.is_empty() && key.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_'),
            "generated key {key:?} is not a plain word"
        );
        self.out.push_str(key);
    }

    /// Writes a user chosen key, always quoted. The config lexer has no
    /// escapes in keys, so a key is quoted with whichever quote it does not
    /// contain.
    fn user_key(&mut self, key: &str) {
        let has_control = key.chars().any(|c| c.is_control());
        if key.is_empty() || has_control {
            self.fail(format!("config key {key:?} is empty or contains control characters"));
            return;
        }
        if !key.contains('"') {
            self.out.push('"');
            self.out.push_str(key);
            self.out.push('"');
        } else if !key.contains('\'') {
            self.out.push('\'');
            self.out.push_str(key);
            self.out.push('\'');
        } else {
            self.fail(format!(
                "config key {key:?} contains both kinds of quote, which the config format cannot express"
            ));
        }
    }

    pub(crate) fn string(&mut self, s: &str) {
        self.out.push('"');
        for c in s.chars() {
            match c {
                '\\' => self.out.push_str("\\\\"),
                '"' => self.out.push_str("\\\""),
                '\n' => self.out.push_str("\\n"),
                '\r' => self.out.push_str("\\r"),
                '\t' => self.out.push_str("\\t"),
                c if c.is_ascii_control() => {
                    self.out.push_str(&format!("\\x{:02x}", c as u32));
                }
                c => self.out.push(c),
            }
        }
        self.out.push('"');
    }

    /// Writes `{`, the fields written by `f`, and `}`.
    pub(crate) fn block(&mut self, f: impl FnOnce(&mut Emitter)) {
        self.out.push_str("{\n");
        self.depth += 1;
        f(self);
        self.depth -= 1;
        self.indent();
        self.out.push('}');
    }

    fn list<'a, T: ConfigValue + 'a>(&mut self, items: impl ExactSizeIterator<Item = &'a T>) {
        if items.len() == 0 {
            self.out.push_str("[]");
            return;
        }
        self.out.push_str("[\n");
        self.depth += 1;
        for item in items {
            self.indent();
            item.write(self);
            self.out.push_str(",\n");
        }
        self.depth -= 1;
        self.indent();
        self.out.push(']');
    }

    /// Writes `key: value` when the field is set.
    pub(crate) fn field<T: ConfigValue>(&mut self, key: &str, value: &Option<T>) {
        if let Some(value) = value {
            self.indent();
            self.static_key(key);
            self.out.push_str(": ");
            value.write(self);
            self.out.push('\n');
        }
    }

    /// Writes a block of user named entries when the field is set.
    pub(crate) fn map_field<T: ConfigValue>(&mut self, key: &str, value: &Option<Vec<(String, T)>>) {
        if let Some(entries) = value {
            self.indent();
            self.static_key(key);
            self.out.push_str(": ");
            self.write_entries(entries.iter().map(|(name, value)| (name.as_str(), value)));
            self.out.push('\n');
        }
    }

    fn write_entries<'a, T: ConfigValue + 'a>(&mut self, entries: impl Iterator<Item = (&'a str, &'a T)>) {
        self.block(|e| {
            for (name, value) in entries {
                e.indent();
                e.user_key(name);
                e.out.push_str(": ");
                value.write(e);
                e.out.push('\n');
            }
        });
    }
}

impl ConfigValue for bool {
    fn write(&self, e: &mut Emitter) {
        e.out.push_str(if *self { "true" } else { "false" });
    }
}

impl ConfigValue for i64 {
    fn write(&self, e: &mut Emitter) {
        e.out.push_str(&self.to_string());
    }
}

impl ConfigValue for f64 {
    fn write(&self, e: &mut Emitter) {
        if self.is_finite() {
            e.out.push_str(&self.to_string());
        } else {
            e.fail(format!("{self} is not a valid config number"));
        }
    }
}

impl ConfigValue for String {
    fn write(&self, e: &mut Emitter) {
        e.string(self);
    }
}

impl ConfigValue for Size {
    fn write(&self, e: &mut Emitter) {
        self.0.write(e);
    }
}

impl ConfigValue for Duration {
    fn write(&self, e: &mut Emitter) {
        e.string(&format_duration(*self));
    }
}

impl<T: ConfigValue> ConfigValue for Vec<T> {
    fn write(&self, e: &mut Emitter) {
        e.list(self.iter());
    }
}

impl ConfigValue for Value {
    fn write(&self, e: &mut Emitter) {
        match self {
            Self::Bool(v) => v.write(e),
            Self::Int(v) => v.write(e),
            Self::Float(v) => v.write(e),
            Self::Str(v) => v.write(e),
            Self::List(items) => e.list(items.iter()),
            Self::Map(entries) => {
                e.write_entries(entries.iter().map(|(name, value)| (name.as_str(), value)));
            }
        }
    }
}

/// Formats a duration the way Go's `time.ParseDuration` reads it, using the
/// largest unit that represents the value exactly.
fn format_duration(d: Duration) -> String {
    const UNITS: [(u128, &str); 6] = [
        (3_600_000_000_000, "h"),
        (60_000_000_000, "m"),
        (1_000_000_000, "s"),
        (1_000_000, "ms"),
        (1_000, "us"),
        (1, "ns"),
    ];
    let nanos = d.as_nanos();
    if nanos == 0 {
        return "0s".to_owned();
    }
    for (unit, suffix) in UNITS {
        if nanos % unit == 0 {
            return format!("{}{suffix}", nanos / unit);
        }
    }
    unreachable!("every duration is a whole number of nanoseconds")
}

impl Config {
    /// Renders the configuration as nats-server config text.
    ///
    /// Strings are always quoted and escaped, so values cannot inject other
    /// keys. Fails only for a free form [`Value`] or user chosen key that the
    /// config format cannot express, or a non-finite number.
    pub fn render(&self) -> Result<String, RenderError> {
        let mut e = Emitter::new();
        self.write_fields(&mut e);
        e.finish()
    }
}

#[cfg(test)]
mod tests;
