use super::{args, system};
use crate::{local, update};
use std::process::Command;

pub fn run(rest: &[String]) -> Result<(), String> {
    let args = args::parse(rest, &[], &["now"])?;
    if !system::is_root() {
        return Err("Run it with sudo.".into());
    }
    let running = local::running();
    if running && !args.flag("now") {
        let players = update::players(&local::ask("status")?);
        if players > 0 {
            return Err(format!(
                "{players} player(s) are connected and would be disconnected. Run `sudo porter update --now` to update anyway, or leave it: Porter updates by itself when nobody is playing."
            ));
        }
    }
    println!("Checking for updates...");
    let Some(ready) = update::stage().map_err(|e| format!("Update failed: {e}"))? else {
        println!("Porter P{} is the newest version.", update::CURRENT);
        return Ok(());
    };
    let version = ready.version.clone();
    update::install(ready).map_err(|e| format!("Update failed: {e}"))?;
    if running {
        let restarted = Command::new("systemctl").args(["restart", "porter"]).status().is_ok_and(|s| s.success());
        if !restarted {
            return Err(format!("Updated to P{version}, but Porter didn't restart. Run: sudo systemctl restart porter"));
        }
    }
    println!("Updated to P{version}.");
    Ok(())
}
