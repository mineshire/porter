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
    let _ = std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o660));
    if let Some((uid, gid)) = paths::owner() {
        let _ = std::os::unix::fs::chown(&path, Some(uid), Some(gid));
    }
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

pub async fn answer_all(mut asks: mpsc::Receiver<Ask>, answer: impl Fn(&str) -> Value) {
    while let Some((command, back)) = asks.recv().await {
        if let Some(cursor) = command.strip_prefix("logs") {
            let cursor = cursor.trim().to_string();
            let reply = tokio::task::spawn_blocking(move || crate::journal::read(&cursor))
                .await
                .unwrap_or_else(|_| serde_json::json!({ "error": "Reading the log stopped unexpectedly" }));
            let _ = back.send(reply);
            continue;
        }
        let Some(mode) = command.strip_prefix("update") else {
            let _ = back.send(answer(&command));
            continue;
        };
        let players = crate::update::players(&answer("status"));
        let reply = crate::update::requested(mode.trim() == "now", players).await;
        let restart = reply["updated"].is_string();
        let _ = back.send(reply);
        if restart {
            tokio::time::sleep(Duration::from_millis(300)).await;
            std::process::exit(0);
        }
    }
}

pub fn ask(command: &str) -> Result<Value, String> {
    ask_within(command, Duration::from_secs(5))
}

pub fn ask_within(command: &str, wait: Duration) -> Result<Value, String> {
    let mut stream = std::os::unix::net::UnixStream::connect(paths::socket()).map_err(|e| match e.kind() {
        ErrorKind::PermissionDenied => paths::denied(),
        _ => "Porter isn't running. Start it with: sudo systemctl start porter".to_string(),
    })?;
    let _ = stream.set_read_timeout(Some(wait));
    stream.write_all(format!("{command}\n").as_bytes()).map_err(|e| e.to_string())?;
    let mut line = String::new();
    BufReader::new(stream).read_line(&mut line).map_err(|e| format!("Porter didn't answer: {e}"))?;
    serde_json::from_str(&line).map_err(|e| format!("Porter gave an answer that can't be read: {e}"))
}
