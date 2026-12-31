//! How many bytes VTE gets at once.
//! Pure: only std, no clock inside (times are parameters).

pub const MOST: usize = 4 * 1024 * 1024;
pub const LEAST: usize = 256 * 1024;
/// One round (work of VTE, picture, wait for the next one) should take this long.
pub const ROUND_MS: f64 = 60.0;

#[derive(Debug, Clone)]
pub struct Pace {
    chunk: usize,
    last_ms: Option<f64>,
}

impl Pace {
    /// Starts with 1 MB.
    pub fn new() -> Pace {
        Pace {
            chunk: 1024 * 1024,
            last_ms: None,
        }
    }

    /// So many bytes may wait in VTE.
    pub fn chunk(&self) -> usize {
        self.chunk
    }

    /// VTE has worked through what it had. `now_ms`: any clock in milliseconds.
    /// `full`: more bytes were waiting because the limit was reached (else the
    /// round says nothing about the speed).
    pub fn round(&mut self, now_ms: f64, full: bool) {
        let last = self.last_ms;
        self.last_ms = Some(now_ms);
        if !full {
            self.last_ms = None;
            return;
        }
        let Some(last) = last else {
            return;
        };
        let time = now_ms - last;
        if time <= 0.0 || time > 2000.0 {
            return;
        }
        let factor = (ROUND_MS / time).clamp(0.5, 1.25);
        let next = (self.chunk as f64 * factor) as usize;
        self.chunk = next.clamp(LEAST, MOST);
    }

    /// The flood is over (nothing waits): the next round starts a new
    /// measurement. The chunk stays.
    pub fn rest(&mut self) {
        self.last_ms = None;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sim(mbps: f64, rounds: usize) -> Pace {
        let mut p = Pace::new();
        let mut now = 0.0;
        for _ in 0..rounds {
            let time = p.chunk() as f64 / (mbps * 1e6) * 1000.0 + 10.0;
            now += time;
            p.round(now, true);
        }
        p
    }

    #[test]
    fn starts_at_one_mb() {
        assert_eq!(Pace::new().chunk(), 1024 * 1024);
    }

    #[test]
    fn fast_terminal_gets_large_pieces() {
        let p = sim(80.0, 20);
        assert!(p.chunk() > 3_500_000, "chunk {}", p.chunk());
    }

    #[test]
    fn slow_terminal_settles_near_round_ms() {
        let mut p = Pace::new();
        let mut now = 0.0;
        let mut last_time = 0.0;
        for _ in 0..20 {
            let time = p.chunk() as f64 / (20.0 * 1e6) * 1000.0 + 10.0;
            now += time;
            last_time = time;
            p.round(now, true);
        }
        assert!(last_time >= 55.0 && last_time <= 65.0, "time {}", last_time);
    }

    #[test]
    fn sudden_slow_down_recovers() {
        let mut p = sim(80.0, 10);
        let mut now = 0.0;
        let mut last_time = 0.0;
        for _ in 0..6 {
            let time = p.chunk() as f64 / (10.0 * 1e6) * 1000.0 + 10.0;
            now += time;
            last_time = time;
            p.round(now, true);
        }
        assert!(last_time < 80.0, "time {}", last_time);
    }

    #[test]
    fn not_full_changes_nothing() {
        let mut p = Pace::new();
        p.round(100.0, true);
        p.round(200.0, false);
        assert_eq!(p.chunk(), 1024 * 1024);
    }

    #[test]
    fn rest_starts_a_new_measurement() {
        let mut p = Pace::new();
        p.round(100.0, true);
        p.round(200.0, true);
        let before = p.chunk();
        p.rest();
        p.round(300.0, true);
        assert_eq!(p.chunk(), before);
    }

    #[test]
    fn long_pause_changes_nothing() {
        let mut p = Pace::new();
        p.round(100.0, true);
        p.round(200.0, true);
        let before = p.chunk();
        p.round(5200.0, true);
        assert_eq!(p.chunk(), before);
    }
}
