use super::{motd, now_ms, pool, udp::Flows, State};
use crate::auth;
use crate::config::{ClientConfig, Kind};
use crate::wire::{self, Msg, Offer};
use std::net::SocketAddr;
use std::sync::Arc;
use std::time::{Duration, Instant};
use tokio::net::UdpSocket;
use tokio::sync::{mpsc, watch};
use tokio::task::JoinSet;

const PING: Duration = Duration::from_secs(10);
const SILENCE: Duration = Duration::from_secs(30);

pub struct Link {
    pub server: String,
    pub id: String,
    pub secret: Vec<u8>,
}

enum End {
    Changed,
    Lost(String),
}

fn link(config: &ClientConfig) -> Result<Link, String> {
    let server = config
        .server
        .clone()
        .ok_or("Not linked to a server yet. Run: porter connect <address> --token <token>")?;
    let token = config.token.as_deref().unwrap_or_default();
    let (id, secret) = auth::split(token)
        .ok_or("The saved token is not valid. Run porter connect again with the token from the server.")?;
    Ok(Link { server, id, secret })
}

fn offers(config: &ClientConfig) -> Vec<Offer> {
    let message = config.motd.then(|| motd::load().map_err(|e| eprintln!("Offline message: {e}")).ok()).flatten();
    config
        .tunnels
        .iter()
        .map(|t| Offer {
            name: t.name.clone(),
            kind: t.kind,
            host: t.host.clone(),
            port: t.port,
            motd: message.clone().filter(|_| t.kind == Kind::Java),
            limit: t.limit,
        })
        .collect()
}

pub async fn keep_linked(state: Arc<State>) {
    let mut changes = state.config.subscribe();
    let mut wait = 1;
    loop {
        let config = changes.borrow_and_update().clone();
        let link = match link(&config) {
            Ok(link) => Arc::new(link),
            Err(error) => {
                state.fail(error);
                if changes.changed().await.is_err() {
                    return;
                }
                continue;
            }
        };
        let (end, was_up) = session(&state, link, config, &mut changes).await;
        state.disconnected();
        match end {
            End::Changed => wait = 1,
            End::Lost(error) => {
                eprintln!("{error}");
                state.fail(error);
                if was_up {
                    wait = 1;
                }
                tokio::select! {
                    _ = tokio::time::sleep(Duration::from_secs(wait)) => {}
                    changed = changes.changed() => if changed.is_err() { return },
                }
                wait = (wait * 2).min(30);
            }
        }
    }
}

struct Cleanup(Arc<Flows>);

impl Drop for Cleanup {
    fn drop(&mut self) {
        self.0.clear();
    }
}

async fn session(
    state: &Arc<State>,
    link: Arc<Link>,
    mut current: ClientConfig,
    changes: &mut watch::Receiver<ClientConfig>,
) -> (End, bool) {
    let lost = |text: String| End::Lost(text);
    let stream = match wire::open(&link.server, &link.id, &link.secret, wire::CONTROL).await {
        Ok(stream) => stream,
        Err(e) => return (lost(format!("Can't connect to {}: {e}", link.server)), false),
    };
    let Ok(server_addr) = stream.peer_addr() else { return (lost("Lost the server's address".into()), false) };
    let (mut read, mut write) = stream.into_split();
    if wire::send(&mut write, &Msg::Register { tunnels: offers(&current) }).await.is_err() {
        return (lost("The server closed the connection".into()), false);
    }
    let udp = match bind_udp(server_addr).await {
        Ok(udp) => Arc::new(udp),
        Err(e) => return (lost(format!("Can't open a UDP socket: {e}")), false),
    };
    let flows = Arc::new(Flows::new(udp));
    let _cleanup = Cleanup(flows.clone());
    let (inbox_tx, mut inbox) = mpsc::unbounded_channel();
    let mut tasks = JoinSet::new();
    tasks.spawn(async move {
        while let Ok(msg) = wire::recv::<Msg>(&mut read).await {
            if inbox_tx.send(msg).is_err() {
                break;
            }
        }
    });
    tasks.spawn(flows.clone().from_server());
    tasks.spawn(flows.clone().sweep());
    for _ in 0..current.pool.max(1) {
        tasks.spawn(pool::keep(link.clone(), state.clone()));
    }
    let mut ping = tokio::time::interval(PING);
    let mut heard = Instant::now();
    let mut up = false;
    let mut waiting = false;
    loop {
        tokio::select! {
            msg = inbox.recv() => {
                heard = Instant::now();
                match msg {
                    None => return (lost("The server closed the connection".into()), up),
                    Some(Msg::Registered { results, udp_key }) => {
                        if let Some(key) = auth::unhex(&udp_key).and_then(|k| <[u8; 8]>::try_from(k).ok()) {
                            flows.set_key(key);
                            flows.keepalive().await;
                        }
                        for refused in results.iter().filter(|r| r.error.is_some()) {
                            eprintln!("The server refused tunnel {}: {}", refused.name, refused.error.as_deref().unwrap_or(""));
                        }
                        if !up {
                            eprintln!("Connected to {}", link.server);
                        }
                        state.registered(results);
                        up = true;
                    }
                    Some(Msg::Want { count }) => {
                        for _ in 0..count.min(8) {
                            tasks.spawn(pool::once(link.clone(), state.clone()));
                        }
                    }
                    Some(Msg::Flow { id, tunnel }) => {
                        if let Some(target) = state.target(&tunnel) {
                            let meter = state.meter(&tunnel);
                            tasks.spawn(flows.clone().open(id, target.to, meter));
                        }
                    }
                    Some(Msg::Pong { at }) => {
                        waiting = false;
                        state.rtt(now_ms().saturating_sub(at));
                    }
                    Some(_) => {}
                }
            }
            _ = ping.tick() => {
                if heard.elapsed() > SILENCE {
                    return (lost("The server stopped answering".into()), up);
                }
                if waiting {
                    state.lost_ping();
                }
                waiting = true;
                let (rtt, jitter, missed) = state.health_now();
                let ping = Msg::Ping { at: now_ms(), rtt, jitter, lost: missed, down: state.down_now() };
                if wire::send(&mut write, &ping).await.is_err() {
                    return (lost("The server closed the connection".into()), up);
                }
                flows.keepalive().await;
            }
            changed = changes.changed() => {
                if changed.is_err() {
                    return (End::Changed, up);
                }
                let next = changes.borrow_and_update().clone();
                if next.server != current.server || next.token != current.token || next.pool != current.pool {
                    return (End::Changed, up);
                }
                current = next;
                if wire::send(&mut write, &Msg::Register { tunnels: offers(&current) }).await.is_err() {
                    return (lost("The server closed the connection".into()), up);
                }
            }
            _ = state.refresh.notified() => {
                if wire::send(&mut write, &Msg::Register { tunnels: offers(&current) }).await.is_err() {
                    return (lost("The server closed the connection".into()), up);
                }
            }
            Some(_) = tasks.join_next(), if !tasks.is_empty() => {}
        }
    }
}

async fn bind_udp(server: SocketAddr) -> std::io::Result<UdpSocket> {
    let socket = UdpSocket::bind(if server.is_ipv4() { "0.0.0.0:0" } else { "[::]:0" }).await?;
    socket.connect(server).await?;
    Ok(socket)
}
