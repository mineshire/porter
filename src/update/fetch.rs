use std::path::Path;
use std::process::Command;

pub fn base() -> String {
    std::env::var("PORTER_UPDATES").unwrap_or_else(|_| "https://cargo.mineshire.com/porter".to_string())
}

pub fn download(url: &str, to: &Path) -> Result<(), String> {
    let curl = Command::new("curl")
        .args(["-fsSL", "--max-time", "300", "--retry", "2", "-o"])
        .arg(to)
        .arg(url)
        .status();
    let ok = match curl {
        Ok(status) => status.success(),
        Err(_) => Command::new("wget")
            .args(["-q", "-T", "300", "-O"])
            .arg(to)
            .arg(url)
            .status()
            .map_err(|_| "curl or wget is needed for updates; install one of them".to_string())?
            .success(),
    };
    if ok {
        Ok(())
    } else {
        let _ = std::fs::remove_file(to);
        Err(format!("couldn't download {url}"))
    }
}
