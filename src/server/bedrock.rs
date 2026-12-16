use super::hub::Hub;
use super::peer::Peer;
use crate::pump::Meter;
use crate::wire::Msg;
use std::sync::atomic::Ordering;
use std::sync::Arc;
use std::time::Duration;
use tokio::net::UdpSocket;

const BUFFER: usize = 65536;

pub async fn public(
    socket: Arc<UdpSocket>,
    port: u16,
    hub: Arc<Hub>,
    peer: Arc<Peer>,
    tunnel: String,
    meter: Arc<Meter>,
) {
    let mut buf = vec![0u8; BUFFER];
    loop {
        let Ok((n, player)) = socket.recv_from(&mut buf[4..]).await else { continue };
        let Some(target) = *peer.udp_addr.lock().unwrap() else { continue };
        if !hub.guard.allowed(player.ip()) || (!hub.has_flow(port, player) && !hub.guard.new_flow(player.ip())) {
            continue;
        }
        let (id, fresh) = hub.flow_for(port, player, &peer, &socket, &meter);
        if fresh {
            let _ = peer.out.send(Msg::Flow { id, tunnel: tunnel.clone() });
        }
        buf[..4].copy_from_slice(&id.to_be_bytes());
        meter.inbound.fetch_add(n as u64, Ordering::Relaxed);
        let _ = hub.udp.send_to(&buf[..4 + n], target).await;
    }
}

pub async fn from_clients(hub: Arc<Hub>) {
    let mut buf = vec![0u8; BUFFER];
    loop {
        let Ok((n, from)) = hub.udp.recv_from(&mut buf).await else { continue };
        if n < 12 {
            continue;
        }
        let key: [u8; 8] = buf[..8].try_into().unwrap();
        let Some(peer) = hub.peer_by_key(&key) else { continue };
        *peer.udp_addr.lock().unwrap() = Some(from);
        let id = u32::from_be_bytes(buf[8..12].try_into().unwrap());
        if id == 0 {
            continue;
        }
        let Some((socket, player, meter)) = hub.flow_back(id, &peer) else { continue };
        meter.outbound.fetch_add((n - 12) as u64, Ordering::Relaxed);
        let _ = socket.send_to(&buf[12..n], player).await;
    }
}

pub async fn sweep(hub: Arc<Hub>) {
    let mut tick = tokio::time::interval(Duration::from_secs(10));
    loop {
        tick.tick().await;
        hub.sweep();
    }
}
