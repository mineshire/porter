use std::io;
use tokio::io::{AsyncRead, AsyncReadExt};

const MAX_PACKET: usize = 4096;

pub struct Handshake {
    pub host: String,
    pub next: i32,
    pub raw: Vec<u8>,
}

fn bad(text: &str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, text.to_string())
}

pub async fn read(stream: &mut (impl AsyncRead + Unpin)) -> io::Result<Handshake> {
    let mut raw = Vec::with_capacity(64);
    let mut len = 0usize;
    for shift in 0..3 {
        let byte = stream.read_u8().await?;
        if shift == 0 && byte == 0xFE {
            return Err(bad("legacy ping"));
        }
        raw.push(byte);
        len |= ((byte & 0x7F) as usize) << (7 * shift);
        if byte & 0x80 == 0 {
            break;
        }
        if shift == 2 {
            return Err(bad("packet length too long"));
        }
    }
    if len == 0 || len > MAX_PACKET {
        return Err(bad("bad packet length"));
    }
    let start = raw.len();
    raw.resize(start + len, 0);
    stream.read_exact(&mut raw[start..]).await?;
    let (host, next) = parse(&raw[start..]).ok_or_else(|| bad("not a Minecraft handshake"))?;
    Ok(Handshake { host, next, raw })
}

pub fn parse(body: &[u8]) -> Option<(String, i32)> {
    let mut at = 0;
    if varint(body, &mut at)? != 0 {
        return None;
    }
    varint(body, &mut at)?;
    let len = usize::try_from(varint(body, &mut at)?).ok()?;
    let host = std::str::from_utf8(body.get(at..at.checked_add(len)?)?).ok()?;
    at += len;
    body.get(at..at + 2)?;
    at += 2;
    let next = varint(body, &mut at)?;
    Some((normalize(host), next))
}

pub fn normalize(host: &str) -> String {
    host.split('\0').next().unwrap_or("").trim_end_matches('.').to_ascii_lowercase()
}

pub fn valid_host(host: &str) -> bool {
    !host.is_empty()
        && host.len() <= 253
        && host.split('.').all(|label| {
            !label.is_empty()
                && label.len() <= 63
                && !label.starts_with('-')
                && !label.ends_with('-')
                && label.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
        })
}

fn varint(bytes: &[u8], at: &mut usize) -> Option<i32> {
    let mut value = 0u32;
    for shift in 0..5 {
        let byte = *bytes.get(*at)?;
        *at += 1;
        value |= ((byte & 0x7F) as u32) << (7 * shift);
        if byte & 0x80 == 0 {
            return Some(value as i32);
        }
    }
    None
}

fn write_varint(out: &mut Vec<u8>, value: i32) {
    let mut value = value as u32;
    loop {
        if value & !0x7F == 0 {
            out.push(value as u8);
            return;
        }
        out.push((value as u8 & 0x7F) | 0x80);
        value >>= 7;
    }
}

pub fn disconnect(text: &str) -> Vec<u8> {
    let json = serde_json::json!({ "text": text }).to_string();
    let mut body = vec![0x00];
    write_varint(&mut body, json.len() as i32);
    body.extend_from_slice(json.as_bytes());
    let mut out = Vec::with_capacity(body.len() + 3);
    write_varint(&mut out, body.len() as i32);
    out.extend_from_slice(&body);
    out
}

#[cfg(test)]
pub fn handshake(host: &str, next: i32) -> Vec<u8> {
    let mut body = vec![0x00];
    write_varint(&mut body, 769);
    write_varint(&mut body, host.len() as i32);
    body.extend_from_slice(host.as_bytes());
    body.extend_from_slice(&25565u16.to_be_bytes());
    write_varint(&mut body, next);
    let mut out = Vec::new();
    write_varint(&mut out, body.len() as i32);
    out.extend_from_slice(&body);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn reads_the_address_players_typed() {
        let bytes = handshake("Survival.Example.com.", 2);
        let read = read(&mut bytes.as_slice()).await.unwrap();
        assert_eq!(read.host, "survival.example.com");
        assert_eq!(read.next, 2);
        assert_eq!(read.raw, bytes);
    }

    #[test]
    fn drops_forge_markers_after_the_hostname() {
        let bytes = handshake("play.example.com\0FML3\0", 2);
        assert_eq!(parse(&bytes[1..]).unwrap().0, "play.example.com");
    }

    #[tokio::test]
    async fn refuses_a_legacy_ping_and_junk() {
        assert!(read(&mut [0xFEu8, 0x01].as_slice()).await.is_err());
        assert!(read(&mut [0x03u8, 0x01, 0x02, 0x03].as_slice()).await.is_err());
    }

    #[test]
    fn a_disconnect_packet_carries_its_length() {
        let packet = disconnect("No server");
        assert_eq!(packet[0] as usize, packet.len() - 1);
        assert_eq!(packet[1], 0x00);
    }
}
