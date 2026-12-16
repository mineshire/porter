use crate::config::Level;
use serde_json::{json, Value};
use std::collections::{HashMap, HashSet, VecDeque};
use std::net::IpAddr;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

const WINDOW: Duration = Duration::from_secs(10);
const HOUR: Duration = Duration::from_secs(3600);
const PLAIN_HANDSHAKE: Duration = Duration::from_secs(5);

pub struct Rules {
    pub rate: u32,
    pub open: u32,
    pub handshake: Duration,
    pub ban: Duration,
}

pub fn rules(level: Level) -> Option<Rules> {
    let minutes = |m: u64| Duration::from_secs(m * 60);
    match level {
        Level::Off => None,
        Level::Low => Some(Rules { rate: 40, open: 30, handshake: Duration::from_secs(10), ban: minutes(5) }),
        Level::Medium => Some(Rules { rate: 15, open: 10, handshake: Duration::from_secs(5), ban: minutes(15) }),
        Level::High => Some(Rules { rate: 6, open: 4, handshake: Duration::from_secs(3), ban: minutes(60) }),
    }
}

pub fn ip(text: &str) -> Option<IpAddr> {
    text.trim().parse::<IpAddr>().ok().map(|ip| ip.to_canonical())
}

#[derive(Default)]
struct Book {
    level: Level,
    blocks: HashSet<IpAddr>,
    bans: HashMap<IpAddr, Instant>,
    recent: HashMap<IpAddr, (Instant, u32)>,
    open: HashMap<IpAddr, u32>,
    refused: VecDeque<(Instant, u64)>,
}

impl Book {
    fn refuse(&mut self, now: Instant) {
        match self.refused.back_mut() {
            Some((at, count)) if now.duration_since(*at) < Duration::from_secs(60) => *count += 1,
            _ => self.refused.push_back((now, 1)),
        }
    }

    fn shut(&mut self, ip: IpAddr, now: Instant) -> bool {
        if self.blocks.contains(&ip) {
            return true;
        }
        match self.bans.get(&ip) {
            Some(until) if *until > now => true,
            Some(_) => {
                self.bans.remove(&ip);
                false
            }
            None => false,
        }
    }

    fn knock(&mut self, ip: IpAddr, now: Instant) -> bool {
        if self.shut(ip, now) {
            return false;
        }
        let Some(rules) = rules(self.level) else { return true };
        let (start, count) = self.recent.entry(ip).or_insert((now, 0));
        if now.duration_since(*start) > WINDOW {
            *start = now;
            *count = 0;
        }
        *count += 1;
        if *count <= rules.rate {
            return true;
        }
        self.recent.remove(&ip);
        self.bans.insert(ip, now + rules.ban);
        eprintln!(
            "Blocked {ip} for {} minutes: more than {} connections in 10 seconds",
            rules.ban.as_secs() / 60,
            rules.rate
        );
        false
    }
}

pub struct Guard {
    book: Mutex<Book>,
}

pub struct Ticket {
    guard: Arc<Guard>,
    ip: IpAddr,
}

impl Drop for Ticket {
    fn drop(&mut self) {
        let mut book = self.guard.book.lock().unwrap();
        if let Some(open) = book.open.get_mut(&self.ip) {
            *open -= 1;
            if *open == 0 {
                book.open.remove(&self.ip);
            }
        }
    }
}

impl Guard {
    pub fn new(level: Level, blocks: &[String]) -> Arc<Self> {
        let guard = Arc::new(Guard { book: Mutex::new(Book::default()) });
        guard.configure(level, blocks);
        guard
    }

    pub fn configure(&self, level: Level, blocks: &[String]) {
        let mut book = self.book.lock().unwrap();
        book.level = level;
        book.blocks = blocks.iter().filter_map(|b| ip(b)).collect();
    }

    pub fn handshake(&self) -> Duration {
        rules(self.book.lock().unwrap().level).map(|r| r.handshake).unwrap_or(PLAIN_HANDSHAKE)
    }

    pub fn admit(self: &Arc<Self>, ip: IpAddr) -> Option<Ticket> {
        let ip = ip.to_canonical();
        let now = Instant::now();
        let mut book = self.book.lock().unwrap();
        let limit = rules(book.level).map(|r| r.open).unwrap_or(u32::MAX);
        if !book.knock(ip, now) || book.open.get(&ip).copied().unwrap_or(0) >= limit {
            book.refuse(now);
            return None;
        }
        *book.open.entry(ip).or_insert(0) += 1;
        Some(Ticket { guard: self.clone(), ip })
    }

