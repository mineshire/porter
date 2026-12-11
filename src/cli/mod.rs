mod args;
mod client;
mod server;
mod show;
mod system;
mod update;

use crate::config::{self, ClientConfig, Config, ServerConfig};

const COMMON: &str = include_str!("help/common.txt");
const SERVER: &str = include_str!("help/server.txt");
const CLIENT: &str = include_str!("help/client.txt");

pub fn run(args: &[String]) -> i32 {
    let rest = args.get(1..).unwrap_or_default();
    let outcome = match args.first().map(String::as_str) {
        Some("version" | "--version" | "-v") => {
            println!("porter P{}", env!("CARGO_PKG_VERSION"));
            Ok(())
        }
        Some("help" | "--help" | "-h") | None => {
            print!("{}", help());
            Ok(())
        }
        Some("run") => daemon(),
        Some("init") => init(rest),
        Some("status") => show::status(),
        Some("logs") => system::logs(rest),
        Some("uninstall") => system::uninstall(rest),
        Some("update") => update::run(rest),
        Some(command @ ("token" | "clients")) => server::run(command, rest),
        Some(command @ ("connect" | "add" | "remove" | "tunnels")) => client::run(command, rest),
        Some(other) => {
            eprintln!("Unknown command: {other}\n\n{}", help());
            return 2;
        }
    };
    match outcome {
        Ok(()) => 0,
        Err(error) => {
            eprintln!("{error}");
            1
        }
    }
}

fn help() -> String {
    match config::load() {
        Ok(Config::Server(_)) => format!("{COMMON}\n{SERVER}"),
        Ok(Config::Client(_)) => format!("{COMMON}\n{CLIENT}"),
        Err(_) => format!("{COMMON}\n{SERVER}\n{CLIENT}"),
    }
}

fn daemon() -> Result<(), String> {
    let config = config::load()?;
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
        .map_err(|e| format!("Can't start: {e}"))?;
    runtime.block_on(async move {
        match config {
            Config::Server(config) => crate::server::run(config).await,
            Config::Client(config) => crate::client::run(config).await,
        }
    })
}

fn role(config: &Config) -> &'static str {
    match config {
        Config::Server(_) => "server",
        Config::Client(_) => "client",
    }
}

fn init(rest: &[String]) -> Result<(), String> {
    let args = args::parse(rest, &[], &["force"])?;
    let fresh = match args.positional.first().map(String::as_str) {
        Some("server") => Config::Server(ServerConfig::default()),
        Some("client") => Config::Client(ClientConfig::default()),
        _ => return Err("Pick a role: porter init server  or  porter init client".into()),
    };
    if config::exists() && !args.flag("force") {
        let current = config::load()?;
        if role(&current) == role(&fresh) {
            println!("This machine is already set up as the {}.", role(&current));
            return Ok(());
        }
        return Err(format!(
            "This machine is already set up as a {}. Add --force to switch; it deletes the current settings.",
            role(&current)
        ));
    }
    config::save(&fresh)?;
    println!("Set up as a Porter {}.", role(&fresh));
    Ok(())
}
