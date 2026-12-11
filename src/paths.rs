use std::path::PathBuf;

pub fn denied() -> String {
    "You aren't in the porter group. Run: sudo usermod -aG porter $USER, then log out and back in.".to_string()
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
