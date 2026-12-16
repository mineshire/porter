use super::show;
use crate::config::{self, Config, Level, ServerConfig};
use crate::local;
use crate::server::guard;

pub fn run(command: &str, rest: &[String]) -> Result<(), String> {
    let Config::Server(config) = config::load()? else {
        return Err(format!("`porter {command}` works on the server. This machine is a client."));
    };
    match command {
        "protect" => protect(config, rest.first().map(String::as_str)),
        "block" => block(config, rest.first()),
        "unblock" => unblock(config, rest.first()),
        _ => blocks(&config),
    }
}

fn save(config: ServerConfig) -> Result<(), String> {
    config::save(&Config::Server(config))?;
    if local::running() {
        let answer = local::ask("reload")?;
        if let Some(error) = answer["error"].as_str() {
            return Err(error.to_string());
        }
    }
    Ok(())
}

fn level_name(level: Level) -> &'static str {
    match level {
        Level::Off => "off",
        Level::Low => "low",
        Level::Medium => "medium",
        Level::High => "high",
    }
}

pub fn rules_line(level: Level) -> String {
    match guard::rules(level) {
        None => "off: no connection limits, blocked addresses still stay out".to_string(),
        Some(r) => format!(
            "{}: {} new connections per IP in 10 s, {} open at once, {} s to send the handshake, {} minute block",
            level_name(level),
            r.rate,
            r.open,
            r.handshake.as_secs(),
            r.ban.as_secs() / 60
        ),
    }
}

fn protect(mut config: ServerConfig, choice: Option<&str>) -> Result<(), String> {
    let level = match choice {
        None => {
            println!("Protection {}", rules_line(config.protection));
            println!("\nChange it with: porter protect off|low|medium|high");
            return Ok(());
        }
        Some("off") => Level::Off,
        Some("low") => Level::Low,
        Some("medium") => Level::Medium,
        Some("high") => Level::High,
        Some(other) => return Err(format!("{other} is not a level. Use: porter protect off|low|medium|high")),
    };
    config.protection = level;
    save(config)?;
    println!("Protection {}", rules_line(level));
    Ok(())
}

fn address(text: Option<&String>, command: &str) -> Result<String, String> {
    let text = text.ok_or_else(|| format!("Name the IP address, for example: porter {command} 203.0.113.7"))?;
    guard::ip(text).map(|ip| ip.to_string()).ok_or_else(|| format!("{text} is not an IP address."))
}

fn block(mut config: ServerConfig, text: Option<&String>) -> Result<(), String> {
    let ip = address(text, "block")?;
    if config.blocks.contains(&ip) {
        println!("{ip} is already blocked.");
        return Ok(());
    }
    config.blocks.push(ip.clone());
    save(config)?;
    println!("Blocked {ip}. New Java connections and all UDP traffic from it are refused.");
    println!("A player already in game from it stays until they leave.");
    Ok(())
}

fn unblock(mut config: ServerConfig, text: Option<&String>) -> Result<(), String> {
    let ip = address(text, "unblock")?;
    let before = config.blocks.len();
    config.blocks.retain(|b| guard::ip(b).map(|b| b.to_string()).as_deref() != Some(ip.as_str()));
    let listed = config.blocks.len() != before;
    if listed {
        save(config)?;
    }
    let banned = local::running() && local::ask(&format!("unban {ip}"))?["ok"].as_bool() == Some(true);
    if !listed && !banned {
        return Err(format!("{ip} is not blocked. See blocked addresses with: porter blocks"));
    }
    println!("Unblocked {ip}.");
    Ok(())
}

fn blocks(config: &ServerConfig) -> Result<(), String> {
    let answer = local::ask("blocks").ok();
    let manual: Vec<String> = match &answer {
        Some(answer) => answer["blocks"]
            .as_array()
            .map(|b| b.iter().filter_map(|b| b.as_str().map(String::from)).collect())
            .unwrap_or_default(),
        None => config.blocks.clone(),
    };
    let bans = answer.as_ref().and_then(|a| a["bans"].as_array().cloned()).unwrap_or_default();
    if manual.is_empty() && bans.is_empty() {
        println!("No blocked addresses. Block one with: porter block <ip>");
        return Ok(());
    }
    let mut rows = vec![vec!["ADDRESS".to_string(), "BLOCKED".to_string()]];
    for ip in manual {
        rows.push(vec![ip, "until unblocked".to_string()]);
    }
    for ban in &bans {
        let left = ban["left"].as_u64().unwrap_or(0);
        rows.push(vec![
            ban["ip"].as_str().unwrap_or("").to_string(),
            format!("{} more, too many connections", show::left(left)),
        ]);
    }
    show::table(&rows);
    if answer.is_none() {
        println!("\nPorter isn't running, so automatic blocks aren't shown.");
    }
    Ok(())
}
