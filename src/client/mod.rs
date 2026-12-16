pub mod motd;
mod pool;
mod session;
mod udp;

use crate::health::Samples;
use crate::config::{self, ClientConfig, Config, Tunnel};
use crate::local;
use crate::pump::Meter;
use crate::wire::Outcome;
use serde_json::{json, Value};
use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::{SystemTime, UNIX_EPOCH};
use tokio::sync::{watch, Notify};

#[derive(Default)]
struct Status {
    connected: bool,
    since: Option<u64>,
    health: Samples,
    error: Option<String>,
    registered: u64,
    results: HashMap<String, Option<String>>,
}

pub struct State {
    config: watch::Sender<ClientConfig>,
    status: Mutex<Status>,
    meters: Mutex<HashMap<String, Arc<Meter>>>,
    down: Mutex<Vec<String>>,
    refresh: Notify,
}

pub fn now_ms() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_millis() as u64).unwrap_or(0)
}

pub async fn run(config: ClientConfig) -> Result<(), String> {
    let asks = local::listen()?;
    let state = Arc::new(State {
        config: watch::Sender::new(ClientConfig::default()),
        status: Mutex::new(Status::default()),
        meters: Mutex::new(HashMap::new()),
        down: Mutex::new(Vec::new()),
        refresh: Notify::new(),
    });
    state.take(config);
    tokio::spawn(session::keep_linked(state.clone()));
    tokio::spawn(motd::watch(state.clone()));
    let watched = state.clone();
    tokio::spawn(crate::update::watch(Arc::new(move || crate::update::players(&watched.report()))));
    local::answer_all(asks, move |command| state.answer(command)).await;
    Ok(())
}

impl State {
    fn take(&self, config: ClientConfig) {
        for tunnel in &config.tunnels {
            self.meter(&tunnel.name).limit.set(tunnel.limit);
        }
        self.config.send_replace(config);
    }

    fn health_now(&self) -> (Option<u64>, Option<u64>, u64) {
        let status = self.status.lock().unwrap();
        (status.health.latest(), status.health.jitter(), status.health.lost_count())
    }

    fn lost_ping(&self) {
        self.status.lock().unwrap().health.lost();
    }

    fn down_now(&self) -> Vec<String> {
        self.down.lock().unwrap().clone()
    }

    fn meter(&self, tunnel: &str) -> Arc<Meter> {
        self.meters.lock().unwrap().entry(tunnel.to_string()).or_default().clone()
    }

    fn target(&self, tunnel: &str) -> Option<Tunnel> {
        self.config.borrow().tunnels.iter().find(|t| t.name == tunnel).cloned()
    }

    fn fail(&self, error: String) {
        let mut status = self.status.lock().unwrap();
        status.connected = false;
        status.error = Some(error);
    }

    fn disconnected(&self) {
        let mut status = self.status.lock().unwrap();
        status.connected = false;
        if status.since.take().is_some() {
            status.health.reconnects += 1;
        }
        status.health.clear();
    }

    fn registered(&self, results: Vec<Outcome>) {
        let mut status = self.status.lock().unwrap();
        status.connected = true;
        status.since.get_or_insert(now_ms() / 1000);
        status.error = None;
        status.registered += 1;
        status.results = results.into_iter().map(|r| (r.name, r.error)).collect();
    }

    fn rtt(&self, ms: u64) {
        self.status.lock().unwrap().health.answered(ms);
    }

    fn answer(&self, command: &str) -> Value {
        match command {
            "status" => self.report(),
            "reload" => match config::load() {
                Ok(Config::Client(config)) => {
                    self.take(config);
                    json!({ "ok": true })
                }
                Ok(Config::Server(_)) => json!({ "error": "the settings file now says server; restart Porter" }),
                Err(error) => json!({ "error": error }),
            },
            other => json!({ "error": format!("unknown request {other}") }),
        }
    }

    fn report(&self) -> Value {
        let config = self.config.borrow().clone();
        let status = self.status.lock().unwrap();
        let tunnels: Vec<Value> = config
            .tunnels
            .iter()
            .map(|t| {
                json!({
                    "name": t.name,
                    "kind": t.kind,
                    "host": t.host,
                    "port": t.port,
                    "to": t.to,
                    "proxyProtocol": t.proxy_protocol,
                    "limit": t.limit,
                    "error": status.results.get(&t.name).cloned().flatten(),
                    "meter": self.meter(&t.name).json(),
                })
            })
            .collect();
        json!({
            "role": "client",
            "server": config.server,
            "connected": status.connected,
            "since": status.since,
            "rtt": status.health.latest(),
            "jitter": status.health.jitter(),
            "lost": status.health.lost_count(),
            "reconnects": status.health.reconnects,
            "motd": config.motd,
            "down": *self.down.lock().unwrap(),
            "error": status.error,
            "registered": status.registered,
            "tunnels": tunnels,
        })
    }
}
