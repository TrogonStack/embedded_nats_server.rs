use embedded_nats_server::{JetStream, NatsServer};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    tracing_subscriber::fmt().init();

    let store = std::env::temp_dir().join("embedded_nats_server-example");
    let server = NatsServer::builder()
        .jetstream(
            JetStream::new()
                .store_dir(&store)
                .max_memory(64 << 20)
                .max_store(1 << 30),
        )
        .start()?;
    println!("nats-server listening at {}", server.client_url());
    println!("press Enter to stop");
    std::io::stdin().read_line(&mut String::new())?;
    Ok(())
}
