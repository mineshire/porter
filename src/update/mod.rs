mod fetch;
mod manifest;

use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Arc;
use std::time::Duration;

pub const CURRENT: &str = env!("CARGO_PKG_VERSION");
pub const TEST: Option<&str> = option_env!("PORTER_TEST_VERSION");
const TEST_NOTE: &str = "this is a test build, which never updates itself. Go back to a release with: curl -fsSL https://mineshire.com/p/install.sh | sudo sh";

pub fn shown() -> String {
    match TEST {
        Some(test) => format!("PT{test}"),
        None => format!("P{CURRENT}"),
    }
}
const INSTALLED: &str = "/usr/local/lib/porter/";
const FIRST_CHECK: Duration = Duration::from_secs(60);
const EVERY: Duration = Duration::from_secs(6 * 60 * 60);
const QUIET_CHECK: Duration = Duration::from_secs(30);

pub struct Ready {
    pub version: String,
    staged: PathBuf,
}

fn program() -> Result<PathBuf, String> {
    std::env::current_exe().map_err(|e| format!("can't find Porter's own program file: {e}"))
}

fn folder(program: &Path) -> Result<PathBuf, String> {
    program.parent().map(Path::to_path_buf).ok_or_else(|| "Porter's program file has no folder".to_string())
}

pub fn stage() -> Result<Option<Ready>, String> {
    if TEST.is_some() {
        return Err(TEST_NOTE.into());
    }
    let program = program()?;
    let dir = folder(&program)?;
    let list = dir.join("latest.json.part");
    fetch::download(&format!("{}/latest.json", fetch::base()), &list)?;
    let text = std::fs::read_to_string(&list).map_err(|e| format!("can't read the update list: {e}"));
    let _ = std::fs::remove_file(&list);
    let manifest = manifest::parse(&text?)?;
    if !manifest::newer(&manifest.version, CURRENT) {
        return Ok(None);
    }
    let arch = std::env::consts::ARCH;
    let entry = manifest
        .files
        .get(arch)
        .ok_or_else(|| format!("P{} has no build for {arch}", manifest.version))?;
    let staged = dir.join("porter.new");
    let url = format!("{}/P{}/{}", fetch::base(), manifest.version, entry.name);
    fetch::download(&url, &staged)?;
    let checked = check(&staged, &manifest.version, arch, entry);
    if checked.is_err() {
        let _ = std::fs::remove_file(&staged);
    }
    checked?;
    Ok(Some(Ready { version: manifest.version, staged }))
}

fn check(staged: &Path, version: &str, arch: &str, entry: &manifest::Entry) -> Result<(), String> {
    let bytes = std::fs::read(staged).map_err(|e| format!("can't read the download: {e}"))?;
    let sha256 = manifest::to_hex(&Sha256::digest(&bytes));
    if !sha256.eq_ignore_ascii_case(entry.sha256.trim()) {
        return Err("the download is damaged (checksum mismatch); it was not installed".into());
    }
    manifest::verify(manifest::PUBLIC_KEY, version, arch, &sha256, &entry.signature)?;
    std::fs::set_permissions(staged, std::fs::Permissions::from_mode(0o755)).map_err(|e| e.to_string())?;
    let output = Command::new(staged).arg("version").output().map_err(|e| format!("the new version doesn't start: {e}"))?;
    if String::from_utf8_lossy(&output.stdout).trim() != format!("porter P{version}") {
        return Err("the new version doesn't report the expected number; it was not installed".into());
    }
    Ok(())
}

pub fn install(ready: Ready) -> Result<(), String> {
    let program = program()?;
    std::fs::rename(&ready.staged, &program).map_err(|e| {
        let _ = std::fs::remove_file(&ready.staged);
        format!("can't replace {}: {e}", program.display())
    })
}

pub async fn requested(now: bool, players: u64) -> Value {
    if players > 0 && !now {
        return json!({ "error": format!(
            "{players} player(s) are connected and would be disconnected. Run `porter update --now` to update anyway, or leave it: Porter updates by itself when nobody is playing."
        ) });
    }
    let ready = match tokio::task::spawn_blocking(stage).await {
        Ok(Ok(Some(ready))) => ready,
        Ok(Ok(None)) => return json!({ "current": CURRENT }),
        Ok(Err(error)) => return json!({ "error": format!("Update failed: {error}") }),
        Err(_) => return json!({ "error": "Update failed: the check stopped unexpectedly" }),
    };
    let version = ready.version.clone();
    match install(ready) {
        Ok(()) => {
            eprintln!("Updated to P{version} on request; restarting.");
            json!({ "updated": version })
        }
        Err(error) => json!({ "error": format!("Update failed: {error}") }),
    }
}

pub fn players(status: &Value) -> u64 {
    match status {
        Value::Object(map) => map
            .iter()
            .map(|(key, value)| match key.as_str() {
                "meter" => value["players"].as_u64().unwrap_or(0),
                _ => players(value),
            })
            .sum(),
        Value::Array(items) => items.iter().map(players).sum(),
        _ => 0,
    }
}

pub async fn watch(players: Arc<dyn Fn() -> u64 + Send + Sync>) {
    if TEST.is_some() {
        eprintln!("Automatic updates are off: {TEST_NOTE}");
        return;
    }
    let installed = program().is_ok_and(|p| p.starts_with(INSTALLED));
    if !installed {
        eprintln!("Automatic updates are off: Porter is not in {INSTALLED}. Run the installer again to turn them on.");
        return;
    }
    tokio::time::sleep(FIRST_CHECK).await;
    loop {
        match tokio::task::spawn_blocking(stage).await {
            Ok(Ok(Some(ready))) => {
                eprintln!("Porter P{} is downloaded and checked; it installs when no players are connected.", ready.version);
                while players() > 0 {
                    tokio::time::sleep(QUIET_CHECK).await;
                }
                let version = ready.version.clone();
                match install(ready) {
                    Ok(()) => {
                        eprintln!("Updated to P{version}; restarting.");
                        std::process::exit(0);
                    }
                    Err(error) => eprintln!("Update failed: {error}"),
                }
            }
            Ok(Ok(None)) => {}
            Ok(Err(error)) => eprintln!("Update check failed: {error}"),
            Err(_) => eprintln!("Update check stopped unexpectedly"),
        }
        tokio::time::sleep(EVERY).await;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn counts_players_in_any_status() {
        let server = json!({
            "role": "server",
            "clients": [
                { "tunnels": [ { "meter": { "players": 2 } }, { "meter": { "players": 1 } } ] },
                { "tunnels": [ { "meter": { "players": 0 } } ] }
            ]
        });
        let client = json!({ "role": "client", "tunnels": [ { "meter": { "players": 4 } } ] });
        assert_eq!(players(&server), 3);
        assert_eq!(players(&client), 4);
        assert_eq!(players(&json!({ "role": "client", "tunnels": [] })), 0);
    }
}
