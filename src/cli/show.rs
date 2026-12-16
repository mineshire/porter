use crate::config::Level;
use crate::limit;
use crate::local;
use serde_json::Value;
use std::time::{SystemTime, UNIX_EPOCH};

pub fn size(bytes: u64) -> String {
    let units = ["B", "KB", "MB", "GB", "TB"];
    let mut value = bytes as f64;
    let mut unit = 0;
    while value >= 1024.0 && unit < units.len() - 1 {
        value /= 1024.0;
        unit += 1;
    }
    if unit == 0 {
        format!("{bytes} B")
    } else {
        format!("{value:.1} {}", units[unit])
    }
}

pub fn ago(since: u64) -> String {
    let now = SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(since);
    let secs = now.saturating_sub(since);
    let (days, hours, minutes) = (secs / 86400, secs % 86400 / 3600, secs % 3600 / 60);
    if days > 0 {
        format!("{days}d {hours}h")
    } else if hours > 0 {
        format!("{hours}h {minutes}m")
    } else if minutes > 0 {
        format!("{minutes}m")
    } else {
        "under a minute".to_string()
    }
}

pub fn left(secs: u64) -> String {
    match secs {
        0..60 => format!("{secs}s"),
        60..3600 => format!("{}m", secs.div_ceil(60)),
        _ => format!("{}h {}m", secs / 3600, secs % 3600 / 60),
    }
}

fn speed(tunnel: &Value) -> String {
    tunnel["limit"].as_u64().map(limit::shown).unwrap_or_else(|| "-".to_string())
}

fn protection(value: &Value) {
    let guard = &value["protection"];
    let Ok(level) = serde_json::from_value::<Level>(guard["level"].clone()) else { return };
    println!("Protection {}", super::guard::rules_line(level));
    let number = |key: &str| guard[key].as_u64().unwrap_or(0);
    println!(
        "  {} blocked by hand, {} blocked automatically, {} connections refused in the last hour",
        number("blocked"),
        number("banned"),
        number("refused")
    );
}

pub fn table(rows: &[Vec<String>]) {
    let columns = rows.iter().map(Vec::len).max().unwrap_or(0);
    let widths: Vec<usize> = (0..columns)
        .map(|c| rows.iter().filter_map(|r| r.get(c)).map(|s| s.chars().count()).max().unwrap_or(0))
        .collect();
    for row in rows {
        let line: Vec<String> = row.iter().enumerate().map(|(c, cell)| format!("{cell:<width$}", width = widths[c])).collect();
        println!("  {}", line.join("  ").trim_end());
    }
}

fn text(value: &Value, key: &str) -> String {
    value[key].as_str().unwrap_or("").to_string()
}

fn count(value: &Value, key: &str) -> u64 {
    value["meter"][key].as_u64().unwrap_or(0)
}

fn address(tunnel: &Value) -> String {
    match tunnel["host"].as_str() {
        Some(host) => host.to_string(),
        None => format!("UDP {}", tunnel["port"].as_u64().unwrap_or(0)),
    }
}

fn players(tunnel: &Value) -> String {
    match tunnel["error"].as_str() {
        Some(error) => format!("refused: {error}"),
        None => count(tunnel, "players").to_string(),
    }
}

pub fn status() -> Result<(), String> {
    let value = local::ask("status")?;
    match value["role"].as_str() {
        Some("server") => {
            println!(
                "Porter server: clients on {}, Java players on {}",
                text(&value, "listen"),
                text(&value, "javaListen")
            );
            protection(&value);
            clients_of(&value);
            Ok(())
        }
        Some("client") => {
            client(&value);
            Ok(())
        }
        _ => Err(text(&value, "error")),
    }
}

pub fn clients_of(value: &Value) {
    let clients = value["clients"].as_array().cloned().unwrap_or_default();
    if clients.is_empty() {
        println!("\nNo clients connected. Make a token for one with: porter token new <name>");
        return;
    }
    for client in clients {
        let rtt = client["rtt"].as_u64().map(|ms| format!(", {ms} ms")).unwrap_or_default();
        println!(
            "\n{}  from {}, connected for {}{rtt}",
            text(&client, "name"),
            text(&client, "addr"),
            ago(client["since"].as_u64().unwrap_or(0))
        );
        let tunnels = client["tunnels"].as_array().cloned().unwrap_or_default();
        if tunnels.is_empty() {
            println!("  No tunnels.");
            continue;
        }
        let mut rows =
            vec![vec!["TUNNEL".into(), "ADDRESS".into(), "PLAYERS".into(), "IN".into(), "OUT".into(), "LIMIT".into()]];
        for tunnel in &tunnels {
            rows.push(vec![
                text(tunnel, "name"),
                address(tunnel),
                players(tunnel),
                size(count(tunnel, "inbound")),
                size(count(tunnel, "outbound")),
                speed(tunnel),
            ]);
        }
        table(&rows);
    }
}

fn client(value: &Value) {
    let server = text(value, "server");
    if value["connected"].as_bool() == Some(true) {
        let rtt = value["rtt"].as_u64().map(|ms| format!(", {ms} ms")).unwrap_or_default();
        println!("Connected to {server} for {}{rtt}", ago(value["since"].as_u64().unwrap_or(0)));
    } else if server.is_empty() {
        println!("Not linked to a server. Run: porter connect <address> --token <token>");
    } else {
        println!("Not connected to {server}: {}", text(value, "error"));
    }
    tunnels_of(value);
}

pub fn tunnels_of(value: &Value) {
    let tunnels = value["tunnels"].as_array().cloned().unwrap_or_default();
    if tunnels.is_empty() {
        println!("\nNo tunnels yet. Add one with: porter add java <hostname>");
        return;
    }
    println!();
    let mut rows = vec![vec![
        "NAME".into(),
        "ADDRESS".into(),
        "TO".into(),
        "PLAYERS".into(),
        "IN".into(),
        "OUT".into(),
        "LIMIT".into(),
    ]];
    for tunnel in &tunnels {
        let mut to = text(tunnel, "to");
        if tunnel["proxyProtocol"].as_bool() == Some(true) {
            to.push_str(" (proxy protocol)");
        }
        rows.push(vec![
            text(tunnel, "name"),
            address(tunnel),
            to,
            players(tunnel),
            size(count(tunnel, "inbound")),
            size(count(tunnel, "outbound")),
            speed(tunnel),
        ]);
    }
    table(&rows);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sizes_read_like_people_write_them() {
        assert_eq!(size(512), "512 B");
        assert_eq!(size(1536), "1.5 KB");
        assert_eq!(size(5 * 1024 * 1024), "5.0 MB");
    }
}
