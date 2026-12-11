use std::path::PathBuf;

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
