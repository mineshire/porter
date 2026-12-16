use super::bedrock;
use super::guard::Guard;
use super::peer::{Live, Peer};
use crate::config::{self, Kind, Token};
use crate::minecraft;
use crate::pump::Meter;
use crate::wire::{Offer, Outcome};
use std::collections::HashMap;
use std::net::SocketAddr;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use tokio::net::UdpSocket;
use tokio::task::JoinHandle;

const FLOW_IDLE: Duration = Duration::from_secs(60);
const MOTD_SIZE: usize = 32767;

struct Bedrock {
    peer: Arc<Peer>,
    tunnel: String,
    task: JoinHandle<()>,
}

struct Flow {
    peer: Arc<Peer>,
    port: u16,
    player: SocketAddr,
    socket: Arc<UdpSocket>,
    meter: Arc<Meter>,
    last: Instant,
}

#[derive(Default)]
struct Flows {
    by_id: HashMap<u32, Flow>,
    by_player: HashMap<(u16, SocketAddr), u32>,
}

pub struct Hub {
    pub(super) listen: String,
    pub(super) java_listen: String,
    pub(super) tokens: Mutex<Vec<Token>>,
    pub(super) peers: Mutex<HashMap<String, Arc<Peer>>>,
    pub(super) motds: Mutex<HashMap<String, (String, String)>>,
    pub guard: Arc<Guard>,
    java: Mutex<HashMap<String, (Arc<Peer>, String)>>,
    bedrock: Mutex<HashMap<u16, Bedrock>>,
    keys: Mutex<HashMap<[u8; 8], Arc<Peer>>>,
    flows: Mutex<Flows>,
    next_flow: AtomicU32,
    pub udp: Arc<UdpSocket>,
}

impl Hub {
    pub fn new(config: config::ServerConfig, udp: Arc<UdpSocket>) -> Self {
        Hub {
            listen: config.listen,
            java_listen: config.java_listen,
            guard: Guard::new(config.protection, &config.blocks),
            tokens: Mutex::new(config.tokens),
            peers: Mutex::new(HashMap::new()),
            motds: Mutex::new(HashMap::new()),
            java: Mutex::new(HashMap::new()),
            bedrock: Mutex::new(HashMap::new()),
            keys: Mutex::new(HashMap::new()),
            flows: Mutex::new(Flows::default()),
            next_flow: AtomicU32::new(1),
            udp,
        }
    }

    pub fn token(&self, id: &str) -> Option<(String, Vec<u8>)> {
        let tokens = self.tokens.lock().unwrap();
        let token = tokens.iter().find(|t| t.id == id)?;
        Some((token.name.clone(), crate::auth::unhex(&token.secret)?))
    }

    pub fn peer(&self, name: &str) -> Option<Arc<Peer>> {
        self.peers.lock().unwrap().get(name).cloned()
    }

    pub fn peer_by_key(&self, key: &[u8; 8]) -> Option<Arc<Peer>> {
        self.keys.lock().unwrap().get(key).cloned()
    }

    pub fn join(&self, peer: Arc<Peer>) {
        let old = self.peer(&peer.name);
        if let Some(old) = old {
            self.leave(&old);
            old.gone.notify_one();
        }
        self.keys.lock().unwrap().insert(peer.key, peer.clone());
        self.peers.lock().unwrap().insert(peer.name.clone(), peer);
    }

