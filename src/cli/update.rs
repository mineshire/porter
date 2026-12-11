use super::{args, system};
use crate::{local, update};
use std::time::Duration;

pub fn run(rest: &[String]) -> Result<(), String> {
    let args = args::parse(rest, &[], &["now"])?;
    println!("Checking for updates...");
    if local::running() {
        return through_service(args.flag("now"));
    }
    if !system::is_root() {
        return Err("Porter isn't running. Update it with sudo: sudo porter update".into());
    }
    let Some(ready) = update::stage().map_err(|e| format!("Update failed: {e}"))? else {
        println!("Porter P{} is the newest version.", update::CURRENT);
        return Ok(());
    };
    let version = ready.version.clone();
    update::install(ready).map_err(|e| format!("Update failed: {e}"))?;
    println!("Updated to P{version}.");
    Ok(())
}

fn through_service(now: bool) -> Result<(), String> {
    let command = if now { "update now" } else { "update" };
    let answer = local::ask_within(command, Duration::from_secs(180))?;
    if let Some(error) = answer["error"].as_str() {
        return Err(error.to_string());
    }
    match answer["updated"].as_str() {
        Some(version) => println!("Updated to P{version}. Porter restarts by itself."),
        None => println!("Porter P{} is the newest version.", update::CURRENT),
    }
    Ok(())
}
