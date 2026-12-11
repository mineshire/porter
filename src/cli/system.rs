use super::args;
use crate::{local, paths};
use std::io::{BufRead, Write};
use std::process::Command;
use std::time::Duration;

const UNIT: &str = "/etc/systemd/system/porter.service";
const LINK: &str = "/usr/local/bin/porter";
const PROGRAM_DIR: &str = "/usr/local/lib/porter";

pub fn is_root() -> bool {
    std::fs::read_to_string("/proc/self/status")
        .ok()
        .and_then(|s| s.lines().find(|l| l.starts_with("Uid:")).map(|l| l.split_whitespace().nth(2) == Some("0")))
        .unwrap_or(false)
}

pub fn logs(rest: &[String]) -> Result<(), String> {
    let args = args::parse(rest, &[], &["follow"])?;
    if !is_root() && local::running() {
        return logs_from_service(args.flag("follow"));
    }
    let mut command = Command::new("journalctl");
    command.args(["-u", "porter", "-n", "200", "--no-pager"]);
    if args.flag("follow") {
        command.arg("-f");
    }
    let status = command.status().map_err(|e| format!("Can't run journalctl: {e}"))?;
    if status.success() {
        Ok(())
    } else {
        Err("journalctl failed. Porter isn't running, so read its log with: sudo porter logs".into())
    }
}

fn logs_from_service(follow: bool) -> Result<(), String> {
    let mut cursor = String::new();
    loop {
        let answer = local::ask(&format!("logs {cursor}"))?;
        if let Some(error) = answer["error"].as_str() {
            return Err(error.to_string());
        }
        print!("{}", answer["text"].as_str().unwrap_or(""));
        let _ = std::io::stdout().flush();
        cursor = answer["cursor"].as_str().unwrap_or(&cursor).to_string();
        if !follow {
            return Ok(());
        }
        std::thread::sleep(Duration::from_secs(1));
    }
}

pub fn uninstall(rest: &[String]) -> Result<(), String> {
    let args = args::parse(rest, &[], &["keep-settings"])?;
    if !is_root() {
        return Err("Run it with sudo: sudo porter uninstall".into());
    }
    let keep = args.flag("keep-settings");
    let question = if keep {
        "Remove Porter? Settings, tokens and tunnels are kept. [y/N] "
    } else {
        "Remove Porter and delete all its settings, tokens and tunnels? [y/N] "
    };
    if !confirmed(question) {
        println!("Nothing was removed.");
        return Ok(());
    }
    let _ = Command::new("systemctl").args(["disable", "--now", "porter"]).status();
    let _ = std::fs::remove_file(UNIT);
    let _ = Command::new("systemctl").arg("daemon-reload").status();
    if !keep {
        if let Some(dir) = paths::config().parent() {
            let _ = std::fs::remove_dir_all(dir);
        }
    }
    if let Ok(program) = std::env::current_exe() {
        let _ = std::fs::remove_file(&program);
    }
    if std::fs::read_link(LINK).is_ok() {
        let _ = std::fs::remove_file(LINK);
    }
    let _ = std::fs::remove_dir_all(PROGRAM_DIR);
    println!("Porter is removed.");
    Ok(())
}

fn confirmed(question: &str) -> bool {
    print!("{question}");
    let _ = std::io::stdout().flush();
    let mut answer = String::new();
    if std::io::stdin().lock().read_line(&mut answer).is_err() {
        return false;
    }
    matches!(answer.trim().to_ascii_lowercase().as_str(), "y" | "yes")
}
