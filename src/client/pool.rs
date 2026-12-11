use super::session::Link;
use super::State;
use crate::proxy;
use crate::pump;
use crate::wire::{self, Opening};
use std::sync::Arc;
use std::time::Duration;
use tokio::io::AsyncWriteExt;
use tokio::net::TcpStream;
use tokio::sync::oneshot;
use tokio::time::{sleep, timeout};

const REFRESH: Duration = Duration::from_secs(30);
const HOLD: Duration = Duration::from_secs(50);
const CONNECT: Duration = Duration::from_secs(5);

pub async fn keep(link: Arc<Link>, state: Arc<State>) {
    loop {
        let Ok(stream) = wire::open(&link.server, &link.id, &link.secret, wire::DATA).await else {
            sleep(Duration::from_secs(2)).await;
            continue;
        };
        let (done, ended) = oneshot::channel();
        tokio::spawn(wait(stream, state.clone(), Some(done)));
        if let Ok(Ok(false)) = timeout(REFRESH, ended).await {
            sleep(Duration::from_secs(1)).await;
        }
    }
}

pub async fn once(link: Arc<Link>, state: Arc<State>) {
    if let Ok(stream) = wire::open(&link.server, &link.id, &link.secret, wire::DATA).await {
        wait(stream, state, None).await;
    }
}

async fn wait(mut stream: TcpStream, state: Arc<State>, done: Option<oneshot::Sender<bool>>) {
    match timeout(HOLD, wire::recv::<Opening>(&mut stream)).await {
        Ok(Ok(opening)) => {
            if let Some(done) = done {
                let _ = done.send(true);
            }
            serve(stream, opening, state).await;
        }
        Ok(Err(_)) => {
            if let Some(done) = done {
                let _ = done.send(false);
            }
        }
        Err(_) => {}
    }
}

async fn serve(stream: TcpStream, opening: Opening, state: Arc<State>) {
    let Some(tunnel) = state.target(&opening.tunnel) else { return };
    let mut local = match timeout(CONNECT, TcpStream::connect(&tunnel.to)).await {
        Ok(Ok(local)) => local,
        _ => {
            eprintln!("Can't reach {} for tunnel {}", tunnel.to, tunnel.name);
            return;
        }
    };
    let _ = local.set_nodelay(true);
    if tunnel.proxy_protocol && local.write_all(&proxy::v2(opening.player, opening.via)).await.is_err() {
        return;
    }
    pump::pump(stream, local, &state.meter(&tunnel.name)).await;
}
