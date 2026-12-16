use std::collections::VecDeque;

const KEPT: usize = 12;

#[derive(Default)]
pub struct Samples {
    recent: VecDeque<Option<u64>>,
    pub reconnects: u64,
}

impl Samples {
    pub fn answered(&mut self, rtt: u64) {
        self.push(Some(rtt));
    }

    pub fn lost(&mut self) {
        self.push(None);
    }

    fn push(&mut self, sample: Option<u64>) {
        if self.recent.len() == KEPT {
            self.recent.pop_front();
        }
        self.recent.push_back(sample);
    }

    pub fn clear(&mut self) {
        self.recent.clear();
    }

    pub fn latest(&self) -> Option<u64> {
        self.recent.iter().rev().find_map(|s| *s)
    }

    pub fn jitter(&self) -> Option<u64> {
        let rtts: Vec<u64> = self.recent.iter().filter_map(|s| *s).collect();
        if rtts.len() < 2 {
            return None;
        }
        let total: u64 = rtts.windows(2).map(|w| w[0].abs_diff(w[1])).sum();
        Some(total / (rtts.len() as u64 - 1))
    }

    pub fn lost_count(&self) -> u64 {
        self.recent.iter().filter(|s| s.is_none()).count() as u64
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Grade {
    Good,
    Fair,
    Poor,
}

pub fn grade(rtt: u64, jitter: u64, lost: u64) -> Grade {
    if rtt < 60 && jitter < 15 && lost == 0 {
        Grade::Good
    } else if rtt < 150 && jitter < 40 && lost <= 1 {
        Grade::Fair
    } else {
        Grade::Poor
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn jitter_is_the_average_change_between_pings() {
        let mut samples = Samples::default();
        for rtt in [20, 24, 20, 28] {
            samples.answered(rtt);
        }
        assert_eq!(samples.jitter(), Some(5));
        assert_eq!(samples.latest(), Some(28));
        samples.lost();
        assert_eq!(samples.lost_count(), 1);
        assert_eq!(samples.latest(), Some(28));
    }

    #[test]
    fn grades_follow_ping_jitter_and_loss() {
        assert_eq!(grade(25, 3, 0), Grade::Good);
        assert_eq!(grade(25, 3, 1), Grade::Fair);
        assert_eq!(grade(90, 10, 0), Grade::Fair);
        assert_eq!(grade(200, 3, 0), Grade::Poor);
        assert_eq!(grade(30, 3, 3), Grade::Poor);
    }

    #[test]
    fn only_the_last_twelve_pings_count() {
        let mut samples = Samples::default();
        samples.lost();
        for _ in 0..12 {
            samples.answered(20);
        }
        assert_eq!(samples.lost_count(), 0);
    }
}
