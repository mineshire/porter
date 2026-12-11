use super::show;
use crate::auth;
use crate::config::{self, Config, ServerConfig, Token};
use crate::local;

pub fn run(command: &str, rest: &[String]) -> Result<(), String> {
    let Config::Server(config) = config::load()? else {
        return Err(format!("`porter {command}` works on the server. This machine is a client."));
    };
    match command {
        "clients" => {
            show::clients_of(&local::ask("status")?);
            Ok(())
        }
        _ => match rest.first().map(String::as_str) {
            Some("new") => new(config, rest.get(1)),
            Some("list") => list(&config),
            Some("revoke") => revoke(config, rest.get(1)),
            _ => Err("Use: porter token new <name>, porter token list or porter token revoke <name>".into()),
        },
    }
}

fn valid_name(name: &str) -> bool {
    !name.is_empty() && name.len() <= 32 && name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
}

fn reload() {
    if local::running() {
        let _ = local::ask("reload");
    }
}

fn new(mut config: ServerConfig, name: Option<&String>) -> Result<(), String> {
    let name = name.ok_or("Name the client machine, for example: porter token new home")?;
    if !valid_name(name) {
        return Err("Use letters, digits, - and _ for the name (32 at most).".into());
    }
    if config.tokens.iter().any(|t| &t.name == name) {
        return Err(format!("A token named {name} already exists. Revoke it first or pick another name."));
    }
    let (id, secret) = auth::new_token();
    config.tokens.push(Token { name: name.clone(), id: id.clone(), secret: secret.clone() });
    let port = config.listen.rsplit_once(':').map(|(_, p)| p.to_string()).unwrap_or_default();
    config::save(&Config::Server(config))?;
    reload();
    println!("Token for {name}:\n\n  {id}.{secret}\n");
    println!("On the client machine run:\n\n  sudo porter connect <this server's address>:{port} --token {id}.{secret}");
    Ok(())
}

fn list(config: &ServerConfig) -> Result<(), String> {
    if config.tokens.is_empty() {
        println!("No tokens yet. Make one with: sudo porter token new <name>");
        return Ok(());
    }
    let online: Option<Vec<String>> = local::ask("status").ok().map(|v| {
        v["clients"]
            .as_array()
            .map(|c| c.iter().filter_map(|c| c["name"].as_str().map(String::from)).collect())
            .unwrap_or_default()
    });
    let mut rows = vec![vec!["NAME".to_string(), "ID".to_string(), "CLIENT".to_string()]];
    for token in &config.tokens {
        let state = match &online {
            Some(names) if names.contains(&token.name) => "online",
            Some(_) => "offline",
            None => "unknown, Porter isn't running",
        };
        rows.push(vec![token.name.clone(), token.id.clone(), state.to_string()]);
    }
    show::table(&rows);
    Ok(())
}

fn revoke(mut config: ServerConfig, name: Option<&String>) -> Result<(), String> {
    let name = name.ok_or("Name the token to revoke, for example: porter token revoke home")?;
    let before = config.tokens.len();
    config.tokens.retain(|t| &t.name != name);
    if config.tokens.len() == before {
        return Err(format!("There is no token named {name}. See them with: porter token list"));
    }
    config::save(&Config::Server(config))?;
    reload();
    println!("Revoked {name}. That client is disconnected and can't connect again.");
    Ok(())
}
