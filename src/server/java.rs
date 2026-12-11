use super::hub::Hub;
use crate::minecraft;
use crate::pump;
use crate::wire::{self, Opening};
use std::net::SocketAddr;
use std::sync::Arc;
use std::time::Duration;
use tokio::io::AsyncWriteExt;
use tokio::net::{TcpListener, TcpStream};
use tokio::time::timeout;

const HANDSHAKE_TIMEOUT: Duration = Duration::from_secs(5);
const STATUS: i32 = 1;

pub async fn accept(listener: TcpListener, hub: Arc<Hub>) {
    loop {
        match listener.accept().await {
            Ok((stream, addr)) => {
                tokio::spawn(player(stream, addr, hub.clone()));
            }
            Err(_) => tokio::time::sleep(Duration::from_millis(50)).await,
        }
    }
}

async fn refuse(stream: &mut TcpStream, next: i32, text: &str) {
    if next != STATUS {
        let _ = stream.write_all(&minecraft::disconnect(text)).await;
        let _ = stream.shutdown().await;
    }
}

async fn player(mut stream: TcpStream, addr: SocketAddr, hub: Arc<Hub>) {
    let _ = stream.set_nodelay(true);
    let Ok(Ok(handshake)) = timeout(HANDSHAKE_TIMEOUT, minecraft::read(&mut stream)).await else { return };
    let Some((peer, tunnel, meter)) = hub.route(&handshake.host) else {
        refuse(&mut stream, handshake.next, "No server is linked to this address.").await;
        return;
    };
    let Some(mut link) = peer.take().await else {
        refuse(&mut stream, handshake.next, "The server can't be reached right now. Try again in a moment.").await;
        return;
    };
    let via = stream.local_addr().unwrap_or(addr);
    let Ok(mut first) = wire::encode(&Opening { tunnel, player: addr, via }) else { return };
    first.extend_from_slice(&handshake.raw);
    if link.write_all(&first).await.is_err() {
        return;
    }
    pump::pump(stream, link, &meter).await;
}
