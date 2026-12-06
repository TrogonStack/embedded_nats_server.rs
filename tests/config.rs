//! Starts real servers from the typed config.

use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::time::Duration;

use embedded_nats_server::config::{
    Account, Authorization, Cluster, Config, JetStreamConfig, JetStreamLimits, LeafNodes, Permissions, Size,
    SubjectPermission, User, Value, Websocket,
};
use embedded_nats_server::{Builder, NatsServer};

fn local() -> Builder {
    NatsServer::builder()
}

fn base() -> Config {
    Config::new().host("127.0.0.1").port(-1)
}

struct Conn {
    stream: TcpStream,
    reader: BufReader<TcpStream>,
    info: String,
}

impl Conn {
    fn open(url: &str) -> Self {
        let addr = url.trim_start_matches("nats://");
        let stream = TcpStream::connect(addr).expect("connect");
        stream.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
        let mut reader = BufReader::new(stream.try_clone().unwrap());
        let mut info = String::new();
        reader.read_line(&mut info).unwrap();
        Self { stream, reader, info }
    }

    fn send(&mut self, line: &str) {
        write!(self.stream, "{line}\r\n").unwrap();
    }

    fn line(&mut self) -> String {
        let mut line = String::new();
        self.reader.read_line(&mut line).unwrap();
        line
    }

    /// Sends CONNECT and PING, returns the first reply line.
    ///
    /// Both go out in one write: on a rejected CONNECT the server replies
    /// `-ERR` and closes, so a second write could hit a closed socket.
    fn connect(&mut self, connect: &str) -> String {
        self.stream
            .write_all(format!("CONNECT {connect}\r\nPING\r\n").as_bytes())
            .unwrap();
        self.line()
    }
}

fn connect(server: &NatsServer, connect: &str) -> (String, String) {
    let mut conn = Conn::open(server.client_url());
    let reply = conn.connect(connect);
    (conn.info, reply)
}

fn free_port() -> u16 {
    TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port()
}

