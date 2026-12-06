use std::time::Duration;

use async_nats::jetstream::{self, consumer::pull, kv, stream};
use bytes::Bytes;
use embedded_nats_server::{Builder, JetStream, NatsServer};

/// nats-server defaults to `0.0.0.0:4222`; tests stay local and parallel.
fn local() -> Builder {
    NatsServer::builder().host("127.0.0.1").random_port()
}

use futures::StreamExt;
use tokio::time::timeout;

const T: Duration = Duration::from_secs(20);

fn js_server(dir: &std::path::Path) -> NatsServer {
    local()
        .jetstream(
            JetStream::new()
                .store_dir(dir)
                .max_memory(64 << 20)
                .max_store(256 << 20),
        )
        .start()
        .unwrap()
}

async fn connect(server: &NatsServer) -> async_nats::Client {
    timeout(T, async_nats::connect(server.client_url()))
        .await
        .expect("connect timed out")
        .expect("connect failed")
}

#[tokio::test(flavor = "multi_thread")]
async fn pub_sub() {
    let server = local().start().unwrap();
    let client = connect(&server).await;
    let mut sub = client.subscribe("greet.hello").await.unwrap();
    client.flush().await.unwrap();
    client
        .publish("greet.hello", Bytes::from_static(b"world"))
        .await
        .unwrap();
    let msg = timeout(T, sub.next()).await.unwrap().unwrap();
    assert_eq!(msg.subject.as_str(), "greet.hello");
    assert_eq!(msg.payload, Bytes::from_static(b"world"));
}

#[tokio::test(flavor = "multi_thread")]
async fn request_reply() {
    let server = local().start().unwrap();
    let client = connect(&server).await;
    let responder = client.clone();
    let mut sub = responder.subscribe("svc.echo").await.unwrap();
    responder.flush().await.unwrap();
    tokio::spawn(async move {
        while let Some(msg) = sub.next().await {
            if let Some(reply) = msg.reply {
                responder.publish(reply, msg.payload).await.unwrap();
            }
        }
    });
    let resp = timeout(T, client.request("svc.echo", Bytes::from_static(b"ping")))
        .await
        .unwrap()
        .unwrap();
    assert_eq!(resp.payload, Bytes::from_static(b"ping"));
}

