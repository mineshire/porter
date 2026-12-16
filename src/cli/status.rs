use super::paint;
use super::show::{self, label};
use crate::client::motd;
use crate::config::Level;
use crate::local;
use crate::update;
use serde_json::Value;

pub fn run() -> Result<(), String> {
    let value = local::ask("status")?;
    match value["role"].as_str() {
        Some("server") => server(&value),
        Some("client") => client(&value),
        _ => return Err(value["error"].as_str().unwrap_or("Porter gave an unexpected answer").to_string()),
    }
    Ok(())
}

fn title(role: &str) {
    println!("{} {}", paint::bold(&format!("Porter {}", update::shown())), paint::dim(&format!("({role})")));
    println!();
}

pub fn level_word(level: Level) -> String {
    match level {
        Level::Off => paint::red("● off"),
        Level::Low => paint::yellow("● low"),
        Level::Medium => paint::green("● medium"),
        Level::High => paint::green("● high"),
    }
}

fn server(value: &Value) {
    title("server");
    let clients = value["clients"].as_array().map(Vec::len).unwrap_or(0);
    println!("  {}{}", label("Players"), format_args!("Java on {}", value["javaListen"].as_str().unwrap_or("")));
    println!(
        "  {}{} {}",
        label("Clients"),
        match clients {
            0 => paint::yellow("● none connected"),
            n => paint::green(&format!("● {n} connected")),
        },
        paint::dim(&format!("on {}", value["listen"].as_str().unwrap_or("")))
    );
    let guard = &value["protection"];
    if let Ok(level) = serde_json::from_value::<Level>(guard["level"].clone()) {
        let number = |key: &str| guard[key].as_u64().unwrap_or(0);
        let refused = match number("refused") {
            0 => paint::dim("0 refused in the last hour"),
            n => paint::yellow(&format!("{n} refused in the last hour")),
        };
        println!(
            "  {}{}  {} blocked, {refused}  {}",
            label("Protection"),
            level_word(level),
            number("blocked") + number("banned"),
            paint::dim("(porter protect)")
        );
    }
    show::clients_of(value);
}

fn client(value: &Value) {
    title("client");
    let server = value["server"].as_str().unwrap_or("");
    let link = if value["connected"].as_bool() == Some(true) {
        format!(
            "{} {}",
            paint::green("● connected"),
            paint::dim(&format!("to {server} for {}", show::ago(value["since"].as_u64().unwrap_or(0))))
        )
    } else if server.is_empty() {
        format!("{} {}", paint::red("● not linked"), paint::dim("run: porter connect <address> --token <token>"))
    } else {
        format!("{} {}", paint::red(&format!("● not connected to {server}")), value["error"].as_str().unwrap_or(""))
    };
    println!("  {}{link}", label("Server"));
    if value["connected"].as_bool() == Some(true) {
        println!("  {}{}", label("Health"), show::health(value));
        if let Some(line) = show::in_game(value) {
            println!("  {}{line}", label("In game"));
        }
    }
    let reconnects = value["reconnects"].as_u64().unwrap_or(0);
    if reconnects > 0 {
        println!("  {}{}", label("Reconnects"), paint::yellow(&format!("{reconnects} since Porter started")));
    }
    let message = if value["motd"].as_bool() == Some(true) {
        let stopped = value["down"].as_array().map(Vec::len).unwrap_or(0);
        let servers = match stopped {
            0 => paint::dim("Minecraft servers running"),
            n => paint::red(&format!("{n} Minecraft server stopped, players see the message")),
        };
        format!("{}  {servers}  {}", paint::green("● on"), paint::dim(&motd::folder().display().to_string()))
    } else {
        format!("{}  {}", paint::dim("● off"), paint::dim("(porter motd)"))
    };
    println!("  {}{message}", label("Offline msg"));
    show::tunnels_of(value);
}