    pub fn leave(&self, peer: &Arc<Peer>) {
        {
            let mut peers = self.peers.lock().unwrap();
            if peers.get(&peer.name).is_some_and(|p| Arc::ptr_eq(p, peer)) {
                peers.remove(&peer.name);
            }
        }
        self.keys.lock().unwrap().remove(&peer.key);
        self.java.lock().unwrap().retain(|_, (p, _)| !Arc::ptr_eq(p, peer));
        self.bedrock.lock().unwrap().retain(|_, b| {
            let keep = !Arc::ptr_eq(&b.peer, peer);
            if !keep {
                b.task.abort();
            }
            keep
        });
        let mut flows = self.flows.lock().unwrap();
        let gone: Vec<u32> = flows.by_id.iter().filter(|(_, f)| Arc::ptr_eq(&f.peer, peer)).map(|(id, _)| *id).collect();
        for id in gone {
            if let Some(flow) = flows.by_id.remove(&id) {
                flows.by_player.remove(&(flow.port, flow.player));
                flow.meter.players.fetch_sub(1, Ordering::Relaxed);
            }
        }
    }

    pub async fn register(self: &Arc<Self>, peer: &Arc<Peer>, offers: Vec<Offer>) -> Vec<Outcome> {
        let meters: HashMap<String, Arc<Meter>> =
            peer.tunnels.lock().unwrap().drain(..).map(|t| (t.offer.name, t.meter)).collect();
        self.java.lock().unwrap().retain(|_, (p, _)| !Arc::ptr_eq(p, peer));
        self.bedrock.lock().unwrap().retain(|port, b| {
            let keep = !Arc::ptr_eq(&b.peer, peer)
                || offers.iter().any(|o| o.kind != Kind::Java && o.port == Some(*port) && o.name == b.tunnel);
            if !keep {
                b.task.abort();
            }
            keep
        });
        let mut live = Vec::with_capacity(offers.len());
        for offer in offers {
            let meter = meters.get(&offer.name).cloned().unwrap_or_default();
            let error = self.claim(peer, &offer, &meter).await.err();
            live.push(Live { offer, error, meter });
        }
        self.keep_motds(peer, &live);
        let outcomes = live.iter().map(|t| Outcome { name: t.offer.name.clone(), error: t.error.clone() }).collect();
        *peer.tunnels.lock().unwrap() = live;
        outcomes
    }

    async fn claim(self: &Arc<Self>, peer: &Arc<Peer>, offer: &Offer, meter: &Arc<Meter>) -> Result<(), String> {
        match offer.kind {
            Kind::Java => {
                let host = offer.host.as_deref().map(minecraft::normalize).unwrap_or_default();
                if !minecraft::valid_host(&host) {
                    return Err(format!("{host:?} is not a valid hostname"));
                }
                let mut java = self.java.lock().unwrap();
                match java.get(&host) {
                    Some((owner, _)) if !Arc::ptr_eq(owner, peer) => {
                        Err(format!("{host} is already used by client {}", owner.name))
                    }
                    Some(_) => Err(format!("{host} is listed twice")),
                    None => {
                        java.insert(host, (peer.clone(), offer.name.clone()));
                        Ok(())
                    }
                }
            }
            Kind::Bedrock | Kind::Udp => {
                let port = offer.port.filter(|p| *p != 0).ok_or("a UDP tunnel needs a port")?;
                if self.udp.local_addr().is_ok_and(|a| a.port() == port) {
                    return Err(format!("UDP port {port} is Porter's own port"));
                }
                if let Some(taken) = self.bedrock_owner(port, peer, &offer.name) {
                    return taken;
                }
                let socket = UdpSocket::bind(("0.0.0.0", port))
                    .await
                    .map_err(|e| format!("can't open UDP port {port} on the server: {e}"))?;
                let task = tokio::spawn(bedrock::public(
                    Arc::new(socket),
                    port,
                    self.clone(),
                    peer.clone(),
                    offer.name.clone(),
                    meter.clone(),
                ));
                let mut bedrock = self.bedrock.lock().unwrap();
                if bedrock.contains_key(&port) {
                    task.abort();
                    return Err(format!("UDP port {port} was taken a moment ago"));
                }
                bedrock.insert(port, Bedrock { peer: peer.clone(), tunnel: offer.name.clone(), task });
                Ok(())
            }
        }
    }

