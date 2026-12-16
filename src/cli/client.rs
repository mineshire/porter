use super::{args, show};
use crate::auth;
use crate::config::{self, ClientConfig, Config, Kind, Tunnel, CONTROL_PORT};
use crate::limit;
use crate::local;
use crate::minecraft;
use serde_json::Value;
use std::time::{Duration, Instant};

const USAGE_ADD: &str = "Use: porter add java <hostname>, porter add bedrock <port> or porter add udp <port>";

pub fn run(command: &str, rest: &[String]) -> Result<(), String> {
    let Config::Client(config) = config::load()? else {
        return Err(format!("`porter {command}` works on a client. This machine is the server."));
    };
    match command {
        "connect" => connect(config, rest),
        "add" => add(config, rest),
        "remove" => remove(config, rest),
        "motd" => super::motd::run(config, rest),
        "limit" => super::limit::run(config, rest),
        _ => tunnels(config),
    }
}

fn with_port(address: &str) -> String {
    let bracketed = address.starts_with('[');
    let has_port = if bracketed { address.contains("]:") } else { address.matches(':').count() == 1 };
    match (has_port, bracketed, address.contains(':')) {
        (true, _, _) => address.to_string(),
        (false, false, true) => format!("[{address}]:{CONTROL_PORT}"),
        _ => format!("{address}:{CONTROL_PORT}"),
    }
}

fn registered() -> u64 {
    local::ask("status").ok().and_then(|v| v["registered"].as_u64()).unwrap_or(0)
}

pub(super) fn apply(config: ClientConfig) -> Result<Option<Value>, String> {
    let before = registered();
    config::save(&Config::Client(config))?;
    if !local::running() {
        return Ok(None);
    }
    let answer = local::ask("reload")?;
    if let Some(error) = answer["error"].as_str() {
        return Err(error.to_string());
    }
    let deadline = Instant::now() + Duration::from_secs(6);
    while Instant::now() < deadline {
        let status = local::ask("status")?;
        if status["registered"].as_u64().unwrap_or(0) > before {
            return Ok(Some(status));
        }
        std::thread::sleep(Duration::from_millis(200));
    }
    Ok(None)
}

fn connect(mut config: ClientConfig, rest: &[String]) -> Result<(), String> {
    let args = args::parse(rest, &["token"], &[])?;
    let address = args.positional.first().ok_or("Use: porter connect <server address> --token <token>")?;
    let token = args.value("token").ok_or("Add the token from the server: --token <token>")?.trim();
    if auth::split(token).is_none() {
        return Err("That token doesn't look right. Copy it again from `porter token new` on the server.".into());
    }
    let server = with_port(address);
    config.server = Some(server.clone());
    config.token = Some(token.to_string());
    let running = local::running();
    match apply(config)? {
        Some(status) => {
            let rtt = status["rtt"].as_u64().map(|ms| format!(" ({ms} ms)")).unwrap_or_default();
            println!("Connected to {server}{rtt}.");
        }
        None if !running => println!("Saved. Porter connects when it runs: sudo systemctl start porter"),
        None => {
            let error = local::ask("status").ok().and_then(|v| v["error"].as_str().map(String::from));
            match error {
                Some(error) => return Err(format!("Saved, but not connected: {error}")),
                None => println!("Saved. Still connecting; check with: porter status"),
            }
        }
    }
    Ok(())
}

fn has_port(address: &str) -> bool {
    address.rsplit_once(':').is_some_and(|(host, port)| !host.is_empty() && port.parse::<u16>().is_ok_and(|p| p != 0))
}

fn tunnel(args: &args::Args) -> Result<Tunnel, String> {
    let kind = args.positional.first().ok_or(USAGE_ADD)?;
    let target = args.positional.get(1).ok_or(USAGE_ADD)?;
    let proxy_protocol = args.flag("proxy-protocol");
    let limit = args.value("limit").map(limit::parse).transpose()?;
    let tunnel = match kind.as_str() {
        "java" => {
            let host = minecraft::normalize(target);
            if !minecraft::valid_host(&host) {
                return Err(format!(
                    "{target} is not a hostname. Use the address players type, like play.example.com or *.example.com"
                ));
            }
            let name = args.value("name").map(String::from).unwrap_or_else(|| host.replace('*', "wildcard"));
            Tunnel {
                name,
                kind: Kind::Java,
                host: Some(host),
                port: None,
                to: args.value("to").unwrap_or("127.0.0.1:25565").to_string(),
                proxy_protocol,
                motd: false,
                limit,
            }
        }
        "bedrock" | "udp" => {
            if proxy_protocol {
                return Err("--proxy-protocol works with Java tunnels only for now.".into());
            }
            let port = target.parse::<u16>().ok().filter(|p| *p != 0).ok_or(format!("{target} is not a port number"))?;
            let bedrock = kind == "bedrock";
            let to = if bedrock { "127.0.0.1:19132".to_string() } else { format!("127.0.0.1:{port}") };
            Tunnel {
                name: args.value("name").map(String::from).unwrap_or(format!("{kind}-{port}")),
                kind: if bedrock { Kind::Bedrock } else { Kind::Udp },
                host: None,
                port: Some(port),
                to: args.value("to").map(String::from).unwrap_or(to),
                proxy_protocol: false,
                motd: false,
                limit,
            }
        }
        _ => return Err(USAGE_ADD.into()),
    };
    if !has_port(&tunnel.to) {
        return Err("--to needs an address with a port, like 127.0.0.1:25565".into());
    }
    let name_ok = !tunnel.name.is_empty()
        && tunnel.name.len() <= 64
        && tunnel.name.bytes().all(|b| b.is_ascii_alphanumeric() || b"-_.".contains(&b));
    if !name_ok {
        return Err("Use letters, digits, -, _ and . for the name (64 at most).".into());
    }
    Ok(tunnel)
}

