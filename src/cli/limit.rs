use super::client::apply;
use crate::config::ClientConfig;
use crate::limit;

const USAGE: &str = "Use: porter limit <tunnel> <speed>, for example porter limit play.example.com 20mbit, or porter limit <tunnel> off";

pub fn run(mut config: ClientConfig, rest: &[String]) -> Result<(), String> {
    let (Some(name), Some(speed)) = (rest.first(), rest.get(1)) else { return Err(USAGE.into()) };
    let rate = match speed.as_str() {
        "off" => None,
        speed => Some(limit::parse(speed)?),
    };
    let tunnel = config
        .tunnels
        .iter_mut()
        .find(|t| &t.name == name)
        .ok_or_else(|| format!("There is no tunnel named {name}. See them with: porter tunnels"))?;
    tunnel.limit = rate;
    apply(config)?;
    match rate {
        Some(rate) => println!("{name} is limited to {} each way, for all its players together.", limit::shown(rate)),
        None => println!("{name} has no speed limit now."),
    }
    Ok(())
}
