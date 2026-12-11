use std::sync::atomic::{AtomicU64, Ordering};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::tcp::{OwnedReadHalf, OwnedWriteHalf};
use tokio::net::TcpStream;

#[derive(Default)]
pub struct Meter {
    pub players: AtomicU64,
    pub inbound: AtomicU64,
    pub outbound: AtomicU64,
}

impl Meter {
    pub fn json(&self) -> serde_json::Value {
        serde_json::json!({
            "players": self.players.load(Ordering::Relaxed),
            "inbound": self.inbound.load(Ordering::Relaxed),
            "outbound": self.outbound.load(Ordering::Relaxed),
        })
    }
}

pub async fn pump(player_side: TcpStream, server_side: TcpStream, meter: &Meter) {
    meter.players.fetch_add(1, Ordering::Relaxed);
    let (player_read, player_write) = player_side.into_split();
    let (server_read, server_write) = server_side.into_split();
    tokio::join!(
        copy(player_read, server_write, &meter.inbound),
        copy(server_read, player_write, &meter.outbound)
    );
    meter.players.fetch_sub(1, Ordering::Relaxed);
}

async fn copy(mut from: OwnedReadHalf, mut to: OwnedWriteHalf, count: &AtomicU64) {
    let mut buf = vec![0u8; 32 * 1024];
    loop {
        let n = match from.read(&mut buf).await {
            Ok(0) | Err(_) => break,
            Ok(n) => n,
        };
        if to.write_all(&buf[..n]).await.is_err() {
            break;
        }
        count.fetch_add(n as u64, Ordering::Relaxed);
    }
    let _ = to.shutdown().await;
}
