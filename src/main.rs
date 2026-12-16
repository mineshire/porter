mod auth;
mod cli;
mod client;
mod config;
mod health;
mod journal;
mod limit;
mod local;
mod minecraft;
mod paths;
mod proxy;
mod pump;
mod server;
mod update;
mod wire;

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    std::process::exit(cli::run(&args));
}
