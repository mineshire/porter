use super::client::apply;
use super::paint;
use crate::client::motd;
use crate::config::{ClientConfig, Kind};
use serde_json::Value;
use std::io::{ErrorKind, Write};
use std::os::unix::fs::OpenOptionsExt;
use std::path::Path;

pub fn run(mut config: ClientConfig, rest: &[String]) -> Result<(), String> {
    match rest.first().map(String::as_str) {
        None => {}
        Some("on") => {
            let dir = motd::folder();
            std::fs::create_dir_all(&dir).map_err(|e| format!("Can't create {}: {e}", dir.display()))?;
            starting_file(&dir.join(motd::TEXT), motd::TEXT_TEMPLATE)?;
            starting_file(&dir.join(motd::SETTINGS), motd::SETTINGS_TEMPLATE)?;
            motd::load()?;
            config.motd = true;
            apply(config.clone())?;
        }
        Some("off") => {
            config.motd = false;
            apply(config.clone())?;
        }
        Some(other) => return Err(format!("Unknown option {other}. Use: porter motd, porter motd on or porter motd off")),
    }
    overview(&config);
    Ok(())
}

fn starting_file(path: &Path, text: &str) -> Result<(), String> {
    match std::fs::OpenOptions::new().write(true).create_new(true).mode(0o660).open(path) {
        Ok(mut file) => file.write_all(text.as_bytes()).map_err(|e| format!("Can't write {}: {e}", path.display())),
        Err(e) if e.kind() == ErrorKind::AlreadyExists => Ok(()),
        Err(e) => Err(format!("Can't write {}: {e}", path.display())),
    }
}

fn overview(config: &ClientConfig) {
    let dir = motd::folder();
    let state = if config.motd { paint::green("● on") } else { paint::dim("● off") };
    println!("{}  {state}", paint::bold("Offline message"));
    println!("{}", paint::dim("  One message for every Java tunnel. Players see it in their server list while this"));
    println!("{}", paint::dim("  machine is disconnected or the Minecraft server is stopped, and joining players are"));
    println!("{}", paint::dim("  told the server is offline. Changes to the files go live within 10 seconds."));
    if !config.tunnels.iter().any(|t| t.kind == Kind::Java) {
        println!("  {}", paint::yellow("There are no Java tunnels yet, so nobody sees it. Add one with: porter add java <hostname>"));
    }

    println!("\n{}  {}", paint::heading("Files"), paint::dim(&dir.display().to_string()));
    let exists = |name: &str| dir.join(name).exists();
    let mark = |found: bool, missing: &str| if found { paint::green("✓") } else { paint::dim(missing) };
    let icon = match motd::icon(&dir.join(motd::ICON)) {
        Ok(Some(_)) => paint::green("✓"),
        Ok(None) => paint::dim("not set"),
        Err(_) => paint::red("not a 64x64 PNG"),
    };
    let rows = [
        (motd::TEXT, "the message. Paste a server.properties motd line as it is", mark(exists(motd::TEXT), "missing")),
        (motd::SETTINGS, "the right side: version text or player count, hover lines", mark(exists(motd::SETTINGS), "default")),
        (motd::ICON, "optional 64x64 server icon", icon),
    ];
    for (name, what, state) in rows {
        println!("  {}  {:<62} {state}", paint::bold(&format!("{name:<9}")), what);
    }
    println!("  {}", paint::dim("Codes that work in both: \\u00a7 and § (like \\u00a79), & (like &9); \\n for the second line."));
    println!("  {}", paint::dim("motd.json: \"version\" (text, red ✗ next to it), \"showPlayers\": true (online/maxPlayers"));
    println!("  {}", paint::dim("with ping bars instead), \"online\", \"maxPlayers\", \"hover\" (lines shown on hover)."));

    if exists(motd::TEXT) {
        match motd::load() {
            Ok(status) => {
                let status: Value = serde_json::from_str(&status).unwrap_or_default();
                println!("\n{}", paint::heading("Preview"));
                for line in preview(&status["description"]).lines() {
                    println!("  {line}");
                }
                right_side(&status);
            }
            Err(error) => println!("\n  {}", paint::red(&error)),
        }
    }

    println!("\n{}", paint::heading("Commands"));
    println!("  {}  Turn it on; writes starting files if they are missing", paint::bold("porter motd on "));
    println!("  {}  Turn it off; the files stay", paint::bold("porter motd off"));
    println!("  {}  Show this", paint::bold("porter motd    "));
}

fn right_side(status: &Value) {
    let players = &status["players"];
    let count = |key: &str| players[key].as_u64().unwrap_or(0);
    let side = if status["version"]["protocol"] == 0 {
        format!("{}/{} {}", count("online"), count("max"), paint::green("▂▄▆█"))
    } else {
        let version = status["version"]["name"].as_str().unwrap_or("");
        format!("{} {}", preview(&Value::String(version.to_string())), paint::red("✗"))
    };
    println!("  {}{side}", paint::dim("Right side: "));
    if let Some(lines) = players["sample"].as_array().filter(|l| !l.is_empty()) {
        println!("  {}", paint::dim("On hover:"));
        for line in lines {
            println!("    {}", preview(&line["name"]));
        }
    }
}

fn colour(code: char) -> Option<&'static str> {
    Some(match code.to_ascii_lowercase() {
        '0' => "30",
        '1' => "34",
        '2' => "32",
        '3' => "36",
        '4' => "31",
        '5' => "35",
        '6' => "33",
        '7' => "37",
        '8' => "90",
        '9' => "94",
        'a' => "92",
        'b' => "96",
        'c' => "91",
        'd' => "95",
        'e' => "93",
        'f' => "97",
        'l' => "1",
        'm' => "9",
        'n' => "4",
        'o' => "3",
        'r' => "0",
        _ => return None,
    })
}

fn preview(description: &Value) -> String {
    let Some(text) = description.as_str() else {
        return paint::dim("A text component; it shows as written in the server list.");
    };
    let mut out = String::new();
    let mut chars = text.chars();
    while let Some(c) = chars.next() {
        if c != '§' {
            out.push(c);
            continue;
        }
        if let Some(code) = chars.next().and_then(colour) {
            if paint::on() {
                out.push_str(&format!("\x1b[0m\x1b[{code}m"));
            }
        }
    }
    if paint::on() {
        out.push_str("\x1b[0m");
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_preview_drops_codes_without_a_terminal() {
        assert_eq!(preview(&Value::String("§9Blue §lbold".into())), "Blue bold");
    }
}