    pub fn new_flow(&self, ip: IpAddr) -> bool {
        let now = Instant::now();
        let mut book = self.book.lock().unwrap();
        let let_in = book.knock(ip.to_canonical(), now);
        if !let_in {
            book.refuse(now);
        }
        let_in
    }

    pub fn allowed(&self, ip: IpAddr) -> bool {
        let mut book = self.book.lock().unwrap();
        if book.blocks.is_empty() && book.bans.is_empty() {
            return true;
        }
        !book.shut(ip.to_canonical(), Instant::now())
    }

    pub fn unban(&self, ip: IpAddr) -> bool {
        let mut book = self.book.lock().unwrap();
        book.recent.remove(&ip);
        book.bans.remove(&ip).is_some()
    }

    pub fn sweep(&self) {
        let now = Instant::now();
        let mut book = self.book.lock().unwrap();
        book.bans.retain(|_, until| *until > now);
        book.recent.retain(|_, (start, _)| now.duration_since(*start) <= WINDOW);
        while book.refused.front().is_some_and(|(at, _)| now.duration_since(*at) > HOUR) {
            book.refused.pop_front();
        }
    }

    pub fn status(&self) -> Value {
        let book = self.book.lock().unwrap();
        let rules = rules(book.level);
        json!({
            "level": book.level,
            "rate": rules.as_ref().map(|r| r.rate),
            "open": rules.as_ref().map(|r| r.open),
            "handshake": rules.as_ref().map(|r| r.handshake.as_secs()),
            "ban": rules.as_ref().map(|r| r.ban.as_secs()),
            "blocked": book.blocks.len(),
            "banned": book.bans.len(),
            "refused": book.refused.iter().map(|(_, n)| n).sum::<u64>(),
        })
    }

    pub fn list(&self) -> Value {
        let now = Instant::now();
        let book = self.book.lock().unwrap();
        let mut blocks: Vec<String> = book.blocks.iter().map(IpAddr::to_string).collect();
        blocks.sort();
        let mut bans: Vec<(IpAddr, u64)> = book
            .bans
            .iter()
            .filter(|(_, until)| **until > now)
            .map(|(ip, until)| (*ip, until.duration_since(now).as_secs()))
            .collect();
        bans.sort();
        let bans: Vec<Value> = bans.into_iter().map(|(ip, left)| json!({ "ip": ip.to_string(), "left": left })).collect();
        json!({ "blocks": blocks, "bans": bans })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn addr(text: &str) -> IpAddr {
        ip(text).unwrap()
    }

    #[test]
    fn too_many_connections_ban_the_address_for_a_while() {
        let guard = Guard::new(Level::High, &[]);
        let player = addr("203.0.113.7");
        for _ in 0..6 {
            assert!(guard.new_flow(player));
        }
        assert!(!guard.new_flow(player));
        assert!(!guard.allowed(player));
        assert!(guard.allowed(addr("203.0.113.8")));
        assert_eq!(guard.list()["bans"][0]["ip"], "203.0.113.7");
        assert!(guard.unban(player));
        assert!(guard.allowed(player));
        assert_eq!(guard.status()["refused"], 1);
    }

    #[test]
    fn open_connections_per_address_are_capped_and_freed() {
        let guard = Guard::new(Level::High, &[]);
        let player = addr("198.51.100.2");
        let tickets: Vec<Ticket> = (0..4).map(|_| guard.admit(player).unwrap()).collect();
        assert!(guard.admit(player).is_none());
        drop(tickets);
        guard.unban(player);
        assert!(guard.admit(player).is_some());
    }

    #[test]
    fn blocked_addresses_stay_out_even_with_protection_off() {
        let guard = Guard::new(Level::Off, &["::ffff:192.0.2.9".to_string()]);
        assert!(guard.admit(addr("192.0.2.9")).is_none());
        assert!(!guard.allowed(addr("192.0.2.9")));
        for _ in 0..100 {
            assert!(guard.new_flow(addr("192.0.2.10")));
        }
    }
}
