//! Separate binary: the subscriber must be global because Go invokes the log
//! callback from its own threads.

use std::io::Write;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use embedded_nats_server::{Builder, NatsServer};

/// nats-server defaults to `0.0.0.0:4222`; tests stay local and parallel.
fn local() -> Builder {
    NatsServer::builder().host("127.0.0.1").random_port()
}

#[derive(Clone, Default)]
struct Captured(Arc<Mutex<Vec<u8>>>);

impl Write for Captured {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        self.0.lock().unwrap().extend_from_slice(buf);
        Ok(buf.len())
    }
    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

#[test]
fn logs_are_forwarded_to_tracing() {
    let captured = Captured::default();
    let sink = captured.clone();
    tracing_subscriber::fmt()
        .with_max_level(tracing::Level::INFO)
        .with_ansi(false)
        .with_writer(move || sink.clone())
        .init();

    let server = local().start().unwrap();
    drop(server);

    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    let _ = local().port(port).ready_timeout(Duration::from_secs(2)).start();

    let out = String::from_utf8(captured.0.lock().unwrap().clone()).unwrap();
    assert!(out.contains("nats_server"), "{out}");
    assert!(out.contains("Server is ready"), "{out}");
    assert!(out.contains("fatal=true"), "{out}");
    assert!(!out.contains("DEBUG"), "debug logs leaked past the filter: {out}");
}
