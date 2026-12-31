//! The number of scrollback lines: config value, slider value and text.
//! Pure logic, no GTK.

pub const UNLIMITED: i64 = -1;
pub const DEFAULT: i64 = 10_000;
/// The last step of the slider in the settings window (one step after 200000) means "no limit".
pub const SLIDER_TOP: i64 = 201_000;

const MAX_LINES: i64 = 1_000_000_000;
const SLIDER_MAX: i64 = 200_000;
const SLIDER_MIN: i64 = 1_000;

/// The value of `scrollback` in config.json. None = wrong value: the caller takes DEFAULT.
pub fn parse(v: &serde_json::Value) -> Option<i64> {
    if let Some(n) = v.as_f64() {
        if !n.is_finite() {
            return None;
        }
        if n == -1.0 {
            return Some(UNLIMITED);
        }
        if n < 0.0 {
            return None;
        }
        let t = n.trunc();
        if t > MAX_LINES as f64 {
            return None;
        }
        return Some(t as i64);
    }
    if let Some(s) = v.as_str() {
        let t = s.trim().to_ascii_lowercase();
        if t == "unlimited" || t == "infinite" || t == "no limit" || t == "-1" {
            return Some(UNLIMITED);
        }
        if !t.is_empty() && t.chars().all(|c| c.is_ascii_digit()) {
            if let Ok(n) = t.parse::<i64>() {
                if n >= 0 && n <= MAX_LINES {
                    return Some(n);
                }
            }
        }
        return None;
    }
    None
}

/// Number of the config -> number of the slider: -1 -> SLIDER_TOP, more than 200000 -> 200000, else at least 1000.
pub fn to_slider(n: i64) -> i64 {
    if n < 0 {
        SLIDER_TOP
    } else if n > SLIDER_MAX {
        SLIDER_MAX
    } else {
        n.max(SLIDER_MIN)
    }
}

/// Number of the slider -> number for config.json: above 200000 -> -1, else unchanged.
pub fn from_slider(n: i64) -> i64 {
    if n > SLIDER_MAX {
        UNLIMITED
    } else {
        n
    }
}

/// "no limit" for -1 and for SLIDER_TOP and more on the slider, else "10000 lines".
pub fn slider_text(n: i64) -> String {
    if n < 0 || n >= SLIDER_TOP {
        "no limit".to_string()
    } else {
        format!("{} lines", n)
    }
}

/// For the importer: a number found in the settings of another terminal.
/// Below 0 -> -1 (there it means no limit). 0..500 -> 500. Above 1_000_000_000 -> -1. Else unchanged.
pub fn from_other(n: i64) -> i64 {
    if n < 0 {
        UNLIMITED
    } else if n < 500 {
        500
    } else if n > MAX_LINES {
        UNLIMITED
    } else {
        n
    }
}

/// More lines for a while (copy mode, session log): no limit stays no limit.
pub fn with_spare(n: i64, spare: i64) -> i64 {
    if n < 0 {
        UNLIMITED
    } else {
        n.saturating_add(spare)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn parse_table() {
        let cases: Vec<(serde_json::Value, Option<i64>)> = vec![
            (json!(-1), Some(-1)),
            (json!(-1.0), Some(-1)),
            (json!(0), Some(0)),
            (json!(5000), Some(5000)),
            (json!(5000.7), Some(5000)),
            (json!(1_000_000_000), Some(1_000_000_000)),
            (json!(1_000_000_001), None),
            (json!(-5), None),
            (json!(2e18), None),
            (json!(true), None),
            (json!(null), None),
            (json!(""), None),
            (json!("many"), None),
            (json!([]), None),
            (json!({}), None),
            (json!("unlimited"), Some(-1)),
            (json!("  Infinite "), Some(-1)),
            (json!("No Limit"), Some(-1)),
            (json!("-1"), Some(-1)),
            (json!(" 42 "), Some(42)),
            (json!("1000000001"), None),
            (json!("12a"), None),
        ];
        let mut wrong: Vec<String> = Vec::new();
        for (v, want) in &cases {
            let got = parse(v);
            if got != *want {
                wrong.push(format!("{}: got {:?}, want {:?}", v, got, want));
            }
        }
        assert!(wrong.is_empty(), "wrong rows: {}", wrong.join("; "));
    }

    #[test]
    fn to_slider_values() {
        assert_eq!(to_slider(-1), SLIDER_TOP);
        assert_eq!(to_slider(0), 1_000);
        assert_eq!(to_slider(500), 1_000);
        assert_eq!(to_slider(10_000), 10_000);
        assert_eq!(to_slider(200_000), 200_000);
        assert_eq!(to_slider(500_000), 200_000);
    }

    #[test]
    fn from_slider_values() {
        assert_eq!(from_slider(SLIDER_TOP), -1);
        assert_eq!(from_slider(200_001), -1);
        assert_eq!(from_slider(200_000), 200_000);
        assert_eq!(from_slider(10_000), 10_000);
    }

    #[test]
    fn slider_text_values() {
        assert_eq!(slider_text(-1).as_str(), "no limit");
        assert_eq!(slider_text(SLIDER_TOP).as_str(), "no limit");
        assert_eq!(slider_text(SLIDER_TOP + 5).as_str(), "no limit");
        assert_eq!(slider_text(10_000).as_str(), "10000 lines");
        assert_eq!(slider_text(1_000).as_str(), "1000 lines");
    }

    #[test]
    fn from_other_values() {
        assert_eq!(from_other(-1), -1);
        assert_eq!(from_other(-50), -1);
        assert_eq!(from_other(0), 500);
        assert_eq!(from_other(499), 500);
        assert_eq!(from_other(500), 500);
        assert_eq!(from_other(10_000), 10_000);
        assert_eq!(from_other(1_000_000_000), 1_000_000_000);
        assert_eq!(from_other(1_000_000_001), -1);
    }

    #[test]
    fn with_spare_values() {
        assert_eq!(with_spare(-1, 5_000), -1);
        assert_eq!(with_spare(10_000, 5_000), 15_000);
        assert_eq!(with_spare(i64::MAX, 10), i64::MAX);
    }
}