fn add(mut config: ClientConfig, rest: &[String]) -> Result<(), String> {
    let args = args::parse(rest, &["to", "name", "limit"], &["proxy-protocol"])?;
    let tunnel = tunnel(&args)?;
    if config.tunnels.iter().any(|t| t.name == tunnel.name) {
        return Err(format!("A tunnel named {} already exists. Pick another with --name.", tunnel.name));
    }
    if tunnel.host.is_some() && config.tunnels.iter().any(|t| t.host == tunnel.host) {
        return Err(format!("{} already has a tunnel.", tunnel.host.as_deref().unwrap_or("")));
    }
    if tunnel.port.is_some() && config.tunnels.iter().any(|t| t.kind != Kind::Java && t.port == tunnel.port) {
        return Err(format!("UDP port {} already has a tunnel.", tunnel.port.unwrap_or(0)));
    }
    config.tunnels.push(tunnel.clone());
    let server_host = config.server.as_deref().and_then(|s| s.rsplit_once(':')).map(|(h, _)| h.to_string());
    let status = apply(config.clone())?;
    let refused = status.as_ref().and_then(|s| {
        s["tunnels"]
            .as_array()?
            .iter()
            .find(|t| t["name"] == tunnel.name.as_str())
            .and_then(|t| t["error"].as_str().map(String::from))
    });
    if let Some(error) = refused {
        config.tunnels.retain(|t| t.name != tunnel.name);
        apply(config)?;
        return Err(format!("The server refused {}: {error}", tunnel.name));
    }
    let join = match (&tunnel.host, server_host) {
        (None, server) if tunnel.kind == Kind::Udp => format!(
            "UDP port {} on {} now reaches {}.",
            tunnel.port.unwrap_or(0),
            server.unwrap_or_else(|| "the server".into()),
            tunnel.to
        ),
        (Some(host), _) if host.parse::<std::net::IpAddr>().is_ok() => format!("Players join at {host}."),
        (Some(host), _) if host.starts_with("*.") => format!(
            "Players join at any name under {}. Point a wildcard DNS record {host} at the server's IP.",
            &host[2..]
        ),
        (Some(host), _) => format!("Players join at {host}. Point its DNS A record at the server's IP."),
        (None, Some(server)) => format!("Players join at {server} port {}.", tunnel.port.unwrap_or(0)),
        (None, None) => format!("Players join at the server's address, port {}.", tunnel.port.unwrap_or(0)),
    };
    match status {
        Some(_) => println!("{} is live. {join}", tunnel.name),
        None => println!("Added {}. It goes live once Porter is connected to the server. {join}", tunnel.name),
    }
    Ok(())
}

fn remove(mut config: ClientConfig, rest: &[String]) -> Result<(), String> {
    let name = rest.first().ok_or("Name the tunnel to remove. See them with: porter tunnels")?;
    let before = config.tunnels.len();
    config.tunnels.retain(|t| &t.name != name);
    if config.tunnels.len() == before {
        return Err(format!("There is no tunnel named {name}. See them with: porter tunnels"));
    }
    apply(config)?;
    println!("Removed {name}.");
    Ok(())
}

fn tunnels(config: ClientConfig) -> Result<(), String> {
    match local::ask("status") {
        Ok(status) => show::tunnels_of(&status),
        Err(_) => {
            let value = serde_json::json!({ "tunnels": config.tunnels });
            show::tunnels_of(&value);
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn adds_the_default_port_only_when_missing() {
        assert_eq!(with_port("vps.example.com"), "vps.example.com:7835");
        assert_eq!(with_port("1.2.3.4:9000"), "1.2.3.4:9000");
        assert_eq!(with_port("2001:db8::1"), "[2001:db8::1]:7835");
        assert_eq!(with_port("[2001:db8::1]:9000"), "[2001:db8::1]:9000");
    }
}
