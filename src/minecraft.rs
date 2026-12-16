use std::io;
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt};

const MAX_PACKET: usize = 4096;

pub struct Handshake {
    pub host: String,
    pub next: i32,
    pub protocol: i32,
    pub raw: Vec<u8>,
}

fn bad(text: &str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, text.to_string())
}

async fn frame(stream: &mut (impl AsyncRead + Unpin)) -> io::Result<(Vec<u8>, usize)> {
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
    Ok((raw, start))
}

pub async fn read(stream: &mut (impl AsyncRead + Unpin)) -> io::Result<Handshake> {
    let (raw, start) = frame(stream).await?;
    let (host, next) = parse(&raw[start..]).ok_or_else(|| bad("not a Minecraft handshake"))?;
    let protocol = protocol(&raw[start..]).unwrap_or(0);
    Ok(Handshake { host, next, protocol, raw })
}

pub async fn answer_status(stream: &mut (impl AsyncRead + AsyncWrite + Unpin), status: &str) -> io::Result<()> {
    let (request, start) = frame(stream).await?;
    if request.get(start) != Some(&0x00) {
        return Err(bad("not a status request"));
    }
    stream.write_all(&text_packet(status)).await?;
    let (ping, start) = frame(stream).await?;
    if ping.get(start) == Some(&0x01) {
        stream.write_all(&ping).await?;
    }
    Ok(())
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

fn protocol(body: &[u8]) -> Option<i32> {
    let mut at = 0;
    varint(body, &mut at)?;
    varint(body, &mut at)
}

pub fn with_protocol(status: &str, protocol: i32) -> String {
    let Ok(mut value) = serde_json::from_str::<serde_json::Value>(status) else { return status.to_string() };
    if value["version"]["protocol"] != 0 {
        return status.to_string();
    }
    value["version"]["protocol"] = protocol.into();
    value.to_string()
}

pub fn normalize(host: &str) -> String {
    host.split('\0').next().unwrap_or("").trim_end_matches('.').to_ascii_lowercase()
}

pub fn valid_host(host: &str) -> bool {
    match host.strip_prefix("*.") {
        Some(rest) => rest.contains('.') && plain_host(rest),
        None => plain_host(host),
    }
}

pub fn wildcards(host: &str) -> impl Iterator<Item = String> + '_ {
    host.match_indices('.').map(move |(at, _)| format!("*{}", &host[at..]))
}

fn plain_host(host: &str) -> bool {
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
    text_packet(&serde_json::json!({ "text": text }).to_string())
}

fn text_packet(text: &str) -> Vec<u8> {
    let mut body = vec![0x00];
    write_varint(&mut body, text.len() as i32);
    body.extend_from_slice(text.as_bytes());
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
        assert_eq!(read.protocol, 769);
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
    fn wildcards_go_from_the_closest_name_outwards() {
        let found: Vec<String> = wildcards("a.b.example.com").collect();
        assert_eq!(found, ["*.b.example.com", "*.example.com", "*.com"]);
        assert!(valid_host("*.example.com"));
        assert!(!valid_host("*.com"));
        assert!(!valid_host("a.*.example.com"));
    }

    #[tokio::test]
    async fn answers_a_status_request_and_its_ping() {
        let (mut player, mut porter) = tokio::io::duplex(4096);
        let status = r#"{"description":{"text":"Offline"}}"#;
        let served = tokio::spawn(async move { answer_status(&mut porter, status).await });
        player.write_all(&[0x01, 0x00, 0x09, 0x01, 1, 2, 3, 4, 5, 6, 7, 8]).await.unwrap();
        let (reply, start) = frame(&mut player).await.unwrap();
        assert_eq!(reply[start], 0x00);
        assert!(String::from_utf8_lossy(&reply).contains("Offline"));
        let (pong, start) = frame(&mut player).await.unwrap();
        assert_eq!(&pong[start..], &[0x01, 1, 2, 3, 4, 5, 6, 7, 8]);
        served.await.unwrap().unwrap();
    }

    #[test]
    fn a_status_asking_for_the_players_protocol_gets_it() {
        let shown = with_protocol(r#"{"version":{"name":"x","protocol":0}}"#, 769);
        assert!(shown.contains(r#""protocol":769"#));
        let kept = r#"{"version":{"name":"x","protocol":-1}}"#;
        assert_eq!(with_protocol(kept, 769), kept);
    }

    #[test]
    fn a_disconnect_packet_carries_its_length() {
        let packet = disconnect("No server");
        assert_eq!(packet[0] as usize, packet.len() - 1);
        assert_eq!(packet[1], 0x00);
    }
}
