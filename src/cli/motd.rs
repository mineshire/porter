use super::client::apply;
use crate::client::motd;
use crate::config::{ClientConfig, Kind};
use std::io::{ErrorKind, Write};
use std::os::unix::fs::OpenOptionsExt;

const USAGE: &str = "Use: porter motd on <tunnel> or porter motd off <tunnel>";

pub fn run(mut config: ClientConfig, rest: &[String]) -> Result<(), String> {
    let on = match rest.first().map(String::as_str) {
        Some("on") => true,
        Some("off") => false,
        _ => return Err(USAGE.into()),
    };
    let name = rest.get(1).ok_or(USAGE)?;
    let tunnel = config
        .tunnels
        .iter_mut()
        .find(|t| &t.name == name)
        .ok_or_else(|| format!("There is no tunnel named {name}. See them with: porter tunnels"))?;
    if tunnel.kind != Kind::Java {
        return Err(format!("{name} is not a Java tunnel. The offline message works with Java tunnels only."));
    }
    tunnel.motd = on;
    let folder = motd::folder(name);
    if on {
        write_template(&folder)?;
        motd::load(name)?;
    }
    apply(config)?;
    if on {
        println!("The offline message of {name} is on. Edit it in:\n\n  {}\n", folder.join(motd::FILE).display());
        println!("Put a 64x64 {} in the same folder for a server icon. Changes go live within 10 seconds.", motd::ICON);
    } else {
        println!("The offline message of {name} is off. Its files stay in {}.", folder.display());
    }
    Ok(())
}

fn write_template(folder: &std::path::Path) -> Result<(), String> {
    std::fs::create_dir_all(folder).map_err(|e| format!("Can't create {}: {e}", folder.display()))?;
    let path = folder.join(motd::FILE);
    let file = std::fs::OpenOptions::new().write(true).create_new(true).mode(0o660).open(&path);
    match file {
        Ok(mut file) => file.write_all(motd::TEMPLATE.as_bytes()).map_err(|e| format!("Can't write {}: {e}", path.display())),
        Err(e) if e.kind() == ErrorKind::AlreadyExists => Ok(()),
        Err(e) => Err(format!("Can't write {}: {e}", path.display())),
    }
}
