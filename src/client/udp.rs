use crate::limit::Way;
use crate::pump::Meter;
use std::collections::HashMap;
use std::sync::atomic::Ordering;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use tokio::net::UdpSocket;
use tokio::task::JoinHandle;

const BUFFER: usize = 65536;
const IDLE: Duration = Duration::from_secs(60);
const HELD_FOR: Duration = Duration::from_secs(5);
const HELD_PACKETS: usize = 8;
const HELD_FLOWS: usize = 64;

struct Local {
    socket: Arc<UdpSocket>,
    meter: Arc<Meter>,
    last: Arc<Mutex<Instant>>,
    task: JoinHandle<()>,
}

#[derive(Default)]
struct Table {
    open: HashMap<u32, Local>,
    held: HashMap<u32, (Instant, Vec<Vec<u8>>)>,
}

pub struct Flows {
    udp: Arc<UdpSocket>,
    key: Mutex<Option<[u8; 8]>>,
    table: Mutex<Table>,
}

impl Flows {
    pub fn new(udp: Arc<UdpSocket>) -> Self {
        Flows { udp, key: Mutex::new(None), table: Mutex::new(Table::default()) }
    }

    pub fn set_key(&self, key: [u8; 8]) {
        *self.key.lock().unwrap() = Some(key);
    }

    pub async fn keepalive(&self) {
        let Some(key) = *self.key.lock().unwrap() else { return };
        let mut packet = [0u8; 12];
        packet[..8].copy_from_slice(&key);
        let _ = self.udp.send(&packet).await;
    }

    pub async fn from_server(self: Arc<Self>) {
        let mut buf = vec![0u8; BUFFER];
        loop {
            let n = match self.udp.recv(&mut buf).await {
                Ok(n) => n,
                Err(_) => {
                    tokio::time::sleep(Duration::from_millis(10)).await;
                    continue;
                }
            };
            if n < 4 {
                continue;
            }
            let id = u32::from_be_bytes(buf[..4].try_into().unwrap());
            let target = {
                let mut table = self.table.lock().unwrap();
                match table.open.get(&id) {
                    Some(local) => {
                        *local.last.lock().unwrap() = Instant::now();
                        Some((local.socket.clone(), local.meter.clone()))
                    }
                    None => {
                        hold(&mut table, id, &buf[4..n]);
                        None
                    }
                }
            };
            if let Some((socket, meter)) = target {
                if !meter.limit.allow(Way::In, n - 4) {
                    continue;
                }
                meter.inbound.fetch_add((n - 4) as u64, Ordering::Relaxed);
                let _ = socket.send(&buf[4..n]).await;
            }
        }
    }

    pub async fn open(self: Arc<Self>, id: u32, to: String, meter: Arc<Meter>) {
        let Some(key) = *self.key.lock().unwrap() else { return };
        let Some(addr) = tokio::net::lookup_host(&to).await.ok().and_then(|mut a| a.next()) else {
            eprintln!("Can't find {to} for a Bedrock player");
            return;
        };
        let Ok(socket) = UdpSocket::bind(if addr.is_ipv4() { "0.0.0.0:0" } else { "[::]:0" }).await else { return };
        if socket.connect(addr).await.is_err() {
            return;
        }
        let socket = Arc::new(socket);
        let last = Arc::new(Mutex::new(Instant::now()));
        let task = tokio::spawn(back(socket.clone(), self.udp.clone(), key, id, meter.clone(), last.clone()));
        meter.players.fetch_add(1, Ordering::Relaxed);
        let held = {
            let mut table = self.table.lock().unwrap();
            if let Some(old) = table.open.insert(id, Local { socket: socket.clone(), meter, last, task }) {
                close(old);
            }
            table.held.remove(&id)
        };
        for packet in held.map(|(_, p)| p).unwrap_or_default() {
            let _ = socket.send(&packet).await;
        }
    }

    pub async fn sweep(self: Arc<Self>) {
        let mut tick = tokio::time::interval(Duration::from_secs(10));
        loop {
            tick.tick().await;
            let mut table = self.table.lock().unwrap();
            let idle: Vec<u32> =
                table.open.iter().filter(|(_, l)| l.last.lock().unwrap().elapsed() > IDLE).map(|(id, _)| *id).collect();
            for id in idle {
                if let Some(local) = table.open.remove(&id) {
                    close(local);
                }
            }
            table.held.retain(|_, (at, _)| at.elapsed() < HELD_FOR);
        }
    }

    pub fn clear(&self) {
        let mut table = self.table.lock().unwrap();
        for (_, local) in table.open.drain() {
            close(local);
        }
        table.held.clear();
    }
}

fn close(local: Local) {
    local.task.abort();
    local.meter.players.fetch_sub(1, Ordering::Relaxed);
}

fn hold(table: &mut Table, id: u32, packet: &[u8]) {
    if !table.held.contains_key(&id) && table.held.len() >= HELD_FLOWS {
        return;
    }
    let (_, packets) = table.held.entry(id).or_insert_with(|| (Instant::now(), Vec::new()));
    if packets.len() < HELD_PACKETS {
        packets.push(packet.to_vec());
    }
}

async fn back(
    socket: Arc<UdpSocket>,
    udp: Arc<UdpSocket>,
    key: [u8; 8],
    id: u32,
    meter: Arc<Meter>,
    last: Arc<Mutex<Instant>>,
) {
    let mut buf = vec![0u8; BUFFER];
    buf[..8].copy_from_slice(&key);
    buf[8..12].copy_from_slice(&id.to_be_bytes());
    loop {
        let n = match socket.recv(&mut buf[12..]).await {
            Ok(n) => n,
            Err(_) => {
                tokio::time::sleep(Duration::from_millis(10)).await;
                continue;
            }
        };
        *last.lock().unwrap() = Instant::now();
        if !meter.limit.allow(Way::Out, n) {
            continue;
        }
        meter.outbound.fetch_add(n as u64, Ordering::Relaxed);
        let _ = udp.send(&buf[..12 + n]).await;
    }
}
