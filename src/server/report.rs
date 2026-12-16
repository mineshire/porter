use super::guard;
use super::hub::Hub;
use super::peer::Peer;
use crate::config::{self, Config};
use serde_json::{json, Value};
use std::sync::Arc;

impl Hub {
    pub fn answer(&self, command: &str) -> Value {
        if let Some(address) = command.strip_prefix("unban ") {
            return match guard::ip(address) {
                Some(ip) => json!({ "ok": self.guard.unban(ip) }),
                None => json!({ "error": format!("{address} is not an IP address") }),
            };
        }
        match command {
            "status" => self.status(),
            "blocks" => self.guard.list(),
            "reload" => match self.reload() {
                Ok(()) => json!({ "ok": true }),
                Err(error) => json!({ "error": error }),
            },
            other => json!({ "error": format!("unknown request {other}") }),
        }
    }

    fn reload(&self) -> Result<(), String> {
        let Config::Server(config) = config::load()? else {
            return Err("the settings file now says client; restart Porter".into());
        };
        self.guard.configure(config.protection, &config.blocks);
        let names: Vec<String> = config.tokens.iter().map(|t| t.name.clone()).collect();
        *self.tokens.lock().unwrap() = config.tokens;
        self.motds.lock().unwrap().retain(|_, (owner, _)| names.contains(owner));
        for peer in self.peers.lock().unwrap().values() {
            if !names.contains(&peer.name) {
                peer.gone.notify_one();
            }
        }
        Ok(())
    }

    fn status(&self) -> Value {
        let peers: Vec<Arc<Peer>> = self.peers.lock().unwrap().values().cloned().collect();
        let clients: Vec<Value> = peers
            .iter()
            .map(|peer| {
                let tunnels: Vec<Value> = peer
                    .tunnels
                    .lock()
                    .unwrap()
                    .iter()
                    .map(|t| {
                        json!({
                            "name": t.offer.name,
                            "kind": t.offer.kind,
                            "host": t.offer.host,
                            "port": t.offer.port,
                            "limit": t.offer.limit,
                            "error": t.error,
                            "meter": t.meter.json(),
                        })
                    })
                    .collect();
                json!({
                    "name": peer.name,
                    "addr": peer.addr.to_string(),
                    "since": peer.since,
                    "rtt": peer.health.lock().unwrap().0,
                    "jitter": peer.health.lock().unwrap().1,
                    "lost": peer.health.lock().unwrap().2,
                    "tunnels": tunnels,
                })
            })
            .collect();
        json!({
            "role": "server",
            "listen": self.listen,
            "javaListen": self.java_listen,
            "protection": self.guard.status(),
            "clients": clients,
        })
    }
}
