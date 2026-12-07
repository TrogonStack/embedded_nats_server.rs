use std::io::{BufRead, BufReader, Write};
use std::net::TcpStream;
use std::time::{Duration, Instant};

use embedded_nats_server::{Builder, JetStream, NatsServer};

/// nats-server defaults to `0.0.0.0:4222`; tests stay local and parallel.
fn local() -> Builder {
    NatsServer::builder().host("127.0.0.1").random_port()
}

/// Connects with the raw NATS protocol and returns the INFO line and the reply to PING.
fn handshake(url: &str, connect: &str) -> (String, String) {
    let addr = url.trim_start_matches("nats://");
    let mut stream = TcpStream::connect(addr).expect("connect");
    stream.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
    let mut reader = BufReader::new(stream.try_clone().unwrap());

    let mut info = String::new();
    reader.read_line(&mut info).unwrap();

    write!(stream, "CONNECT {connect}\r\nPING\r\n").unwrap();
    let mut reply = String::new();
    reader.read_line(&mut reply).unwrap();
    (info, reply)
}

#[test]
fn starts_and_answers_ping() {
    let server = local().start().unwrap();
    assert!(server.is_running());
    assert!(server.fatal_error().is_none());
    let (info, reply) = handshake(server.client_url(), r#"{"verbose":false}"#);
    assert!(info.starts_with("INFO "), "{info}");
    assert_eq!(reply, "PONG\r\n");
}

#[test]
fn multiple_servers_get_distinct_ports() {
    let a = local().start().unwrap();
    let b = local().start().unwrap();
    assert_ne!(a.client_url(), b.client_url());
}

#[test]
fn jetstream_enabled() {
    let dir = tempfile::tempdir().unwrap();
    let server = local()
        .jetstream(
            JetStream::new()
                .store_dir(dir.path())
                .max_memory(64 << 20)
                .max_store(256 << 20),
        )
        .start()
        .unwrap();
    let (info, _) = handshake(server.client_url(), r#"{"verbose":false}"#);
    assert!(info.contains(r#""jetstream":true"#), "{info}");
    assert!(dir.path().join("jetstream").exists());
}

#[test]
fn jetstream_without_store_dir_uses_nats_default() {
    let server = local()
        .config("listen: 127.0.0.1:-1\njetstream: enabled\n")
        .start()
        .unwrap();
    assert!(server.is_running());
}

#[test]
fn token_auth_rejects_bad_token() {
    let server = local().token("s3cret").start().unwrap();
    let (_, ok) = handshake(server.client_url(), r#"{"verbose":false,"auth_token":"s3cret"}"#);
    assert_eq!(ok, "PONG\r\n");
    let (_, bad) = handshake(server.client_url(), r#"{"verbose":false,"auth_token":"nope"}"#);
    assert!(bad.starts_with("-ERR"), "{bad}");
}

#[test]
fn native_config_is_applied() {
    let server = local()
        .config("listen: 127.0.0.1:-1\nserver_name: from-config\n")
        .start()
        .unwrap();
    let (info, _) = handshake(server.client_url(), r#"{"verbose":false}"#);
    assert!(info.contains(r#""server_name":"from-config""#), "{info}");
}

#[test]
fn invalid_config_errors() {
    let err = local().config("listen: {").start().unwrap_err();
    assert!(err.to_string().contains("invalid config"), "{err}");
}

#[test]
fn port_in_use_fails_fast_without_exiting() {
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    let started = Instant::now();
    let err = local()
        .port(port)
        .ready_timeout(Duration::from_secs(10))
        .start()
        .unwrap_err();
    assert!(err.to_string().contains("Error listening on port"), "{err}");
    assert!(started.elapsed() < Duration::from_secs(2), "{:?}", started.elapsed());
}

#[test]
fn shutdown_closes_port() {
    // A parallel test can take the freed port, so tell servers apart by name.
    let name = "shutdown-closes-port";
    let server = local().server_name(name).start().unwrap();
    let addr = server.client_url().trim_start_matches("nats://").to_string();
    server.shutdown();
    if let Ok(stream) = TcpStream::connect(&addr) {
        stream.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
        let mut info = String::new();
        let _ = BufReader::new(stream).read_line(&mut info);
        assert!(!info.contains(&format!(r#""server_name":"{name}""#)), "{info}");
    }
}

#[test]
fn repeated_start_stop_does_not_leak() {
    let threads_before = thread_count();
    for _ in 0..200 {
        local().start().unwrap().shutdown();
    }
    let threads_after = thread_count();
    // Go parks idle OS threads instead of exiting them, so allow some growth,
    // but not one or more per server.
    if let (Some(before), Some(after)) = (threads_before, threads_after) {
        assert!(after < before + 50, "threads {before} -> {after}");
    }
}

fn thread_count() -> Option<usize> {
    let out = std::process::Command::new("ps")
        .args(["-M", "-p", &std::process::id().to_string()])
        .output()
        .ok()?;
    if out.status.success() {
        return Some(String::from_utf8_lossy(&out.stdout).lines().count().saturating_sub(1));
    }
    std::fs::read_dir("/proc/self/task").ok().map(|d| d.count())
}

#[cfg(feature = "tokio")]
#[tokio::test(flavor = "multi_thread")]
async fn async_start_and_shutdown() {
    let server = local().start_async().await.unwrap();
    assert!(server.is_running());
    server.shutdown_async().await;
}
