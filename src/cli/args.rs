pub struct Args {
    pub positional: Vec<String>,
    values: Vec<(String, String)>,
    switches: Vec<String>,
}

pub fn parse(raw: &[String], values: &[&str], switches: &[&str]) -> Result<Args, String> {
    let mut args = Args { positional: Vec::new(), values: Vec::new(), switches: Vec::new() };
    let mut items = raw.iter();
    while let Some(item) = items.next() {
        let Some(name) = item.strip_prefix("--") else {
            args.positional.push(item.clone());
            continue;
        };
        if let Some((key, value)) = name.split_once('=') {
            if !values.contains(&key) {
                return Err(format!("Unknown option --{key}"));
            }
            args.values.push((key.to_string(), value.to_string()));
        } else if values.contains(&name) {
            let value = items.next().ok_or_else(|| format!("--{name} needs a value"))?;
            args.values.push((name.to_string(), value.clone()));
        } else if switches.contains(&name) {
            args.switches.push(name.to_string());
        } else {
            return Err(format!("Unknown option --{name}"));
        }
    }
    Ok(args)
}

impl Args {
    pub fn value(&self, name: &str) -> Option<&str> {
        self.values.iter().rev().find(|(k, _)| k == name).map(|(_, v)| v.as_str())
    }

    pub fn flag(&self, name: &str) -> bool {
        self.switches.iter().any(|s| s == name)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn strings(items: &[&str]) -> Vec<String> {
        items.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn reads_values_switches_and_words() {
        let args = parse(&strings(&["java", "a.com", "--to", "1.2.3.4:25565", "--proxy-protocol"]), &["to"], &["proxy-protocol"])
            .unwrap();
        assert_eq!(args.positional, ["java", "a.com"]);
        assert_eq!(args.value("to"), Some("1.2.3.4:25565"));
        assert!(args.flag("proxy-protocol"));
    }

    #[test]
    fn refuses_unknown_options_and_missing_values() {
        assert!(parse(&strings(&["--nope"]), &[], &[]).is_err());
        assert!(parse(&strings(&["--to"]), &["to"], &[]).is_err());
    }
}
