use super::paint;
use crate::health::{self, Grade};
use crate::limit;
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

pub fn table(rows: &[Vec<String>]) {
    let columns = rows.iter().map(Vec::len).max().unwrap_or(0);
    let widths: Vec<usize> =
        (0..columns).map(|c| rows.iter().filter_map(|r| r.get(c)).map(|s| paint::width(s)).max().unwrap_or(0)).collect();
    for (index, row) in rows.iter().enumerate() {
        let line: Vec<String> = row
            .iter()
            .enumerate()
            .map(|(c, cell)| format!("{cell}{}", " ".repeat(widths[c].saturating_sub(paint::width(cell)))))
            .collect();
        let line = line.join("  ").trim_end().to_string();
        println!("  {}", if index == 0 { paint::dim(&line) } else { line });
    }
}

pub fn label(name: &str) -> String {
    paint::dim(&format!("{name:<12}"))
}

pub fn grade(value: &Value) -> Option<Grade> {
    let rtt = value["rtt"].as_u64()?;
    Some(health::grade(rtt, value["jitter"].as_u64().unwrap_or(0), value["lost"].as_u64().unwrap_or(0)))
}

pub fn health(value: &Value) -> String {
    let Some(grade) = grade(value) else { return paint::dim("measuring, ready within 20 seconds") };
    let rtt = value["rtt"].as_u64().unwrap_or(0);
    let word = match grade {
        Grade::Good => paint::green("● Good"),
        Grade::Fair => paint::yellow("● Fair"),
        Grade::Poor => paint::red("● Poor"),
    };
    let jitter = value["jitter"].as_u64().map(|j| format!(", jitter {j} ms")).unwrap_or_default();
    let lost = match value["lost"].as_u64().unwrap_or(0) {
        0 => ", no lost pings".to_string(),
        n => paint::yellow(&format!(", {n} of the last 12 pings lost")),
    };
    format!("{word}  {} ms{jitter}{lost}", paint::bold(&rtt.to_string()))
}

pub fn in_game(value: &Value) -> Option<String> {
    let rtt = value["rtt"].as_u64()?;
    Some(format!("≈ your players' ping to the server + {} ms", paint::bold(&rtt.to_string())))
}

fn text(value: &Value, key: &str) -> String {
    value[key].as_str().unwrap_or("").to_string()
}

fn count(value: &Value, key: &str) -> u64 {
    value["meter"][key].as_u64().unwrap_or(0)
}

fn speed(tunnel: &Value) -> String {
    tunnel["limit"].as_u64().map(|l| paint::cyan(&limit::shown(l))).unwrap_or_else(|| paint::dim("-"))
}

fn address(tunnel: &Value) -> String {
    match tunnel["host"].as_str() {
        Some(host) => host.to_string(),
        None => format!("UDP {}", tunnel["port"].as_u64().unwrap_or(0)),
    }
}

fn players(tunnel: &Value) -> String {
    match tunnel["error"].as_str() {
        Some(error) => paint::red(&format!("refused: {error}")),
        None => match count(tunnel, "players") {
            0 => paint::dim("0"),
            n => paint::green(&n.to_string()),
        },
    }
}

pub fn clients_of(value: &Value) {
    let clients = value["clients"].as_array().cloned().unwrap_or_default();
    if clients.is_empty() {
        println!("\n{}", paint::dim("No clients connected. Make a token for one with: porter token new <name>"));
        return;
    }
    for client in clients {
        println!(
            "\n{}  {}",
            paint::bold(&text(&client, "name")),
            paint::dim(&format!(
                "from {}, connected for {}",
                text(&client, "addr"),
                ago(client["since"].as_u64().unwrap_or(0))
            ))
        );
        println!("  {}{}", label("Health"), health(&client));
        if let Some(line) = in_game(&client) {
            println!("  {}{line}", label("In game"));
        }
        let tunnels = client["tunnels"].as_array().cloned().unwrap_or_default();
        if tunnels.is_empty() {
            println!("  {}", paint::dim("No tunnels."));
            continue;
        }
        println!();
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

pub fn tunnels_of(value: &Value) {
    let tunnels = value["tunnels"].as_array().cloned().unwrap_or_default();
    if tunnels.is_empty() {
        println!("\n{}", paint::dim("No tunnels yet. Add one with: porter add java <hostname>"));
        return;
    }
    let down: Vec<String> = value["down"]
        .as_array()
        .map(|d| d.iter().filter_map(|n| n.as_str().map(String::from)).collect())
        .unwrap_or_default();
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
        let name = text(tunnel, "name");
        let mut to = text(tunnel, "to");
        if tunnel["proxyProtocol"].as_bool() == Some(true) {
            to.push_str(" (proxy protocol)");
        }
        if down.contains(&name) {
            to = format!("{to} {}", paint::red("stopped"));
        }
        rows.push(vec![
            name,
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
