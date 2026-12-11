mod bedrock;
mod hub;
mod java;
mod peer;

use crate::config::ServerConfig;
use crate::local;
use hub::Hub;
use std::sync::Arc;
use std::time::Duration;
use tokio::net::{TcpListener, UdpSocket};

pub async fn run(config: ServerConfig) -> Result<(), String> {
    let control = TcpListener::bind(&config.listen)
        .await
        .map_err(|e| format!("Can't listen for clients on {}: {e}", config.listen))?;
    let udp = UdpSocket::bind(&config.listen)
        .await
        .map_err(|e| format!("Can't listen for client UDP on {}: {e}", config.listen))?;
    let java = TcpListener::bind(&config.java_listen)
        .await
        .map_err(|e| format!("Can't listen for Java players on {}: {e}", config.java_listen))?;
    let mut asks = local::listen()?;
    eprintln!("Porter server: clients on {}, Java players on {}", config.listen, config.java_listen);
    let hub = Arc::new(Hub::new(config, Arc::new(udp)));
    tokio::spawn(accept(control, hub.clone()));
    tokio::spawn(java::accept(java, hub.clone()));
    tokio::spawn(bedrock::from_clients(hub.clone()));
    tokio::spawn(bedrock::sweep(hub.clone()));
    let watched = hub.clone();
    tokio::spawn(crate::update::watch(Arc::new(move || crate::update::players(&watched.answer("status")))));
    while let Some((command, back)) = asks.recv().await {
        let _ = back.send(hub.answer(&command));
    }
    Ok(())
}

async fn accept(listener: TcpListener, hub: Arc<Hub>) {
    loop {
        match listener.accept().await {
            Ok((stream, addr)) => {
                tokio::spawn(peer::arrive(stream, addr, hub.clone()));
            }
            Err(_) => tokio::time::sleep(Duration::from_millis(50)).await,
        }
    }
}
