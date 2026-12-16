mod args;
mod client;
mod guard;
mod limit;
mod manual;
mod motd;
mod paint;
mod server;
mod show;
mod status;
mod system;
mod update;

use crate::config::{self, ClientConfig, Config, ServerConfig};

pub fn run(args: &[String]) -> i32 {
    let rest = args.get(1..).unwrap_or_default();
    let outcome = match args.first().map(String::as_str) {
        Some("version" | "--version" | "-v") => {
            println!("porter {}", crate::update::shown());
            Ok(())
        }
        Some("help" | "--help" | "-h") | None => match rest.first() {
            None => {
                print!("{}", manual::menu());
                Ok(())
            }
            Some(name) => match manual::topic(name) {
                Some(text) => {
                    print!("{text}");
                    Ok(())
                }
                None => Err(format!("There is no command called {name}. See them all with: porter help")),
            },
        },
        Some(command) if rest.iter().any(|a| a == "--help" || a == "-h") => match manual::topic(command) {
            Some(text) => {
                print!("{text}");
                Ok(())
            }
            None => Err(format!("There is no command called {command}. See them all with: porter help")),
        },
        Some("run") => daemon(),
        Some("init") => init(rest),
        Some("status") => status::run(),
        Some("logs") => system::logs(rest),
        Some("uninstall") => system::uninstall(rest),
        Some("update") => update::run(rest),
        Some(command @ ("token" | "clients")) => server::run(command, rest),
        Some(command @ ("protect" | "protection" | "block" | "unblock" | "blocks")) => guard::run(command, rest),
        Some(command @ ("connect" | "add" | "remove" | "tunnels" | "motd" | "limit")) => client::run(command, rest),
        Some(other) => {
            eprintln!("Unknown command: {other}\n\n{}", manual::menu());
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
