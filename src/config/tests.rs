use std::time::Duration;

use super::*;

fn render_string(s: &str) -> String {
    let mut e = Emitter::new();
    e.string(s);
    e.finish().unwrap()
}

#[test]
fn empty_config_renders_nothing() {
    assert_eq!(Config::new().render().unwrap(), "");
}

#[test]
fn scalars_render_with_their_types() {
    let text = Config::new()
        .port(-1)
        .debug(true)
        .server_name("a")
        .max_payload(1024)
        .render()
        .unwrap();
    assert!(text.contains("port: -1\n"), "{text}");
    assert!(text.contains("debug: true\n"), "{text}");
    assert!(text.contains("server_name: \"a\"\n"), "{text}");
    assert!(text.contains("max_payload: 1024\n"), "{text}");
}

#[test]
fn strings_are_escaped() {
    assert_eq!(render_string("plain"), r#""plain""#);
    assert_eq!(render_string(r#"a"b\c"#), r#""a\"b\\c""#);
    assert_eq!(render_string("l1\nl2\r\tz"), r#""l1\nl2\r\tz""#);
    assert_eq!(render_string("\u{0}\u{7f}\u{1b}"), r#""\x00\x7f\x1b""#);
    // Config syntax characters stay inside the quotes.
    assert_eq!(render_string("a # b $VAR {x}"), r#""a # b $VAR {x}""#);
    assert_eq!(render_string("héllo 😀"), "\"héllo 😀\"");
}

#[test]
fn string_cannot_inject_keys() {
    let text = Config::new().server_name("x\"\nmax_payload: 1\n#").render().unwrap();
    assert_eq!(text, "server_name: \"x\\\"\\nmax_payload: 1\\n#\"\n");
}

#[test]
fn durations_use_exact_units() {
    for (d, want) in [
        (Duration::ZERO, "0s"),
        (Duration::from_secs(2), "2s"),
        (Duration::from_secs(90), "90s"),
        (Duration::from_secs(120), "2m"),
        (Duration::from_secs(7200), "2h"),
        (Duration::from_millis(1500), "1500ms"),
        (Duration::from_micros(7), "7us"),
        (Duration::from_nanos(13), "13ns"),
    ] {
        assert_eq!(format_duration(d), want);
    }
    let text = Config::new().ping_interval(Duration::from_secs(30)).render().unwrap();
    assert_eq!(text, "ping_interval: \"30s\"\n");
}

#[test]
fn sizes_render_as_bytes() {
    assert_eq!(Size::kib(1), Size(1024));
    assert_eq!(Size::mib(2), Size(2 << 20));
    assert_eq!(Size::gib(1), Size(1 << 30));
    assert_eq!(Size::tib(1), Size(1 << 40));
    assert_eq!(Size::bytes(5), Size(5));
    let text = Config::new()
        .jetstream(JetStreamConfig::new().max_memory_store(Size::mib(64)))
        .render()
        .unwrap();
    assert_eq!(text, "jetstream: {\n  max_memory_store: 67108864\n}\n");
}

#[test]
fn nested_blocks_and_lists() {
    let text = Config::new()
        .leafnodes(
            LeafNodes::new()
                .port(-1)
                .remotes([LeafRemote::new().url(["nats://a:1", "nats://b:2"])]),
        )
        .render()
        .unwrap();
    let want = "\
leafnodes: {
  port: -1
  remotes: [
    {
      url: [
        \"nats://a:1\",
        \"nats://b:2\",
      ]
    },
  ]
}
";
    assert_eq!(text, want);
}

#[test]
fn empty_list_and_empty_block() {
    let text = Config::new()
        .cluster(Cluster::new().routes(Vec::<String>::new()))
        .websocket(Websocket::new())
        .render()
        .unwrap();
    assert_eq!(text, "cluster: {\n  routes: []\n}\nwebsocket: {\n}\n");
}

#[test]
fn named_maps_quote_their_keys() {
    let text = Config::new()
        .accounts([("A", Account::new()), ("with space", Account::new())])
        .render()
        .unwrap();
    assert_eq!(text, "accounts: {\n  \"A\": {\n  }\n  \"with space\": {\n  }\n}\n");
}

#[test]
fn user_keys_pick_a_quote_the_key_lacks() {
    let text = Config::new()
        .mappings(Value::Map(vec![("a\"b".into(), Value::from("x"))]))
        .render()
        .unwrap();
    assert_eq!(text, "mappings: {\n  'a\"b': \"x\"\n}\n");

    let err = Config::new()
        .mappings(Value::Map(vec![("a\"b'c".into(), Value::from("x"))]))
        .render()
        .unwrap_err();
    assert!(err.to_string().contains("both kinds of quote"), "{err}");

    let err = Config::new()
        .mappings(Value::Map(vec![("a\nb".into(), Value::from("x"))]))
        .render()
        .unwrap_err();
    assert!(err.to_string().contains("control"), "{err}");
}

#[test]
fn non_finite_numbers_are_rejected() {
    let err = Config::new().mappings(Value::Float(f64::NAN)).render().unwrap_err();
    assert!(err.to_string().contains("not a valid config number"), "{err}");
}

#[test]
fn free_form_values() {
    let value = Value::Map(vec![
        ("flag".into(), true.into()),
        ("n".into(), 3i64.into()),
        ("f".into(), 1.5f64.into()),
        ("list".into(), vec!["a", "b"].into()),
    ]);
    let text = Config::new().feature_flags(value).render().unwrap();
    let want = "\
feature_flags: {
  \"flag\": true
  \"n\": 3
  \"f\": 1.5
  \"list\": [
    \"a\",
    \"b\",
  ]
}
";
    assert_eq!(text, want);
}

#[test]
fn rust_keywords_become_raw_identifiers() {
    let user = User::new().user("u").password("p");
    assert_eq!(user.user.as_deref(), Some("u"));
    let tls = Tls::new().cert_file("c");
    assert_eq!(tls.cert_file.as_deref(), Some("c"));
    // `type` is a Rust keyword, so the field is r#type.
    let cache = OcspCache::new().r#type("local");
    assert_eq!(cache.r#type.as_deref(), Some("local"));
}