#[test]
fn jetstream_with_limits_and_sizes() {
    let dir = tempfile::tempdir().unwrap();
    let config = base().jetstream(
        JetStreamConfig::new()
            .store_dir(dir.path().to_str().unwrap())
            .max_memory_store(Size::mib(64))
            .max_file_store(Size::gib(1))
            .limits(
                JetStreamLimits::new()
                    .max_ack_pending(100)
                    .duplicate_window(Duration::from_secs(120)),
            ),
    );
    let server = local().options(config).start().unwrap();
    let (info, reply) = connect(&server, r#"{"verbose":false}"#);
    assert!(info.contains(r#""jetstream":true"#), "{info}");
    assert_eq!(reply, "PONG\r\n");
}

#[test]
fn empty_jetstream_block_enables_jetstream() {
    let dir = tempfile::tempdir().unwrap();
    let config = base()
        .store_dir(dir.path().to_str().unwrap())
        .jetstream(JetStreamConfig::new());
    let server = local().options(config).start().unwrap();
    let (info, _) = connect(&server, r#"{"verbose":false}"#);
    assert!(info.contains(r#""jetstream":true"#), "{info}");
}

#[test]
fn authorization_with_users_and_permissions() {
    let config = base().authorization(
        Authorization::new().users([
            User::new().user("writer").password("w-pass").permissions(
                Permissions::new()
                    .publish(SubjectPermission::new().allow(["ok.>"]))
                    .subscribe(SubjectPermission::new().allow(["ok.>"])),
            ),
            User::new().user("plain").password("p-pass"),
        ]),
    );
    let server = local().options(config).start().unwrap();

    let (_, reply) = connect(&server, r#"{"verbose":false}"#);
    assert!(reply.starts_with("-ERR"), "unauthenticated: {reply}");

    let (_, reply) = connect(&server, r#"{"user":"plain","pass":"wrong"}"#);
    assert!(reply.starts_with("-ERR"), "wrong password: {reply}");

    let (_, reply) = connect(&server, r#"{"user":"plain","pass":"p-pass","verbose":false}"#);
    assert_eq!(reply, "PONG\r\n");

    let mut conn = Conn::open(server.client_url());
    assert_eq!(
        conn.connect(r#"{"user":"writer","pass":"w-pass","verbose":false}"#),
        "PONG\r\n"
    );
    conn.send("PUB denied.subject 1\r\nx");
    let reply = conn.line();
    assert!(reply.contains("Permissions Violation"), "{reply}");
}

#[test]
fn accounts_with_users() {
    let config = base().accounts([
        (
            "A",
            Account::new().users([User::new().user("alice").password("a-pass")]),
        ),
        ("B", Account::new().users([User::new().user("bob").password("b-pass")])),
    ]);
    let server = local().options(config).start().unwrap();

    let (_, reply) = connect(&server, r#"{"verbose":false}"#);
    assert!(reply.starts_with("-ERR"), "unauthenticated: {reply}");

    let mut alice = Conn::open(server.client_url());
    assert_eq!(
        alice.connect(r#"{"user":"alice","pass":"a-pass","verbose":false}"#),
        "PONG\r\n"
    );
    let mut bob = Conn::open(server.client_url());
    assert_eq!(
        bob.connect(r#"{"user":"bob","pass":"b-pass","verbose":false}"#),
        "PONG\r\n"
    );

    // Accounts are isolated: a message published in B never reaches A.
    alice.send("SUB isolated 1");
    bob.send("PUB isolated 2\r\nhi");
    alice.send("PING");
    assert_eq!(alice.line(), "PONG\r\n");
}

#[test]
fn websocket_listener() {
    let port = free_port();
    let config = base().websocket(
        Websocket::new()
            .host("127.0.0.1")
            .port(i64::from(port))
            .no_tls(true)
            .handshake_timeout(Duration::from_secs(2)),
    );
    let _server = local().options(config).start().unwrap();

    let mut stream = TcpStream::connect(("127.0.0.1", port)).unwrap();
    stream.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
    write!(
        stream,
        "GET / HTTP/1.1\r\nHost: 127.0.0.1\r\nUpgrade: websocket\r\nConnection: Upgrade\r\n\
         Sec-WebSocket-Key: dGhlIHNhbXBsZSBub25jZQ==\r\nSec-WebSocket-Version: 13\r\n\r\n"
    )
    .unwrap();
    let mut buf = [0u8; 64];
    let n = stream.read(&mut buf).unwrap();
    let head = String::from_utf8_lossy(&buf[..n]);
    assert!(head.starts_with("HTTP/1.1 101"), "{head}");
}

#[test]
fn leafnode_and_cluster_blocks_are_accepted() {
    let config = base()
        .leafnodes(LeafNodes::new().host("127.0.0.1").port(-1))
        .cluster(Cluster::new().name("test").listen("127.0.0.1:-1"));
    let server = local().options(config).start().unwrap();
    assert!(server.is_running());
    let (_, reply) = connect(&server, r#"{"verbose":false}"#);
    assert_eq!(reply, "PONG\r\n");
}

#[test]
fn duration_field_is_accepted() {
    let config = base()
        .ping_interval(Duration::from_millis(1500))
        .write_deadline(Duration::from_secs(5));
    let server = local().options(config).start().unwrap();
    let (_, reply) = connect(&server, r#"{"verbose":false}"#);
    assert_eq!(reply, "PONG\r\n");
}

#[test]
fn unrenderable_config_fails_start() {
    let config = base().feature_flags(Value::Float(f64::NAN));
    let err = local().options(config).start().map(|_| ()).expect_err("must fail");
    assert!(err.to_string().contains("not a valid config number"), "{err}");
}

#[test]
fn nats_server_rejects_invalid_values() {
    // A directory can never be created beneath a regular file, even as root.
    let file = std::env::temp_dir().join(format!("embedded_nats_server-not-a-dir-{}", std::process::id()));
    std::fs::write(&file, b"").unwrap();
    let store_dir = file.join("store");
    let config = base().jetstream(JetStreamConfig::new().store_dir(store_dir.to_str().unwrap()));
    let result = local().options(config).start().map(|_| ());
    std::fs::remove_file(&file).unwrap();
    let err = result.expect_err("must fail");
    assert!(!err.to_string().is_empty());
}

#[test]
fn string_values_round_trip_through_escaping() {
    let token = "t\"o\\k\n# $x {y}";
    let config = base().authorization(Authorization::new().token(token));
    let server = local().options(config).start().unwrap();

    let connect_ok = serde_json::json!({ "auth_token": token, "verbose": false }).to_string();
    let (_, reply) = connect(&server, &connect_ok);
    assert_eq!(reply, "PONG\r\n");

    let (_, reply) = connect(&server, r#"{"auth_token":"t","verbose":false}"#);
    assert!(reply.starts_with("-ERR"), "{reply}");
}

fn server_name(server: &NatsServer) -> String {
    let (info, _) = connect(server, r#"{"verbose":false}"#);
    let json: serde_json::Value = serde_json::from_str(info.trim_start_matches("INFO ")).unwrap();
    json["server_name"].as_str().unwrap().to_owned()
}

#[test]
fn precedence_is_raw_then_typed_then_setters() {
    let raw = "server_name: raw\nport: -1\nhost: \"127.0.0.1\"\n";

    let server = local().config(raw).start().unwrap();
    assert_eq!(server_name(&server), "raw");

    let server = local()
        .config(raw)
        .options(Config::new().server_name("typed"))
        .start()
        .unwrap();
    assert_eq!(server_name(&server), "typed");

    let server = local()
        .config(raw)
        .options(Config::new().server_name("typed"))
        .server_name("builder")
        .start()
        .unwrap();
    assert_eq!(server_name(&server), "builder");

    // Keys the typed config leaves unset still come from the raw text.
    let server = local()
        .config("server_name: raw\nhost: \"127.0.0.1\"\n")
        .options(Config::new().port(-1))
        .start()
        .unwrap();
    assert_eq!(server_name(&server), "raw");
}

#[test]
fn typed_block_replaces_raw_block_wholesale() {
    let raw = "authorization { token: \"raw-token\" }\nhost: \"127.0.0.1\"\nport: -1\n";
    let server = local()
        .config(raw)
        .options(Config::new().authorization(Authorization::new().token("typed-token")))
        .start()
        .unwrap();
    let (_, reply) = connect(&server, r#"{"auth_token":"typed-token","verbose":false}"#);
    assert_eq!(reply, "PONG\r\n");
    let (_, reply) = connect(&server, r#"{"auth_token":"raw-token","verbose":false}"#);
    assert!(reply.starts_with("-ERR"), "{reply}");
}
