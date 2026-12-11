use crate::paths;
use serde_json::Value;
use std::io::{BufRead, BufReader, ErrorKind, Write};
use std::os::unix::fs::PermissionsExt;
use std::time::Duration;
use tokio::io::{AsyncBufReadExt, AsyncWriteExt};
use tokio::net::{UnixListener, UnixStream};
use tokio::sync::{mpsc, oneshot};

pub type Ask = (String, oneshot::Sender<Value>);

pub fn listen() -> Result<mpsc::Receiver<Ask>, String> {
    let path = paths::socket();
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir).map_err(|e| format!("Can't create {}: {e}", dir.display()))?;
    }
    let _ = std::fs::remove_file(&path);
    let listener = UnixListener::bind(&path).map_err(|e| format!("Can't open {}: {e}", path.display()))?;
    let _ = std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o600));
    let (tx, rx) = mpsc::channel(16);
    tokio::spawn(async move {
        loop {
            if let Ok((stream, _)) = listener.accept().await {
                tokio::spawn(serve(stream, tx.clone()));
            }
        }
    });
    Ok(rx)
}

async fn serve(stream: UnixStream, tx: mpsc::Sender<Ask>) {
    let (read, mut write) = stream.into_split();
    let mut lines = tokio::io::BufReader::new(read).lines();
    let Ok(Some(line)) = lines.next_line().await else { return };
    let (back, answer) = oneshot::channel();
    if tx.send((line.trim().to_string(), back)).await.is_err() {
        return;
    }
    if let Ok(value) = answer.await {
        let _ = write.write_all(format!("{value}\n").as_bytes()).await;
    }
}

pub fn running() -> bool {
    std::os::unix::net::UnixStream::connect(paths::socket()).is_ok()
}

pub fn ask(command: &str) -> Result<Value, String> {
    let mut stream = std::os::unix::net::UnixStream::connect(paths::socket()).map_err(|e| match e.kind() {
        ErrorKind::PermissionDenied => "Run it with sudo.".to_string(),
        _ => "Porter isn't running. Start it with: sudo systemctl start porter".to_string(),
    })?;
    let _ = stream.set_read_timeout(Some(Duration::from_secs(5)));
    stream.write_all(format!("{command}\n").as_bytes()).map_err(|e| e.to_string())?;
    let mut line = String::new();
    BufReader::new(stream).read_line(&mut line).map_err(|e| format!("Porter didn't answer: {e}"))?;
    serde_json::from_str(&line).map_err(|e| format!("Porter gave an answer that can't be read: {e}"))
}
