use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Mutex;
use std::time::{Duration, Instant};

pub const LOWEST: u64 = 8_000;

#[derive(Clone, Copy)]
pub enum Way {
    In,
    Out,
}

#[derive(Default)]
struct Bucket {
    tokens: f64,
    at: Option<Instant>,
}

#[derive(Default)]
pub struct Limit {
    rate: AtomicU64,
    inbound: Mutex<Bucket>,
    outbound: Mutex<Bucket>,
}

impl Limit {
    pub fn set(&self, rate: Option<u64>) {
        self.rate.store(rate.unwrap_or(0), Ordering::Relaxed);
    }

    pub fn rate(&self) -> Option<u64> {
        Some(self.rate.load(Ordering::Relaxed)).filter(|r| *r > 0)
    }

    fn refilled(&self, way: Way, rate: u64) -> std::sync::MutexGuard<'_, Bucket> {
        let mut bucket = match way {
            Way::In => self.inbound.lock().unwrap(),
            Way::Out => self.outbound.lock().unwrap(),
        };
        let now = Instant::now();
        let rate = rate as f64;
        bucket.tokens = match bucket.at {
            Some(at) => (bucket.tokens + now.duration_since(at).as_secs_f64() * rate).min(rate),
            None => rate,
        };
        bucket.at = Some(now);
        bucket
    }

    pub async fn wait(&self, way: Way, bytes: usize) {
        let Some(rate) = self.rate() else { return };
        let delay = {
            let mut bucket = self.refilled(way, rate);
            bucket.tokens -= bytes as f64;
            (bucket.tokens < 0.0).then(|| Duration::from_secs_f64(-bucket.tokens / rate as f64))
        };
        if let Some(delay) = delay {
            tokio::time::sleep(delay).await;
        }
    }

    pub fn allow(&self, way: Way, bytes: usize) -> bool {
        let Some(rate) = self.rate() else { return true };
        let mut bucket = self.refilled(way, rate);
        if bucket.tokens < bytes as f64 {
            return false;
        }
        bucket.tokens -= bytes as f64;
        true
    }
}

pub fn parse(text: &str) -> Result<u64, String> {
    let text = text.trim().to_ascii_lowercase();
    let text = text.strip_suffix("/s").unwrap_or(&text);
    let units: [(&str, f64); 6] = [
        ("kbit", 1e3 / 8.0),
        ("mbit", 1e6 / 8.0),
        ("gbit", 1e9 / 8.0),
        ("kb", 1e3),
        ("mb", 1e6),
        ("gb", 1e9),
    ];
    let wrong = || format!("{text} is not a speed. Write it like 20mbit, 500kbit or 5mb (megabytes per second).");
    let (number, scale) = units
        .iter()
        .find_map(|(unit, scale)| text.strip_suffix(unit).map(|n| (n.trim(), *scale)))
        .ok_or_else(wrong)?;
    let value: f64 = number.parse().map_err(|_| wrong())?;
    if !value.is_finite() || value <= 0.0 {
        return Err(wrong());
    }
    let bytes = (value * scale).round() as u64;
    if bytes < LOWEST {
        return Err(format!("{text} is too low. The lowest limit is 64kbit."));
    }
    Ok(bytes)
}

pub fn shown(bytes: u64) -> String {
    let bits = bytes as f64 * 8.0;
    let (value, unit) = if bits >= 1e9 {
        (bits / 1e9, "Gbit/s")
    } else if bits >= 1e6 {
        (bits / 1e6, "Mbit/s")
    } else {
        (bits / 1e3, "kbit/s")
    };
    let number = format!("{value:.1}");
    format!("{} {unit}", number.strip_suffix(".0").unwrap_or(&number))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_speeds_in_bits_and_bytes() {
        assert_eq!(parse("20mbit").unwrap(), 2_500_000);
        assert_eq!(parse("500kbit").unwrap(), 62_500);
        assert_eq!(parse("5MB").unwrap(), 5_000_000);
        assert_eq!(parse("1.5 Gbit/s").unwrap(), 187_500_000);
        assert!(parse("10kbit").is_err());
        assert!(parse("fast").is_err());
        assert!(parse("-3mbit").is_err());
    }

    #[test]
    fn shows_speeds_in_bits() {
        assert_eq!(shown(2_500_000), "20 Mbit/s");
        assert_eq!(shown(62_500), "500 kbit/s");
        assert_eq!(shown(187_500_000), "1.5 Gbit/s");
    }

    #[test]
    fn a_full_bucket_lets_one_second_through_then_drops() {
        let limit = Limit::default();
        assert!(limit.allow(Way::In, 1_000_000));
        limit.set(Some(10_000));
        assert!(limit.allow(Way::In, 6_000));
        assert!(!limit.allow(Way::In, 6_000));
        assert!(limit.allow(Way::Out, 6_000));
    }

    #[tokio::test]
    async fn going_over_the_rate_waits() {
        let limit = Limit::default();
        limit.set(Some(100_000));
        let start = Instant::now();
        limit.wait(Way::In, 100_000).await;
        limit.wait(Way::In, 20_000).await;
        assert!(start.elapsed() >= Duration::from_millis(150));
    }
}
