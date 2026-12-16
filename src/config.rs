use crate::paths;
use serde::{Deserialize, Serialize};
use std::fs;
use std::io::{ErrorKind, Write};
use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
use std::path::Path;

pub const CONTROL_PORT: u16 = 7835;

#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Eq, Debug)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    Java,
    Bedrock,
    Udp,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(tag = "role", rename_all = "lowercase")]
pub enum Config {
    Server(ServerConfig),
    Client(ClientConfig),
}

#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct ServerConfig {
    #[serde(default = "default_listen")]
    pub listen: String,
    #[serde(default = "default_java")]
    pub java_listen: String,
    #[serde(default)]
    pub tokens: Vec<Token>,
    #[serde(default)]
    pub protection: Level,
    #[serde(default)]
    pub blocks: Vec<String>,
}

#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Eq, Debug, Default)]
#[serde(rename_all = "lowercase")]
pub enum Level {
    Off,
    Low,
    #[default]
    Medium,
    High,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct Token {
    pub name: String,
    pub id: String,
    pub secret: String,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct ClientConfig {
    #[serde(default)]
    pub server: Option<String>,
    #[serde(default)]
    pub token: Option<String>,
    #[serde(default = "default_pool")]
    pub pool: usize,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub motd: bool,
    #[serde(default)]
    pub tunnels: Vec<Tunnel>,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Tunnel {
    pub name: String,
    pub kind: Kind,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub host: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub port: Option<u16>,
    pub to: String,
    #[serde(default)]
    pub proxy_protocol: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub limit: Option<u64>,
}

fn default_listen() -> String {
    format!("0.0.0.0:{CONTROL_PORT}")
}

fn default_java() -> String {
    "0.0.0.0:25565".to_string()
}

fn default_pool() -> usize {
    4
}

impl Default for ServerConfig {
    fn default() -> Self {
        ServerConfig {
            listen: default_listen(),
            java_listen: default_java(),
            tokens: Vec::new(),
            protection: Level::default(),
            blocks: Vec::new(),
        }
    }
}

impl Default for ClientConfig {
    fn default() -> Self {
        ClientConfig { server: None, token: None, pool: default_pool(), motd: false, tunnels: Vec::new() }
    }
}

pub fn exists() -> bool {
    paths::config().symlink_metadata().is_ok()
}

pub fn load() -> Result<Config, String> {
    let path = paths::config();
    let text = fs::read_to_string(&path).map_err(|e| match e.kind() {
        ErrorKind::NotFound => {
            "Porter isn't set up yet. Run: porter init server  (or: porter init client)".to_string()
        }
        _ => io_error(&path, "read", e),
    })?;
    serde_json::from_str(&text).map_err(|e| format!("{} is not valid: {e}", path.display()))
}

pub fn save(config: &Config) -> Result<(), String> {
    let path = paths::config();
    if let Some(dir) = path.parent() {
        fs::create_dir_all(dir).map_err(|e| io_error(dir, "create", e))?;
    }
    let mut text = serde_json::to_string_pretty(config).map_err(|e| e.to_string())?;
    text.push('\n');
    let temporary = path.with_extension("json.tmp");
    let _ = fs::remove_file(&temporary);
    let mut file = fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o660)
        .open(&temporary)
        .map_err(|e| io_error(&temporary, "write", e))?;
    file.set_permissions(fs::Permissions::from_mode(0o660)).map_err(|e| io_error(&temporary, "write", e))?;
    if let Some((uid, gid)) = paths::owner() {
        let _ = std::os::unix::fs::fchown(&file, Some(uid), Some(gid));
    }
    file.write_all(text.as_bytes()).map_err(|e| io_error(&temporary, "write", e))?;
    file.sync_all().map_err(|e| io_error(&temporary, "write", e))?;
    fs::rename(&temporary, &path).map_err(|e| io_error(&path, "write", e))
}

fn io_error(path: &Path, verb: &str, error: std::io::Error) -> String {
    match error.kind() {
        ErrorKind::PermissionDenied => format!("Can't {verb} {}. {}", path.display(), paths::denied()),
        _ => format!("Can't {verb} {}: {error}", path.display()),
    }
}
