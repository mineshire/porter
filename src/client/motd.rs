use super::State;
use crate::config::{ClientConfig, Kind};
use crate::paths;
use serde::Deserialize;
use serde_json::{json, Value};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, SystemTime};
use tokio::net::TcpStream;
use tokio::time::timeout;

pub const TEXT: &str = "motd.txt";
pub const SETTINGS: &str = "motd.json";
pub const ICON: &str = "icon.png";
pub const TEXT_TEMPLATE: &str = "\\u00a77This server is offline.\\n\\u00a78Try again later.\n";
pub const SETTINGS_TEMPLATE: &str = r#"{
  "version": "&cOffline",
  "showPlayers": false,
  "online": 0,
  "maxPlayers": 0,
  "hover": []
}
"#;
const LARGEST: usize = 32767;
const CHECK: Duration = Duration::from_secs(10);
const PROBE: Duration = Duration::from_secs(2);
const CODES: &str = "0123456789abcdefklmnorABCDEFKLMNOR";

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Settings {
    #[serde(default = "offline")]
    pub version: String,
    #[serde(default)]
    pub show_players: bool,
    #[serde(default)]
    pub online: u32,
    #[serde(default)]
    pub max_players: u32,
    #[serde(default)]
    pub hover: Vec<String>,
}

impl Default for Settings {
    fn default() -> Self {
        Settings { version: offline(), show_players: false, online: 0, max_players: 0, hover: Vec::new() }
    }
}

fn offline() -> String {
    "Offline".to_string()
}

pub fn folder() -> PathBuf {
    let config = paths::config();
    config.parent().map(PathBuf::from).unwrap_or_else(|| PathBuf::from("/etc/porter")).join("motd")
}

pub fn decode(text: &str) -> Value {
    let text = text.trim_end();
    if text.starts_with('{') || text.starts_with('[') {
        if let Ok(component) = serde_json::from_str::<Value>(text) {
            return component;
        }
    }
    Value::String(plain(text))
}

pub fn plain(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '\\' => match chars.next() {
                Some('n') => out.push('\n'),
                Some('u') => {
                    let hex: String = chars.by_ref().take(4).collect();
                    match u32::from_str_radix(&hex, 16).ok().and_then(char::from_u32) {
                        Some(decoded) => out.push(decoded),
                        None => {
                            out.push_str("\\u");
                            out.push_str(&hex);
                        }
                    }
                }
                Some(other) => out.push(other),
                None => out.push('\\'),
            },
            '&' if chars.peek().is_some_and(|n| CODES.contains(*n)) => out.push('§'),
            _ => out.push(c),
        }
    }
    out
}

pub fn load() -> Result<String, String> {
    let dir = folder();
    let path = dir.join(TEXT);
    let text = std::fs::read_to_string(&path)
        .map_err(|e| format!("Can't read {}: {e}. Make it again with: porter motd on", path.display()))?;
    let settings = settings(&dir.join(SETTINGS))?;
    let sample: Vec<Value> = settings
        .hover
        .iter()
        .map(|line| json!({ "name": plain(line), "id": "00000000-0000-0000-0000-000000000000" }))
        .collect();
    let mut status = json!({
        "version": { "name": plain(&settings.version), "protocol": if settings.show_players { 0 } else { -1 } },
        "players": { "max": settings.max_players, "online": settings.online, "sample": sample },
        "description": decode(&text),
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

pub fn settings(path: &Path) -> Result<Settings, String> {
    match std::fs::read_to_string(path) {
        Ok(text) => serde_json::from_str(&text).map_err(|e| format!("{} is not valid: {e}", path.display())),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Settings::default()),
        Err(e) => Err(format!("Can't read {}: {e}", path.display())),
    }
}

pub fn icon(path: &Path) -> Result<Option<String>, String> {
    let bytes = match std::fs::read(path) {
        Ok(bytes) => bytes,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(format!("Can't read {}: {e}", path.display())),
    };
    let png = bytes.starts_with(b"\x89PNG\r\n\x1a\n") && bytes.get(12..16) == Some(b"IHDR");
    let size = bytes
        .get(16..24)
        .map(|s| (u32::from_be_bytes(s[..4].try_into().unwrap()), u32::from_be_bytes(s[4..].try_into().unwrap())));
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

pub fn watched(config: &ClientConfig) -> Vec<(String, String)> {
    if !config.motd {
        return Vec::new();
    }
    config.tunnels.iter().filter(|t| t.kind == Kind::Java).map(|t| (t.name.clone(), t.to.clone())).collect()
}

fn stamps(on: bool) -> Vec<Option<SystemTime>> {
    if !on {
        return Vec::new();
    }
    [TEXT, SETTINGS, ICON].iter().map(|f| std::fs::metadata(folder().join(f)).and_then(|m| m.modified()).ok()).collect()
}

async fn reachable(to: &str) -> bool {
    matches!(timeout(PROBE, TcpStream::connect(to)).await, Ok(Ok(_)))
}

pub async fn watch(state: Arc<State>) {
    let mut seen = None;
    let mut tick = tokio::time::interval(CHECK);
    loop {
        tick.tick().await;
        let config = state.config.borrow().clone();
        let mut down = Vec::new();
        for (name, to) in watched(&config) {
            if !reachable(&to).await {
                down.push(name);
            }
        }
        *state.down.lock().unwrap() = down;
        let now = Some(stamps(config.motd));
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
    fn a_pasted_server_properties_line_turns_into_text() {
        let pasted = "Selam Kanka NAber\\u00a79sevil\\u015fiyorsun\\nIkinci &asatir";
        assert_eq!(decode(pasted), Value::String("Selam Kanka NAber§9sevilşiyorsun\nIkinci §asatir".into()));
        assert_eq!(decode("Tom & Jerry\n"), Value::String("Tom & Jerry".into()));
        assert_eq!(decode("§cRed"), Value::String("§cRed".into()));
    }

    #[test]
    fn a_pasted_text_component_stays_a_component() {
        assert_eq!(decode(r#"{"text":"Hi","color":"red"}"#)["color"], "red");
    }

    #[test]
    fn the_templates_read_back() {
        assert_eq!(decode(TEXT_TEMPLATE), Value::String("§7This server is offline.\n§8Try again later.".into()));
        let settings: Settings = serde_json::from_str(SETTINGS_TEMPLATE).unwrap();
        assert_eq!(plain(&settings.version), "§cOffline");
        assert!(!settings.show_players);
    }
}
