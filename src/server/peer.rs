use super::hub::Hub;
use crate::pump::Meter;
use crate::wire::{self, Msg, Offer};
use std::collections::VecDeque;
use std::net::SocketAddr;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use tokio::net::TcpStream;
use tokio::sync::{mpsc, Notify};
use tokio::time::timeout;

const FRESH: Duration = Duration::from_secs(40);
const WAIT: Duration = Duration::from_secs(5);
const SILENCE: Duration = Duration::from_secs(45);

pub struct Live {
    pub offer: Offer,
    pub error: Option<String>,
    pub meter: Arc<Meter>,
}

pub struct Peer {
    pub name: String,
    pub addr: SocketAddr,
    pub since: u64,
    pub key: [u8; 8],
    pub udp_addr: Mutex<Option<SocketAddr>>,
    pub health: Mutex<(Option<u64>, Option<u64>, u64)>,
    pub down: Mutex<Vec<String>>,
    pub tunnels: Mutex<Vec<Live>>,
    pub out: mpsc::UnboundedSender<Msg>,
    pub gone: Notify,
    pool: Mutex<VecDeque<(Instant, TcpStream)>>,
    ready: Notify,
}

impl Peer {
    fn new(name: String, addr: SocketAddr, out: mpsc::UnboundedSender<Msg>) -> Self {
        let since = SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
        Peer {
            name,
            addr,
            since,
            key: crate::auth::random::<8>(),
            udp_addr: Mutex::new(None),
            health: Mutex::new((None, None, 0)),
            down: Mutex::new(Vec::new()),
            tunnels: Mutex::new(Vec::new()),
            out,
            gone: Notify::new(),
            pool: Mutex::new(VecDeque::new()),
            ready: Notify::new(),
        }
    }

    pub fn meter(&self, tunnel: &str) -> Option<Arc<Meter>> {
        let tunnels = self.tunnels.lock().unwrap();
        tunnels.iter().find(|t| t.offer.name == tunnel && t.error.is_none()).map(|t| t.meter.clone())
    }

    pub fn is_down(&self, tunnel: &str) -> bool {
        self.down.lock().unwrap().iter().any(|t| t == tunnel)
    }

    pub fn give(&self, stream: TcpStream) {
        let mut pool = self.pool.lock().unwrap();
        while pool.front().is_some_and(|(at, _)| at.elapsed() > FRESH) {
            pool.pop_front();
        }
        pool.push_back((Instant::now(), stream));
        drop(pool);
        self.ready.notify_one();
    }

    fn pop(&self) -> Option<TcpStream> {
        let mut pool = self.pool.lock().unwrap();
        while let Some((at, stream)) = pool.pop_front() {
            if at.elapsed() <= FRESH {
                return Some(stream);
            }
        }
        None
    }

    pub async fn take(&self) -> Option<TcpStream> {
        let deadline = Instant::now() + WAIT;
        let mut asked = false;
        loop {
            let wait = self.ready.notified();
            if let Some(stream) = self.pop() {
                return Some(stream);
            }
            if !asked {
                let _ = self.out.send(Msg::Want { count: 1 });
                asked = true;
            }
            let left = deadline.checked_duration_since(Instant::now())?;
            timeout(left, wait).await.ok()?;
        }
    }
}

pub async fn arrive(mut stream: TcpStream, addr: SocketAddr, hub: Arc<Hub>) {
    let _ = stream.set_nodelay(true);
    let greeting = match timeout(wire::AUTH_TIMEOUT, wire::welcome(&mut stream, |id| hub.token(id))).await {
        Ok(Ok(greeting)) => greeting,
        _ => return,
    };
    if greeting.kind == wire::CONTROL {
        control(stream, addr, greeting.token, hub).await;
    } else if let Some(peer) = hub.peer(&greeting.token) {
        peer.give(stream);
    }
}

async fn control(stream: TcpStream, addr: SocketAddr, name: String, hub: Arc<Hub>) {
    let (mut read, mut write) = stream.into_split();
    let (tx, mut rx) = mpsc::unbounded_channel();
    let peer = Arc::new(Peer::new(name.clone(), addr, tx));
    hub.join(peer.clone());
    eprintln!("Client {name} connected from {addr}");
    let writer = tokio::spawn(async move {
        while let Some(msg) = rx.recv().await {
            if wire::send(&mut write, &msg).await.is_err() {
                break;
            }
        }
    });
    loop {
        tokio::select! {
            msg = timeout(SILENCE, wire::recv::<Msg>(&mut read)) => match msg {
                Ok(Ok(Msg::Register { tunnels })) => {
                    let results = hub.register(&peer, tunnels).await;
                    let _ = peer.out.send(Msg::Registered { results, udp_key: crate::auth::hex(&peer.key) });
                }
                Ok(Ok(Msg::Ping { at, rtt, jitter, lost, down })) => {
                    *peer.health.lock().unwrap() = (rtt, jitter, lost);
                    *peer.down.lock().unwrap() = down;
                    let _ = peer.out.send(Msg::Pong { at });
                }
                Ok(Ok(_)) => {}
                _ => break,
            },
            _ = peer.gone.notified() => break,
        }
    }
    writer.abort();
    hub.leave(&peer);
    eprintln!("Client {name} disconnected");
}
