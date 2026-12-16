use super::State;
use crate::config::{Kind, Tunnel};
use crate::paths;
use serde::Deserialize;
use serde_json::{json, Value};
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, SystemTime};
use tokio::net::TcpStream;
use tokio::time::timeout;

pub const FILE: &str = "motd.json";
pub const ICON: &str = "icon.png";
pub const TEMPLATE: &str = r#"{
  "description": {
    "text": "This server is offline.\nTry again later.",
    "color": "gray"
  },
  "version": "Offline",
  "maxPlayers": 0
}
"#;
const LARGEST: usize = 32767;
const CHECK: Duration = Duration::from_secs(10);
const PROBE: Duration = Duration::from_secs(2);

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Motd {
    description: Value,
    #[serde(default = "offline")]
    version: String,
    #[serde(default)]
    max_players: u32,
}

fn offline() -> String {
    "Offline".to_string()
}

pub fn folder(tunnel: &str) -> PathBuf {
    let config = paths::config();
    config.parent().map(PathBuf::from).unwrap_or_else(|| PathBuf::from("/etc/porter")).join("motd").join(tunnel)
}

pub fn served(tunnel: &Tunnel) -> bool {
    tunnel.motd && tunnel.kind == Kind::Java
}

pub fn load(tunnel: &str) -> Result<String, String> {
    let dir = folder(tunnel);
    let path = dir.join(FILE);
    let text = std::fs::read_to_string(&path)
        .map_err(|e| format!("Can't read {}: {e}. Make it again with: porter motd on {tunnel}", path.display()))?;
    let motd: Motd = serde_json::from_str(&text).map_err(|e| format!("{} is not valid: {e}", path.display()))?;
    if !(motd.description.is_string() || motd.description.is_object() || motd.description.is_array()) {
        return Err(format!("{}: description must be text or a text component", path.display()));
    }
    let mut status = json!({
        "version": { "name": motd.version, "protocol": -1 },
        "players": { "max": motd.max_players, "online": 0 },
        "description": motd.description,
    });
    if let Some(icon) = icon(&dir.join(ICON))? {
        status["favicon"] = format!("data:image/png;base64,{icon}").into();
    }
    let status = status.to_string();
    if status.len() > LARGEST {
        return Err(format!("The message in {} is too large; use a shorter text or a smaller icon.png", dir.display()));
    }
    Ok(status)
}

fn icon(path: &PathBuf) -> Result<Option<String>, String> {
    let bytes = match std::fs::read(path) {
        Ok(bytes) => bytes,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(format!("Can't read {}: {e}", path.display())),
    };
    let png = bytes.starts_with(b"\x89PNG\r\n\x1a\n") && bytes.get(12..16) == Some(b"IHDR");
    let size = bytes.get(16..24).map(|s| (u32::from_be_bytes(s[..4].try_into().unwrap()), u32::from_be_bytes(s[4..].try_into().unwrap())));
    if !png || size != Some((64, 64)) {
        return Err(format!("{} must be a 64x64 PNG", path.display()));
    }
    Ok(Some(base64(&bytes)))
}

fn base64(bytes: &[u8]) -> String {
    const LETTERS: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let n = chunk.iter().enumerate().fold(0u32, |n, (i, b)| n | (*b as u32) << (16 - 8 * i));
        for i in 0..4 {
            if i <= chunk.len() {
                out.push(LETTERS[(n >> (18 - 6 * i) & 63) as usize] as char);
            } else {
                out.push('=');
            }
        }
    }
    out
}

fn stamps(tunnels: &[Tunnel]) -> Vec<Option<SystemTime>> {
    tunnels
        .iter()
        .filter(|t| served(t))
        .flat_map(|t| [FILE, ICON].map(|f| std::fs::metadata(folder(&t.name).join(f)).and_then(|m| m.modified()).ok()))
        .collect()
}

async fn reachable(to: &str) -> bool {
    matches!(timeout(PROBE, TcpStream::connect(to)).await, Ok(Ok(_)))
}

pub async fn watch(state: Arc<State>) {
    let mut seen = None;
    let mut tick = tokio::time::interval(CHECK);
    loop {
        tick.tick().await;
        let tunnels = state.config.borrow().tunnels.clone();
        let mut down = Vec::new();
        for tunnel in tunnels.iter().filter(|t| served(t)) {
            if !reachable(&tunnel.to).await {
                down.push(tunnel.name.clone());
            }
        }
        *state.down.lock().unwrap() = down;
        let now = Some(stamps(&tunnels));
        if seen.is_some() && now != seen {
            state.refresh.notify_one();
        }
        seen = now;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn encodes_base64_with_padding() {
        assert_eq!(base64(b"Man"), "TWFu");
        assert_eq!(base64(b"Ma"), "TWE=");
        assert_eq!(base64(b"M"), "TQ==");
    }

    #[test]
    fn the_template_is_a_valid_message() {
        let motd: Motd = serde_json::from_str(TEMPLATE).unwrap();
        assert_eq!(motd.version, "Offline");
        assert!(motd.description.is_object());
    }
}
