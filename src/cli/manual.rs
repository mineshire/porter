use crate::config::{self, Config};
use crate::update;

const CLIENT: &str = include_str!("help/client.txt");
const SERVER: &str = include_str!("help/server.txt");
const SETUP: &str = include_str!("help/setup.txt");
const COMMON: &str = include_str!("help/common.txt");

pub fn menu() -> String {
    let version = update::shown();
    let (title, commands) = match config::load() {
        Ok(Config::Client(_)) => (format!("Porter {version}, client"), format!("{CLIENT}{COMMON}")),
        Ok(Config::Server(_)) => (format!("Porter {version}, server"), format!("{SERVER}{COMMON}")),
        Err(error) => (format!("Porter {version}\n\n{error}"), format!("{SETUP}{COMMON}")),
    };
    format!("{title}\n\nCommands:\n{commands}\nMore about a command: porter help <command>\n")
}

pub fn topic(name: &str) -> Option<&'static str> {
    Some(match name {
        "connect" => include_str!("help/connect.txt"),
        "add" => include_str!("help/add.txt"),
        "remove" => include_str!("help/remove.txt"),
        "tunnels" => include_str!("help/tunnels.txt"),
        "status" => include_str!("help/status.txt"),
        "token" => include_str!("help/token.txt"),
        "clients" => include_str!("help/clients.txt"),
        "logs" => include_str!("help/logs.txt"),
        "update" => include_str!("help/update.txt"),
        "uninstall" => include_str!("help/uninstall.txt"),
        "init" => include_str!("help/init.txt"),
        "version" => include_str!("help/version.txt"),
        "run" => include_str!("help/run.txt"),
        _ => return None,
    })
}
