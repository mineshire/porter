use std::os::unix::fs::MetadataExt;
use std::path::PathBuf;

pub fn owner() -> Option<(u32, u32)> {
    config().parent()?.metadata().ok().map(|m| (m.uid(), m.gid()))
}

pub fn denied() -> String {
    if joined_but_not_active() {
        return "You are in the porter group, but this login started before you were added. Log out and back in, or run: newgrp porter".to_string();
    }
    "You aren't in the porter group. Run: sudo usermod -aG porter $USER, then log out and back in.".to_string()
}

fn joined_but_not_active() -> bool {
    let Some(user) = std::env::var_os("USER").and_then(|u| u.into_string().ok()) else { return false };
    let Ok(groups) = std::fs::read_to_string("/etc/group") else { return false };
    let Some((gid, members)) = groups.lines().find_map(|line| {
        let mut parts = line.split(':');
        (parts.next() == Some("porter")).then(|| (parts.nth(1).unwrap_or("").to_string(), parts.next().unwrap_or("").to_string()))
    }) else {
        return false;
    };
    let listed = members.split(',').any(|m| m == user);
    let active = std::fs::read_to_string("/proc/self/status")
        .ok()
        .and_then(|s| s.lines().find(|l| l.starts_with("Groups:")).map(|l| l.split_whitespace().skip(1).any(|g| g == gid)))
        .unwrap_or(false);
    listed && !active
}

pub fn config() -> PathBuf {
    std::env::var_os("PORTER_CONFIG")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("/etc/porter/porter.json"))
}

pub fn socket() -> PathBuf {
    std::env::var_os("PORTER_SOCKET")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("/run/porter/porter.sock"))
}
