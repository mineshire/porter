use crate::config::{self, Config};
use crate::update;
use std::io::IsTerminal;

const BOLD: &str = "\x1b[1m";
const HEADING: &str = "\x1b[1;4m";
const RESET: &str = "\x1b[0m";

pub fn menu() -> String {
    let version = update::shown();
    let (role, body, problem) = match config::load() {
        Ok(Config::Client(_)) => (" (client)", include_str!("help/menu-client.txt"), String::new()),
        Ok(Config::Server(_)) => (" (server)", include_str!("help/menu-server.txt"), String::new()),
        Err(error) => ("", include_str!("help/menu-setup.txt"), format!("{error}\n\n")),
    };
    let text = format!("Porter {version}{role}\nA self-hosted reverse proxy for Minecraft servers\n\n{problem}{body}");
    styled(&text, true)
}

pub fn topic(name: &str) -> Option<String> {
    let text = match name {
        "connect" => include_str!("help/connect.txt"),
        "add" => include_str!("help/add.txt"),
        "remove" => include_str!("help/remove.txt"),
        "tunnels" => include_str!("help/tunnels.txt"),
        "status" => include_str!("help/status.txt"),
        "token" => include_str!("help/token.txt"),
        "clients" => include_str!("help/clients.txt"),
        "protect" => include_str!("help/protect.txt"),
        "block" | "unblock" | "blocks" => include_str!("help/block.txt"),
        "motd" => include_str!("help/motd.txt"),
        "limit" => include_str!("help/limit.txt"),
        "logs" => include_str!("help/logs.txt"),
        "update" => include_str!("help/update.txt"),
        "uninstall" => include_str!("help/uninstall.txt"),
        "init" => include_str!("help/init.txt"),
        "version" => include_str!("help/version.txt"),
        "run" => include_str!("help/run.txt"),
        _ => return None,
    };
    Some(styled(text, false))
}

fn styled(text: &str, title: bool) -> String {
    let color = std::io::stdout().is_terminal() && std::env::var_os("NO_COLOR").is_none();
    if !color {
        return text.to_string();
    }
    let mut out = String::new();
    let mut section = "";
    for (index, line) in text.lines().enumerate() {
        if title && index == 0 {
            out.push_str(&format!("{BOLD}{line}{RESET}\n"));
            continue;
        }
        let heading = !line.starts_with(' ') && line.split_once(':').is_some_and(|(label, rest)| {
            !label.contains(' ') && (rest.is_empty() || label == "Usage")
        });
        if heading {
            let (label, rest) = line.split_once(':').unwrap_or((line, ""));
            section = if label == "Examples" || label == "Usage" { "plain" } else { "items" };
            out.push_str(&format!("{HEADING}{label}:{RESET}{rest}\n"));
            continue;
        }
        let item = section == "items" && line.starts_with("  ") && !line.starts_with("   ");
        if item {
            let body = &line[2..];
            let name_end = body.find("  ").unwrap_or(body.len());
            let (name, rest) = body.split_at(name_end);
            let bold_end = if name.starts_with('<') { name.len() } else { name.find(" <").unwrap_or(name.len()) };
            let (strong, soft) = name.split_at(bold_end);
            out.push_str(&format!("  {BOLD}{strong}{RESET}{soft}{rest}\n"));
            continue;
        }
        out.push_str(line);
        out.push('\n');
    }
    out
}
