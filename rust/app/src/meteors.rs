//! Real yearly meteor showers and the timing of big meteors (pure, no GTK).

pub struct Shower {
    pub name: &'static str,
    pub from: (u32, u32),
    pub peak: (u32, u32),
    pub to: (u32, u32),
    pub rate: u32,
}

/// Meteors per hour at the peak of this shower.
pub fn rate_of(s: &Shower) -> u32 {
    s.rate
}

static SHOWERS: &[Shower] = &[
    Shower { name: "Quadrantids", from: (1, 1), peak: (1, 3), to: (1, 5), rate: 40 },
    Shower { name: "Lyrids", from: (4, 16), peak: (4, 22), to: (4, 25), rate: 18 },
    Shower { name: "Eta Aquariids", from: (4, 28), peak: (5, 6), to: (5, 15), rate: 50 },
    Shower { name: "Perseids", from: (8, 5), peak: (8, 12), to: (8, 18), rate: 100 },
    Shower { name: "Orionids", from: (10, 16), peak: (10, 21), to: (10, 27), rate: 25 },
    Shower { name: "Leonids", from: (11, 14), peak: (11, 17), to: (11, 20), rate: 15 },
    Shower { name: "Geminids", from: (12, 10), peak: (12, 14), to: (12, 16), rate: 120 },
    Shower { name: "Ursids", from: (12, 17), peak: (12, 22), to: (12, 26), rate: 10 },
];

fn day_of_year(m: u32, d: u32) -> u32 {
    let days = [0u32, 31, 59, 90, 120, 151, 181, 212, 243, 273, 304, 334];
    if m < 1 || m > 12 {
        return 0;
    }
    days[(m - 1) as usize] + d
}

/// The shower that is on for this calendar day, if any. When two overlap the
/// one with the nearer peak wins.
pub fn shower_on(month: u32, day: u32) -> Option<&'static Shower> {
    let doy = day_of_year(month, day);
    let mut best: Option<(&'static Shower, u32)> = None;
    for s in SHOWERS {
        let from = day_of_year(s.from.0, s.from.1);
        let to = day_of_year(s.to.0, s.to.1);
        if doy >= from && doy <= to {
            let peak = day_of_year(s.peak.0, s.peak.1);
            let dist = if doy >= peak { doy - peak } else { peak - doy };
            match best {
                None => best = Some((s, dist)),
                Some((_, bd)) if dist < bd => best = Some((s, dist)),
                _ => {}
            }
        }
    }
    best.map(|(s, _)| s)
}

/// Seconds until the next big meteor. `r` is 0..1. In a shower 45 % of the
/// normal gap. Never under 40 s. `every_min <= 0` means never.
pub fn next_gap(every_min: f64, r: f64, shower: bool) -> f64 {
    if every_min <= 0.0 {
        return f64::INFINITY;
    }
    let r = r.clamp(0.0, 1.0);
    let base = every_min * 60.0 * (0.5 + r);
    let g = if shower { base * 0.45 } else { base };
    g.max(40.0)
}

/// How many small meteors follow a big one within 8 s: 0..2, in a shower 2..5.
pub fn burst(r: f64, shower: bool) -> usize {
    let r = r.clamp(0.0, 1.0);
    if shower {
        2 + (r * 3.0) as usize
    } else {
        ((r * 3.0) as usize).min(2)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn quadrantids_peak() {
        let s = shower_on(1, 3).expect("shower");
        assert_eq!(s.name, "Quadrantids");
    }

    #[test]
    fn lyrids_peak() {
        let s = shower_on(4, 22).expect("shower");
        assert_eq!(s.name, "Lyrids");
    }

    #[test]
    fn eta_aquariids_peak() {
        let s = shower_on(5, 6).expect("shower");
        assert_eq!(s.name, "Eta Aquariids");
    }

    #[test]
    fn perseids_peak() {
        let s = shower_on(8, 12).expect("shower");
        assert_eq!(s.name, "Perseids");
    }

    #[test]
    fn orionids_peak() {
        let s = shower_on(10, 21).expect("shower");
        assert_eq!(s.name, "Orionids");
    }

    #[test]
    fn leonids_peak() {
        let s = shower_on(11, 17).expect("shower");
        assert_eq!(s.name, "Leonids");
    }

    #[test]
    fn geminids_peak() {
        let s = shower_on(12, 14).expect("shower");
        assert_eq!(s.name, "Geminids");
    }

    #[test]
    fn ursids_peak() {
        let s = shower_on(12, 22).expect("shower");
        assert_eq!(s.name, "Ursids");
    }

    #[test]
    fn no_shower_in_march() {
        assert!(shower_on(3, 15).is_none());
    }

    #[test]
    fn boundary_start_and_end() {
        assert_eq!(shower_on(1, 1).map(|s| s.name), Some("Quadrantids"));
        assert_eq!(shower_on(1, 5).map(|s| s.name), Some("Quadrantids"));
        assert!(shower_on(1, 6).is_none());
        assert_eq!(shower_on(12, 17).map(|s| s.name), Some("Ursids"));
        assert_eq!(shower_on(12, 26).map(|s| s.name), Some("Ursids"));
        assert!(shower_on(12, 27).is_none());
    }

    #[test]
    fn next_gap_zero_is_infinite() {
        assert!(next_gap(0.0, 0.5, false).is_infinite());
        assert!(next_gap(-1.0, 0.5, true).is_infinite());
    }

    #[test]
    fn next_gap_normal_range() {
        let g = next_gap(6.0, 0.5, false);
        assert!((g - 360.0).abs() < 1e-6);
        let g2 = next_gap(6.0, 0.0, false);
        assert!((g2 - 180.0).abs() < 1e-6);
        let g3 = next_gap(6.0, 1.0, false);
        assert!((g3 - 540.0).abs() < 1e-6);
    }

    #[test]
    fn next_gap_shower_is_45_percent() {
        let g = next_gap(6.0, 0.5, true);
        assert!((g - 360.0 * 0.45).abs() < 1e-6);
    }

    #[test]
    fn next_gap_never_under_40() {
        let g = next_gap(0.1, 0.0, true);
        assert!((g - 40.0).abs() < 1e-6);
        let g2 = next_gap(0.01, 0.0, false);
        assert!((g2 - 40.0).abs() < 1e-6);
    }

    #[test]
    fn burst_normal_range() {
        for i in 0..=10 {
            let r = i as f64 / 10.0;
            let b = burst(r, false);
            assert!(b <= 2, "r={} b={}", r, b);
        }
    }

    #[test]
    fn burst_shower_range() {
        for i in 0..=10 {
            let r = i as f64 / 10.0;
            let b = burst(r, true);
            assert!(b >= 2 && b <= 5, "r={} b={}", r, b);
        }
    }

    #[test]
    fn burst_zero_and_one() {
        assert_eq!(burst(0.0, false), 0);
        assert_eq!(burst(0.0, true), 2);
        assert_eq!(burst(1.0, false), 2);
        assert_eq!(burst(1.0, true), 5);
    }

    #[test]
    fn rate_of_peak() {
        let s = shower_on(8, 12).expect("shower");
        assert_eq!(rate_of(s), 100);
    }

    #[test]
    fn rate_of_all_showers() {
        for s in SHOWERS {
            assert!(rate_of(s) > 0, "{} has no rate", s.name);
        }
    }
}
