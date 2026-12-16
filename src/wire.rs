use crate::auth;
use crate::config::Kind;
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use std::io;
use std::net::SocketAddr;
use std::time::Duration;
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt};
use tokio::net::TcpStream;
use tokio::time::timeout;

pub const MAGIC: [u8; 4] = *b"PRTR";
pub const VERSION: u8 = 1;
pub const CONTROL: u8 = 1;
pub const DATA: u8 = 2;
pub const AUTH_TIMEOUT: Duration = Duration::from_secs(5);
const LIMIT: usize = 1 << 20;

#[derive(Serialize, Deserialize, Debug, Clone)]
#[serde(tag = "type", rename_all = "camelCase")]
pub enum Msg {
    Register { tunnels: Vec<Offer> },
    #[serde(rename_all = "camelCase")]
    Registered { results: Vec<Outcome>, udp_key: String },
    Want { count: usize },
    Flow { id: u32, tunnel: String },
    Ping {
        at: u64,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        rtt: Option<u64>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        jitter: Option<u64>,
        #[serde(default)]
        lost: u64,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        down: Vec<String>,
    },
    Pong { at: u64 },
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
pub struct Offer {
    pub name: String,
    pub kind: Kind,
    pub host: Option<String>,
    pub port: Option<u16>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub motd: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub limit: Option<u64>,
}

#[derive(Serialize, Deserialize, Debug, Clone)]
pub struct Outcome {
    pub name: String,
    pub error: Option<String>,
}

#[derive(Serialize, Deserialize, Debug, Clone)]
pub struct Opening {
    pub tunnel: String,
    pub player: SocketAddr,
    pub via: SocketAddr,
}

pub struct Greeting {
    pub kind: u8,
    pub token: String,
}

fn invalid(text: &str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, text.to_string())
}

fn refused(text: &str) -> io::Error {
    io::Error::new(io::ErrorKind::PermissionDenied, text.to_string())
}

pub fn encode<T: Serialize>(msg: &T) -> io::Result<Vec<u8>> {
    let body = serde_json::to_vec(msg)?;
    let mut out = Vec::with_capacity(4 + body.len());
    out.extend_from_slice(&(body.len() as u32).to_be_bytes());
    out.extend_from_slice(&body);
    Ok(out)
}

pub async fn send<T: Serialize>(writer: &mut (impl AsyncWrite + Unpin), msg: &T) -> io::Result<()> {
    writer.write_all(&encode(msg)?).await
}

pub async fn recv<T: DeserializeOwned>(reader: &mut (impl AsyncRead + Unpin)) -> io::Result<T> {
    let mut len = [0u8; 4];
    reader.read_exact(&mut len).await?;
    let len = u32::from_be_bytes(len) as usize;
    if len > LIMIT {
        return Err(invalid("message too large"));
    }
    let mut body = vec![0u8; len];
    reader.read_exact(&mut body).await?;
    serde_json::from_slice(&body).map_err(|e| invalid(&e.to_string()))
}

pub async fn open(server: &str, id: &str, secret: &[u8], kind: u8) -> io::Result<TcpStream> {
    let attempt = async {
        let mut stream = TcpStream::connect(server).await?;
        stream.set_nodelay(true)?;
        greet(&mut stream, id, secret, kind).await?;
        Ok(stream)
    };
    timeout(AUTH_TIMEOUT, attempt)
        .await
        .map_err(|_| io::Error::new(io::ErrorKind::TimedOut, "timed out"))?
}

async fn greet(stream: &mut TcpStream, id: &str, secret: &[u8], kind: u8) -> io::Result<()> {
    let mut hello = Vec::with_capacity(14);
    hello.extend_from_slice(&MAGIC);
    hello.push(VERSION);
    hello.push(kind);
    hello.extend_from_slice(id.as_bytes());
    stream.write_all(&hello).await?;
    let mut nonce = [0u8; 32];
    stream.read_exact(&mut nonce).await?;
    stream.write_all(&auth::sign(secret, &nonce, kind)).await?;
    let mut status = [0u8; 1];
    stream.read_exact(&mut status).await?;
    match status[0] {
        0 => Ok(()),
        1 => Err(refused("the server refused the token; check it with `porter token list` on the server")),
        2 => Err(refused("the server runs another Porter version; update both to the same version")),
        _ => Err(invalid("unexpected answer from the server")),
    }
}

pub async fn welcome(
    stream: &mut TcpStream,
    lookup: impl Fn(&str) -> Option<(String, Vec<u8>)>,
) -> io::Result<Greeting> {
    let mut hello = [0u8; 14];
    stream.read_exact(&mut hello).await?;
    if hello[..4] != MAGIC {
        return Err(invalid("not a Porter client"));
    }
    let (version, kind) = (hello[4], hello[5]);
    let id = std::str::from_utf8(&hello[6..]).map_err(|_| invalid("bad token id"))?.to_string();
    let nonce = auth::random::<32>();
    stream.write_all(&nonce).await?;
    let mut tag = [0u8; 32];
    stream.read_exact(&mut tag).await?;
    if version != VERSION {
        stream.write_all(&[2]).await?;
        return Err(invalid("version mismatch"));
    }
    if kind != CONTROL && kind != DATA {
        return Err(invalid("unknown connection kind"));
    }
    match lookup(&id) {
        Some((name, secret)) if auth::verify(&secret, &nonce, kind, &tag) => {
            stream.write_all(&[0]).await?;
            Ok(Greeting { kind, token: name })
        }
        _ => {
            stream.write_all(&[1]).await?;
            Err(refused("bad token"))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn a_message_survives_the_round_trip() {
        let msg = Msg::Flow { id: 7, tunnel: "survival".into() };
        let bytes = encode(&msg).unwrap();
        let read: Msg = recv(&mut bytes.as_slice()).await.unwrap();
        assert!(matches!(read, Msg::Flow { id: 7, ref tunnel } if tunnel == "survival"));
    }
}
