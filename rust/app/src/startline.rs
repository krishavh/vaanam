//! Time line of one start: `VAANAM_TRACE=start` prints one line per step.

use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

static ZERO: OnceLock<Instant> = OnceLock::new();
static ON: OnceLock<bool> = OnceLock::new();
static SEEN: Mutex<Vec<&'static str>> = Mutex::new(Vec::new());

/// Is `start` one of the comma parts of the trace value?
pub(crate) fn wants(value: Option<&str>) -> bool {
    match value {
        Some(v) => v.split(',').any(|p| p.trim() == "start"),
        None => false,
    }
}

/// Field 22 (`starttime`) of a `/proc/<pid>/stat` line.
pub(crate) fn start_ticks(stat: &str) -> Option<u64> {
    let idx = stat.rfind(')')?;
    let rest = stat.get(idx + 1..)?;
    rest.split_whitespace().nth(19)?.parse::<u64>().ok()
}

/// Age of the process in seconds: uptime - ticks/hz, or 0.0 when out of range.
pub(crate) fn age_secs(uptime: &str, ticks: u64, hz: i64) -> f64 {
    if hz <= 0 {
        return 0.0;
    }
    let up = match uptime.split_whitespace().next() {
        Some(s) => match s.parse::<f64>() {
            Ok(v) => v,
            Err(_) => return 0.0,
        },
        None => return 0.0,
    };
    let age = up - (ticks as f64) / (hz as f64);
    if (0.0..=5.0).contains(&age) {
        age
    } else {
        0.0
    }
}

/// One trace line.
pub(crate) fn line(ms: f64, what: &str) -> String {
    format!("START {:>7.1} ms  {}", ms, what)
}

/// Is the start trace on?
pub(crate) fn on() -> bool {
    *ON.get_or_init(|| {
        let v = std::env::var("VAANAM_TRACE").ok();
        wants(v.as_deref())
    })
}

fn elapsed_ms() -> f64 {
    match ZERO.get() {
        Some(z) => z.elapsed().as_secs_f64() * 1000.0,
        None => 0.0,
    }
}

fn process_age() -> Duration {
    let stat = match std::fs::read_to_string("/proc/self/stat") {
        Ok(s) => s,
        Err(_) => return Duration::ZERO,
    };
    let ticks = match start_ticks(&stat) {
        Some(t) => t,
        None => return Duration::ZERO,
    };
    let uptime = match std::fs::read_to_string("/proc/uptime") {
        Ok(s) => s,
        Err(_) => return Duration::ZERO,
    };
    // SAFETY: sysconf is a plain libc query with no side effects.
    let hz = unsafe { libc::sysconf(libc::_SC_CLK_TCK) } as i64;
    Duration::from_secs_f64(age_secs(&uptime, ticks, hz))
}

/// Store the zero point of the time line. Call first in `main()`.
pub(crate) fn begin() {
    let now = Instant::now();
    let zero = if on() {
        let age = process_age();
        now.checked_sub(age).unwrap_or(now)
    } else {
        now
    };
    let _ = ZERO.set(zero);
}

/// Print one step of the start when the switch is on.
pub(crate) fn mark(what: &str) {
    if !on() {
        return;
    }
    let ms = elapsed_ms();
    eprintln!("{}", line(ms, what));
}

/// Like `mark`, but each text is printed only the first time.
pub(crate) fn once(what: &'static str) {
    if !on() {
        return;
    }
    {
        let mut seen = match SEEN.lock() {
            Ok(g) => g,
            Err(p) => p.into_inner(),
        };
        if seen.iter().any(|s| *s == what) {
            return;
        }
        seen.push(what);
    }
    let ms = elapsed_ms();
    eprintln!("{}", line(ms, what));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wants_reads_the_comma_list() {
        assert!(!wants(None));
        assert!(!wants(Some("")));
        assert!(!wants(Some("started")));
        assert!(!wants(Some("frames")));
        assert!(wants(Some("start")));
        assert!(wants(Some("frames,start")));
        assert!(wants(Some(" start , frames")));
        assert!(wants(Some("started,start")));
    }

    #[test]
    fn start_ticks_finds_field_22() {
        let stat = "1234 (my (odd) prog) S 1 2 3 4 5 6 7 8 9 10 11 12 13 14 15 16 17 18 987654 100";
        assert_eq!(start_ticks(stat), Some(987654));
        assert_eq!(start_ticks("no parens"), None);
        assert_eq!(start_ticks("1 (x) S 1 2"), None);
    }

    #[test]
    fn age_secs_checks_the_range() {
        assert_eq!(age_secs("100.50 200.00", 10050, 100), 0.0);
        assert_eq!(age_secs("100.50 200.00", 10000, 100), 0.5);
        assert_eq!(age_secs("100.50 200.00", 10000, 0), 0.0);
        assert_eq!(age_secs("100.50 200.00", 10000, -1), 0.0);
        assert_eq!(age_secs("nope", 10000, 100), 0.0);
        assert_eq!(age_secs("", 10000, 100), 0.0);
        assert_eq!(age_secs("100.50 200.00", 20000, 100), 0.0);
    }

    #[test]
    fn line_has_the_fixed_shape() {
        assert_eq!(line(42.34, "gtk ready"), "START    42.3 ms  gtk ready");
        assert_eq!(line(0.0, "boot"), "START     0.0 ms  boot");
    }
}