    fn bedrock_owner(&self, port: u16, peer: &Arc<Peer>, name: &str) -> Option<Result<(), String>> {
        let bedrock = self.bedrock.lock().unwrap();
        let held = bedrock.get(&port)?;
        if Arc::ptr_eq(&held.peer, peer) && held.tunnel == name {
            return Some(Ok(()));
        }
        Some(Err(format!("UDP port {port} is already used by client {}", held.peer.name)))
    }

    fn keep_motds(&self, peer: &Arc<Peer>, live: &[Live]) {
        let mut motds = self.motds.lock().unwrap();
        motds.retain(|_, (owner, _)| owner != &peer.name);
        for tunnel in live.iter().filter(|t| t.error.is_none()) {
            let (Some(host), Some(motd)) = (&tunnel.offer.host, &tunnel.offer.motd) else { continue };
            if motd.len() <= MOTD_SIZE {
                motds.insert(minecraft::normalize(host), (peer.name.clone(), motd.clone()));
            }
        }
    }

    fn lookup<T: Clone>(map: &HashMap<String, T>, host: &str) -> Option<T> {
        map.get(host).or_else(|| minecraft::wildcards(host).find_map(|w| map.get(&w))).cloned()
    }

    pub fn route(&self, host: &str) -> Option<(Arc<Peer>, String, Arc<Meter>)> {
        let (peer, tunnel) = Self::lookup(&self.java.lock().unwrap(), host)?;
        let meter = peer.meter(&tunnel)?;
        Some((peer, tunnel, meter))
    }

    pub fn motd(&self, host: &str) -> Option<String> {
        Self::lookup(&self.motds.lock().unwrap(), host).map(|(_, motd)| motd)
    }

    pub fn has_flow(&self, port: u16, player: SocketAddr) -> bool {
        self.flows.lock().unwrap().by_player.contains_key(&(port, player))
    }

    pub fn flow_for(
        &self,
        port: u16,
        player: SocketAddr,
        peer: &Arc<Peer>,
        socket: &Arc<UdpSocket>,
        meter: &Arc<Meter>,
    ) -> (u32, bool) {
        let mut flows = self.flows.lock().unwrap();
        if let Some(id) = flows.by_player.get(&(port, player)).copied() {
            if let Some(flow) = flows.by_id.get_mut(&id) {
                flow.last = Instant::now();
                return (id, false);
            }
        }
        let id = loop {
            let id = self.next_flow.fetch_add(1, Ordering::Relaxed);
            if id != 0 && !flows.by_id.contains_key(&id) {
                break id;
            }
        };
        meter.players.fetch_add(1, Ordering::Relaxed);
        flows.by_player.insert((port, player), id);
        flows.by_id.insert(
            id,
            Flow {
                peer: peer.clone(),
                port,
                player,
                socket: socket.clone(),
                meter: meter.clone(),
                last: Instant::now(),
            },
        );
        (id, true)
    }

    pub fn flow_back(&self, id: u32, peer: &Arc<Peer>) -> Option<(Arc<UdpSocket>, SocketAddr, Arc<Meter>)> {
        let mut flows = self.flows.lock().unwrap();
        let flow = flows.by_id.get_mut(&id)?;
        if !Arc::ptr_eq(&flow.peer, peer) {
            return None;
        }
        flow.last = Instant::now();
        Some((flow.socket.clone(), flow.player, flow.meter.clone()))
    }

    pub fn sweep(&self) {
        self.guard.sweep();
        let mut flows = self.flows.lock().unwrap();
        let idle: Vec<u32> = flows.by_id.iter().filter(|(_, f)| f.last.elapsed() > FLOW_IDLE).map(|(id, _)| *id).collect();
        for id in idle {
            if let Some(flow) = flows.by_id.remove(&id) {
                flows.by_player.remove(&(flow.port, flow.player));
                flow.meter.players.fetch_sub(1, Ordering::Relaxed);
            }
        }
    }
}
