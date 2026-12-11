use serde_json::{json, Value};
use std::process::Command;

const CURSOR: &str = "-- cursor: ";

pub fn read(after: &str) -> Value {
    let mut command = Command::new("journalctl");
    command.args(["-u", "porter", "--no-pager", "--quiet", "--show-cursor"]);
    if after.is_empty() {
        command.args(["-n", "200"]);
    } else {
        command.arg(format!("--after-cursor={after}"));
    }
    let output = match command.output() {
        Ok(output) => output,
        Err(error) => return json!({ "error": format!("Can't run journalctl: {error}") }),
    };
    let text = String::from_utf8_lossy(&output.stdout);
    let (text, cursor) = match text.rfind(CURSOR) {
        Some(at) => (&text[..at], text[at + CURSOR.len()..].trim()),
        None => (&text[..], after),
    };
    json!({ "text": text, "cursor": cursor })
}
