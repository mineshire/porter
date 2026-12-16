use super::guard::Ticket;
use super::hub::Hub;
use crate::minecraft::{self, Handshake};
use crate::pump;
use crate::wire::{self, Opening};
use std::net::SocketAddr;
use std::sync::Arc;
use std::time::Duration;
use tokio::io::AsyncWriteExt;
use tokio::net::{TcpListener, TcpStream};
use tokio::time::timeout;

const STATUS_WAIT: Duration = Duration::from_secs(5);
const STATUS: i32 = 1;

pub async fn accept(listener: TcpListener, hub: Arc<Hub>) {
    loop {
        match listener.accept().await {
            Ok((stream, addr)) => {
                let Some(ticket) = hub.guard.admit(addr.ip()) else { continue };
                tokio::spawn(player(stream, addr, hub.clone(), ticket));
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

async fn offline(stream: &mut TcpStream, handshake: &Handshake, hub: &Hub, linked: bool) {
    match hub.motd(&handshake.host) {
        Some(status) if handshake.next == STATUS => {
            let status = minecraft::with_protocol(&status, handshake.protocol);
            let _ = timeout(STATUS_WAIT, minecraft::answer_status(stream, &status)).await;
            let _ = stream.shutdown().await;
        }
        Some(_) => refuse(stream, handshake.next, "This server is offline right now. Try again later.").await,
        None if linked => {
            refuse(stream, handshake.next, "The server can't be reached right now. Try again in a moment.").await
        }
        None => refuse(stream, handshake.next, "No server is linked to this address.").await,
    }
}

async fn player(mut stream: TcpStream, addr: SocketAddr, hub: Arc<Hub>, _ticket: Ticket) {
    let _ = stream.set_nodelay(true);
    let Ok(Ok(handshake)) = timeout(hub.guard.handshake(), minecraft::read(&mut stream)).await else { return };
    let Some((peer, tunnel, meter)) = hub.route(&handshake.host) else {
        offline(&mut stream, &handshake, &hub, false).await;
        return;
    };
    let link = if peer.is_down(&tunnel) { None } else { peer.take().await };
    let Some(mut link) = link else {
        offline(&mut stream, &handshake, &hub, true).await;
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