#[tokio::test(flavor = "multi_thread")]
async fn queue_groups_deliver_each_message_once() {
    let server = local().start().unwrap();
    let client = connect(&server).await;
    let mut a = client.queue_subscribe("work", "q".into()).await.unwrap();
    let mut b = client.queue_subscribe("work", "q".into()).await.unwrap();
    let mut plain = client.subscribe("work").await.unwrap();
    client.flush().await.unwrap();

    const N: usize = 20;
    for i in 0..N {
        client.publish("work", Bytes::from(i.to_string())).await.unwrap();
    }
    client.flush().await.unwrap();

    for _ in 0..N {
        timeout(T, plain.next()).await.unwrap().unwrap();
    }
    let (mut got_a, mut got_b) = (0usize, 0usize);
    while got_a + got_b < N {
        tokio::select! {
            m = a.next() => { m.unwrap(); got_a += 1; }
            m = b.next() => { m.unwrap(); got_b += 1; }
            _ = tokio::time::sleep(T) => panic!("queue deliveries stalled at {}", got_a + got_b),
        }
    }
    assert_eq!(got_a + got_b, N);
    assert!(
        timeout(Duration::from_millis(300), async {
            tokio::select! { m = a.next() => m, m = b.next() => m }
        })
        .await
        .is_err(),
        "extra delivery in queue group"
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn jetstream_publish_ack_and_pull_consume() {
    let dir = tempfile::tempdir().unwrap();
    let server = js_server(dir.path());
    let js = jetstream::new(connect(&server).await);

    let stream = timeout(
        T,
        js.create_stream(stream::Config {
            name: "ORDERS".into(),
            subjects: vec!["orders.>".into()],
            ..Default::default()
        }),
    )
    .await
    .unwrap()
    .unwrap();

    for i in 1..=3u64 {
        let ack = timeout(T, async {
            js.publish("orders.new", Bytes::from(format!("o{i}")))
                .await
                .unwrap()
                .await
        })
        .await
        .unwrap()
        .unwrap();
        assert_eq!(ack.stream, "ORDERS");
        assert_eq!(ack.sequence, i);
    }

    let consumer = stream
        .create_consumer(pull::Config {
            durable_name: Some("worker".into()),
            ..Default::default()
        })
        .await
        .unwrap();

    let mut batch = timeout(T, consumer.fetch().max_messages(3).messages())
        .await
        .unwrap()
        .unwrap();
    let mut payloads = Vec::new();
    while let Some(msg) = timeout(T, batch.next()).await.unwrap() {
        let msg = msg.unwrap();
        payloads.push(String::from_utf8(msg.payload.to_vec()).unwrap());
        timeout(T, msg.double_ack()).await.unwrap().unwrap();
    }
    assert_eq!(payloads, ["o1", "o2", "o3"]);

    let mut consumer = consumer;
    let info = timeout(T, consumer.info()).await.unwrap().unwrap();
    assert_eq!(info.ack_floor.stream_sequence, 3);
    assert_eq!(info.num_pending, 0);
}

#[tokio::test(flavor = "multi_thread")]
async fn kv_put_get_cas_and_watch() {
    let dir = tempfile::tempdir().unwrap();
    let server = js_server(dir.path());
    let js = jetstream::new(connect(&server).await);
    let store = timeout(
        T,
        js.create_key_value(kv::Config {
            bucket: "cfg".into(),
            history: 5,
            ..Default::default()
        }),
    )
    .await
    .unwrap()
    .unwrap();

    let mut watch = store.watch("mode").await.unwrap();

    let r1 = store.put("mode", "a".into()).await.unwrap();
    let entry = store.entry("mode").await.unwrap().unwrap();
    assert_eq!(entry.revision, r1);
    assert_eq!(entry.value, Bytes::from_static(b"a"));

    let r2 = store.update("mode", "b".into(), r1).await.unwrap();
    assert!(r2 > r1);
    assert!(
        store.update("mode", "c".into(), r1).await.is_err(),
        "stale revision must be rejected"
    );
    assert_eq!(store.get("mode").await.unwrap().unwrap(), "b");

    let first = timeout(T, watch.next()).await.unwrap().unwrap().unwrap();
    assert_eq!((first.revision, first.value), (r1, "a".into()));
    let second = timeout(T, watch.next()).await.unwrap().unwrap().unwrap();
    assert_eq!((second.revision, second.value), (r2, "b".into()));
}

#[tokio::test(flavor = "multi_thread")]
async fn jetstream_persists_across_restart() {
    let dir = tempfile::tempdir().unwrap();

    let server = js_server(dir.path());
    {
        let js = jetstream::new(connect(&server).await);
        timeout(
            T,
            js.create_stream(stream::Config {
                name: "DURABLE".into(),
                subjects: vec!["durable.>".into()],
                storage: stream::StorageType::File,
                ..Default::default()
            }),
        )
        .await
        .unwrap()
        .unwrap();
        for i in 0..5 {
            timeout(T, async {
                js.publish("durable.x", Bytes::from(format!("m{i}")))
                    .await
                    .unwrap()
                    .await
            })
            .await
            .unwrap()
            .unwrap();
        }
    }
    server.shutdown();

    let server = js_server(dir.path());
    let js = jetstream::new(connect(&server).await);
    let mut stream = timeout(T, js.get_stream("DURABLE"))
        .await
        .unwrap()
        .expect("stream missing after restart");
    let info = timeout(T, stream.info()).await.unwrap().unwrap();
    assert_eq!(info.state.messages, 5);
    let msg = timeout(T, stream.get_raw_message(5)).await.unwrap().unwrap();
    assert_eq!(msg.payload, Bytes::from_static(b"m4"));
}

#[tokio::test(flavor = "multi_thread")]
async fn token_auth() {
    let server = local().token("s3cret").start().unwrap();

    let ok = timeout(
        T,
        async_nats::ConnectOptions::with_token("s3cret".into()).connect(server.client_url()),
    )
    .await
    .unwrap()
    .expect("good token must connect");
    ok.flush().await.unwrap();

    let bad = timeout(
        T,
        async_nats::ConnectOptions::with_token("wrong".into()).connect(server.client_url()),
    )
    .await
    .unwrap();
    assert!(bad.is_err(), "bad token must fail");

    let none = timeout(T, async_nats::connect(server.client_url())).await.unwrap();
    assert!(none.is_err(), "missing token must fail");
}

#[tokio::test(flavor = "multi_thread")]
async fn user_password_auth() {
    let server = local().user_password("alice", "pw").start().unwrap();

    let ok = timeout(
        T,
        async_nats::ConnectOptions::with_user_and_password("alice".into(), "pw".into()).connect(server.client_url()),
    )
    .await
    .unwrap()
    .expect("good credentials must connect");
    ok.flush().await.unwrap();

    let bad = timeout(
        T,
        async_nats::ConnectOptions::with_user_and_password("alice".into(), "nope".into()).connect(server.client_url()),
    )
    .await
    .unwrap();
    assert!(bad.is_err(), "bad password must fail");
}

#[tokio::test(flavor = "multi_thread")]
async fn max_payload_is_enforced() {
    let server = local().max_payload(1024).start().unwrap();
    let client = connect(&server).await;
    assert_eq!(client.server_info().max_payload, 1024);

    let mut sub = client.subscribe("p").await.unwrap();
    client.flush().await.unwrap();

    client
        .publish("p", Bytes::from(vec![0u8; 1024]))
        .await
        .expect("payload at the limit is accepted");
    let msg = timeout(T, sub.next()).await.unwrap().unwrap();
    assert_eq!(msg.payload.len(), 1024);

    let err = client.publish("p", Bytes::from(vec![0u8; 1025])).await;
    assert!(err.is_err(), "payload over the limit must be rejected");
}

#[tokio::test(flavor = "multi_thread")]
async fn servers_in_one_process_are_isolated() {
    let a = local().start().unwrap();
    let b = local().start().unwrap();
    assert_ne!(a.client_url(), b.client_url());
    let ca = connect(&a).await;
    let cb = connect(&b).await;

    let mut sub_a = ca.subscribe("iso").await.unwrap();
    let mut sub_b = cb.subscribe("iso").await.unwrap();
    ca.flush().await.unwrap();
    cb.flush().await.unwrap();

    ca.publish("iso", Bytes::from_static(b"only-a")).await.unwrap();
    ca.flush().await.unwrap();

    let msg = timeout(T, sub_a.next()).await.unwrap().unwrap();
    assert_eq!(msg.payload, Bytes::from_static(b"only-a"));
    assert!(
        timeout(Duration::from_millis(500), sub_b.next()).await.is_err(),
        "message leaked to the other server"
    );
}
