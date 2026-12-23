// Shortcut coach: teaches a key at the moment an action is run the slow way.
// Pure logic, no GTK. State lives in <data_dir>/coach.json.

use std::collections::HashMap;
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};

use crate::keymap;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Via {
    Key,
    Overlay,
    Click,
    Typed,
    Script,
}

const EXCLUDED: &[&str] = &[
    "shortcuts",
    "palette",
    "quit",
    "focus-jot",
    "ghost-accept",
    "ghost-word",
    "ghost-hide",
];

const LEARNED_AT: u32 = 3;
const PER_ACTION_GAP_S: u64 = 20 * 60;
const GLOBAL_WINDOW_S: u64 = 10 * 60;
const GLOBAL_MAX_TIPS: usize = 3;
const RECENT_MAX: usize = 10;

static WARNED: AtomicBool = AtomicBool::new(false);

fn warn_once() {
    if !WARNED.swap(true, Ordering::Relaxed) {
        eprintln!("vaanam: coach: could not write state file");
    }
}

pub struct Coach {
    enabled: bool,
    dir_path: Option<std::path::PathBuf>,
    uses: HashMap<String, u32>,
    tips: HashMap<String, u64>,
    recent: Vec<u64>,
}

impl Coach {
    /// State file: `<data_dir>/coach.json`. A missing or bad file = empty state. Never panics.
    pub fn load(data_dir: &Path, enabled: bool) -> Coach {
        let mut c = Coach {
            enabled,
            dir_path: Some(data_dir.to_path_buf()),
            uses: HashMap::new(),
            tips: HashMap::new(),
            recent: Vec::new(),
        };
        let path = data_dir.join("coach.json");
        let raw = match std::fs::read_to_string(&path) {
            Ok(r) => r,
            Err(_) => return c,
        };
        let v: serde_json::Value = match serde_json::from_str(&raw) {
            Ok(v) => v,
            Err(_) => return c,
        };
        if let Some(obj) = v.get("uses").and_then(|x| x.as_object()) {
            for (k, val) in obj {
                if let Some(n) = val.as_u64() {
                    c.uses.insert(k.clone(), n.min(u32::MAX as u64) as u32);
                }
            }
        }
        if let Some(obj) = v.get("tips").and_then(|x| x.as_object()) {
            for (k, val) in obj {
                if let Some(n) = val.as_u64() {
                    c.tips.insert(k.clone(), n);
                }
            }
        }
        if let Some(arr) = v.get("recent").and_then(|x| x.as_array()) {
            let mut times: Vec<u64> = arr.iter().filter_map(|x| x.as_u64()).collect();
            if times.len() > RECENT_MAX {
                let drop = times.len() - RECENT_MAX;
                times.drain(0..drop);
            }
            c.recent = times;
        }
        c
    }

    /// Call for every action the window runs. Returns the tip to show, or `None`.
    pub fn on_action(&mut self, id: &str, via: Via, mac: bool, now_unix: u64) -> Option<String> {
        match via {
            Via::Script => None,
            Via::Key => {
                let e = self.uses.entry(id.to_string()).or_insert(0);
                *e = e.saturating_add(1);
                self.save();
                None
            }
            Via::Overlay | Via::Click | Via::Typed => {
                if !self.enabled {
                    return None;
                }
                let tip = tip_text(id, mac);
                if tip.is_empty() {
                    return None;
                }
                if EXCLUDED.contains(&id) {
                    return None;
                }
                if self.key_uses(id) >= LEARNED_AT {
                    return None;
                }
                if let Some(&last) = self.tips.get(id) {
                    if now_unix.saturating_sub(last) < PER_ACTION_GAP_S {
                        return None;
                    }
                }
                let recent_count = self
                    .recent
                    .iter()
                    .filter(|&&t| now_unix.saturating_sub(t) < GLOBAL_WINDOW_S)
                    .count();
                if recent_count >= GLOBAL_MAX_TIPS {
                    return None;
                }
                self.tips.insert(id.to_string(), now_unix);
                self.recent.push(now_unix);
                if self.recent.len() > RECENT_MAX {
                    let drop = self.recent.len() - RECENT_MAX;
                    self.recent.drain(0..drop);
                }
                self.save();
                Some(tip)
            }
        }
    }

    /// `COACH enabled=true tips=2 learned=3 known=split-right,new-tab,find`
    pub fn dump(&self) -> String {
        let learned = self.learned();
        format!(
            "COACH enabled={} tips={} learned={} known={}",
            self.enabled,
            self.tips.len(),
            learned.len(),
            learned.join(",")
        )
    }

    /// Action ids the person has learned (key used 3 times or more), most used first.
    pub fn learned(&self) -> Vec<String> {
        let mut v: Vec<(&String, &u32)> = self
            .uses
            .iter()
            .filter(|(_, &n)| n >= LEARNED_AT)
            .collect();
        v.sort_by(|a, b| b.1.cmp(a.1).then(a.0.cmp(b.0)));
        v.into_iter().map(|(k, _)| k.clone()).collect()
    }

    /// Number of key uses of one action.
    pub fn key_uses(&self, id: &str) -> u32 {
        self.uses.get(id).copied().unwrap_or(0)
    }

    fn save(&self) {
        let dir = match self.dir() {
            Some(d) => d,
            None => return,
        };
        let path = dir.join("coach.json");
        let tmp = dir.join("coach.json.tmp");
        let body = serde_json::json!({
            "uses": &self.uses,
            "tips": &self.tips,
            "recent": &self.recent,
        });
        let text = match serde_json::to_string(&body) {
            Ok(t) => t,
            Err(_) => {
                warn_once();
                return;
            }
        };
        let res = std::fs::create_dir_all(&dir)
            .and_then(|_| std::fs::write(&tmp, text))
            .and_then(|_| std::fs::rename(&tmp, &path));
        if res.is_err() {
            warn_once();
        }
    }

    fn dir(&self) -> Option<std::path::PathBuf> {
        self.dir_path.clone()
    }
}

/// Pure: the tip text. `""` when the action has no key on this platform or is unknown.
/// Linux: `NEXT TIME  ·  CTRL+SHIFT+D  ·  SPLIT RIGHT`; Mac: `NEXT TIME  ·  ⌘D  ·  SPLIT RIGHT`
pub fn tip_text(id: &str, mac: bool) -> String {
    let sc = match keymap::get(id) {
        Some(s) => s,
        None => return String::new(),
    };
    let key = keymap::first_key(id, mac);
    if key.is_empty() {
        return String::new();
    }
    let pretty = keymap::pretty(&key, mac).to_uppercase();
    if pretty.is_empty() {
        return String::new();
    }
    let label = sc.label.to_uppercase();
    format!("NEXT TIME  \u{00b7}  {}  \u{00b7}  {}", pretty, label)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tmp(tag: &str) -> std::path::PathBuf {
        let mut p = std::env::temp_dir();
        let n = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        p.push(format!("vaanam-coach-test-{}-{}-{}", std::process::id(), tag, n));
        let _ = std::fs::create_dir_all(&p);
        p
    }

    #[test]
    fn tip_text_basic() {
        let t = tip_text("split-right", false);
        assert!(t.contains("NEXT TIME"), "tip: {}", t);
        assert!(t.contains("SPLIT"), "tip: {}", t);
        assert!(tip_text("no-such", false).is_empty());
    }

    #[test]
    fn tip_rate_limit_per_action() {
        let d = tmp("rate1");
        let mut c = Coach::load(&d, true);
        let t0 = 1_700_000_000u64;
        assert!(c.on_action("split-right", Via::Overlay, false, t0).is_some());
        assert!(c.on_action("split-right", Via::Overlay, false, t0 + 60).is_none());
        assert!(c.on_action("split-right", Via::Overlay, false, t0 + 21 * 60).is_some());
    }

    #[test]
    fn tip_global_limit() {
        let d = tmp("rate2");
        let mut c = Coach::load(&d, true);
        let t0 = 1_700_000_000u64;
        assert!(c.on_action("split-right", Via::Overlay, false, t0).is_some());
        assert!(c.on_action("split-down", Via::Click, false, t0 + 10).is_some());
        assert!(c.on_action("new-tab", Via::Typed, false, t0 + 20).is_some());
        assert!(c.on_action("next-tab", Via::Overlay, false, t0 + 30).is_none());
        assert!(c.on_action("next-tab", Via::Overlay, false, t0 + 11 * 60).is_some());
    }

    #[test]
    fn learned_after_three_keys() {
        let d = tmp("learn");
        let mut c = Coach::load(&d, true);
        let t0 = 1_700_000_000u64;
        for i in 0..3 {
            assert!(c.on_action("split-right", Via::Key, false, t0 + i).is_none());
        }
        assert_eq!(c.key_uses("split-right"), 3);
        assert!(c.learned().contains(&"split-right".to_string()));
        assert!(c.on_action("split-right", Via::Overlay, false, t0 + 10).is_none());
    }

    #[test]
    fn script_changes_nothing() {
        let d = tmp("script");
        let mut c = Coach::load(&d, true);
        assert!(c.on_action("split-right", Via::Script, false, 1_700_000_000).is_none());
        assert_eq!(c.key_uses("split-right"), 0);
        assert!(c.learned().is_empty());
        assert!(!d.join("coach.json").exists());
    }

    #[test]
    fn state_survives_reload() {
        let d = tmp("reload");
        {
            let mut c = Coach::load(&d, true);
            let _ = c.on_action("split-right", Via::Key, false, 1_700_000_000);
            let _ = c.on_action("split-down", Via::Key, false, 1_700_000_001);
        }
        let c = Coach::load(&d, true);
        assert_eq!(c.key_uses("split-right"), 1);
        assert_eq!(c.key_uses("split-down"), 1);
    }

    #[test]
    fn bad_json_is_empty() {
        let d = tmp("bad");
        let _ = std::fs::write(d.join("coach.json"), "{not json");
        let c = Coach::load(&d, true);
        assert_eq!(c.key_uses("split-right"), 0);
        assert!(c.learned().is_empty());
        assert!(c.dump().starts_with("COACH enabled=true"));
    }

    #[test]
    fn disabled_counts_keys_only() {
        let d = tmp("off");
        let mut c = Coach::load(&d, false);
        let t0 = 1_700_000_000u64;
        assert!(c.on_action("split-right", Via::Overlay, false, t0).is_none());
        assert!(c.on_action("split-right", Via::Key, false, t0).is_none());
        assert_eq!(c.key_uses("split-right"), 1);
    }

    #[test]
    fn excluded_ids() {
        let d = tmp("excl");
        let mut c = Coach::load(&d, true);
        let t0 = 1_700_000_000u64;
        for id in EXCLUDED {
            assert!(c.on_action(id, Via::Overlay, false, t0).is_none(), "id {}", id);
        }
    }

    #[test]
    fn tip_text_empty_and_unknown() {
        assert!(tip_text("", false).is_empty());
        assert!(tip_text("", true).is_empty());
        assert!(tip_text("no-such-action", false).is_empty());
        assert!(tip_text("no-such-action", true).is_empty());
        assert!(tip_text(" split-right", false).is_empty());
    }

    #[test]
    fn tip_text_mac_has_key() {
        let t = tip_text("split-right", true);
        assert!(t.contains("NEXT TIME"), "tip: {}", t);
        assert!(t.contains("SPLIT"), "tip: {}", t);
    }

    #[test]
    fn tip_text_non_ascii_ids() {
        let tamil = "\u{0ba4}\u{0bae}\u{0bbf}\u{0bb4}\u{0bcd}";
        let emoji = "\u{1f600}";
        let combining = "e\u{0301}";
        assert!(tip_text(tamil, false).is_empty());
        assert!(tip_text(emoji, false).is_empty());
        assert!(tip_text(combining, false).is_empty());
    }

    #[test]
    fn tip_text_very_long_id() {
        let long = "a".repeat(10_000);
        assert!(tip_text(&long, false).is_empty());
        assert!(tip_text(&long, true).is_empty());
    }

    #[test]
    fn missing_file_is_empty() {
        let d = tmp("missing");
        let c = Coach::load(&d, true);
        assert_eq!(c.key_uses("split-right"), 0);
        assert!(c.learned().is_empty());
        assert_eq!(c.dump(), "COACH enabled=true tips=0 learned=0 known=");
    }

    #[test]
    fn invalid_utf8_file_is_empty() {
        let d = tmp("utf8");
        let _ = std::fs::write(d.join("coach.json"), [0xffu8, 0xfe, 0x00]);
        let c = Coach::load(&d, true);
        assert_eq!(c.key_uses("split-right"), 0);
        assert!(c.learned().is_empty());
    }

    #[test]
    fn truncated_escape_json_is_empty() {
        let d = tmp("escape");
        let _ = std::fs::write(
            d.join("coach.json"),
            "{\"uses\":{\"split-right\":1},\"tips\":{\"split-right\":\"\\u12",
        );
        let c = Coach::load(&d, true);
        assert_eq!(c.key_uses("split-right"), 0);
        assert!(c.learned().is_empty());
    }

    #[test]
    fn wrong_top_level_json_is_empty() {
        for text in ["[]", "\"hello\"", "123", "null", "true"] {
            let d = tmp("top");
            let _ = std::fs::write(d.join("coach.json"), text);
            let c = Coach::load(&d, true);
            assert_eq!(c.key_uses("split-right"), 0, "text {}", text);
            assert!(c.learned().is_empty(), "text {}", text);
        }
    }

    #[test]
    fn wrong_section_types_are_ignored() {
        let d = tmp("sections");
        let text = "{\"uses\":[],\"tips\":\"x\",\"recent\":{}}";
        let _ = std::fs::write(d.join("coach.json"), text);
        let c = Coach::load(&d, true);
        assert_eq!(c.key_uses("split-right"), 0);
        assert!(c.learned().is_empty());
        assert_eq!(c.dump(), "COACH enabled=true tips=0 learned=0 known=");
    }

    #[test]
    fn wrong_value_types_in_uses_and_tips() {
        let d = tmp("types");
        let text = "{\"uses\":{\"split-right\":-1,\"split-down\":3.0,\"new-tab\":\"3\",\"next-tab\":null,\"find\":true},\"tips\":{\"split-right\":\"x\",\"split-down\":-1,\"new-tab\":3.5,\"next-tab\":null}}";
        let _ = std::fs::write(d.join("coach.json"), text);
        let mut c = Coach::load(&d, true);
        assert_eq!(c.key_uses("split-right"), 0);
        assert_eq!(c.key_uses("split-down"), 0);
        assert_eq!(c.key_uses("new-tab"), 0);
        assert_eq!(c.key_uses("next-tab"), 0);
        assert_eq!(c.key_uses("find"), 0);
        assert!(c.learned().is_empty());
        let t0 = 1_700_000_000u64;
        assert!(c.on_action("split-right", Via::Overlay, false, t0).is_some());
    }

    #[test]
    fn wrong_types_in_recent_are_ignored() {
        let d = tmp("recent-types");
        let text = "{\"recent\":[1,\"x\",null,2.5,-1,3,true,{}]}";
        let _ = std::fs::write(d.join("coach.json"), text);
        let mut c = Coach::load(&d, true);
        let t0 = 10u64;
        assert!(c.on_action("split-right", Via::Overlay, false, t0).is_some());
    }

    #[test]
    fn recent_trimmed_to_max_on_load() {
        let d = tmp("trim");
        let now = 1_700_000_000u64;
        let mut recent = vec![now, now, now];
        recent.extend(std::iter::repeat(0u64).take(10));
        let body = serde_json::json!({"recent": recent});
        let _ = std::fs::write(d.join("coach.json"), body.to_string());
        let mut c = Coach::load(&d, true);
        assert!(c.on_action("split-right", Via::Overlay, false, now).is_some());
    }

    #[test]
    fn uses_min_max_and_saturation() {
        let d = tmp("uses-range");
        let text = "{\"uses\":{\"split-right\":0,\"split-down\":4294967295,\"new-tab\":18446744073709551615}}";
        let _ = std::fs::write(d.join("coach.json"), text);
        let mut c = Coach::load(&d, true);
        assert_eq!(c.key_uses("split-right"), 0);
        assert_eq!(c.key_uses("split-down"), u32::MAX);
        assert_eq!(c.key_uses("new-tab"), u32::MAX);
        assert!(c.learned().contains(&"split-down".to_string()));
        assert!(c.learned().contains(&"new-tab".to_string()));
        assert!(!c.learned().contains(&"split-right".to_string()));
        let t0 = 1_700_000_000u64;
        assert!(c.on_action("split-down", Via::Key, false, t0).is_none());
        assert_eq!(c.key_uses("split-down"), u32::MAX);
    }

    #[test]
    fn learned_sorted_by_count_then_id() {
        let d = tmp("sort");
        let text = "{\"uses\":{\"split-right\":5,\"split-down\":5,\"new-tab\":3}}";
        let _ = std::fs::write(d.join("coach.json"), text);
        let c = Coach::load(&d, true);
        assert_eq!(
            c.learned(),
            vec![
                "split-down".to_string(),
                "split-right".to_string(),
                "new-tab".to_string()
            ]
        );
        assert_eq!(
            c.dump(),
            "COACH enabled=true tips=0 learned=3 known=split-down,split-right,new-tab"
        );
    }

    #[test]
    fn dump_disabled_with_learned() {
        let d = tmp("dump-off");
        let text = "{\"uses\":{\"split-right\":3}}";
        let _ = std::fs::write(d.join("coach.json"), text);
        let c = Coach::load(&d, false);
        assert_eq!(
            c.dump(),
            "COACH enabled=false tips=0 learned=1 known=split-right"
        );
    }

    #[test]
    fn overlay_empty_unknown_and_excluded_do_not_save() {
        let d = tmp("no-save");
        let mut c = Coach::load(&d, true);
        let t0 = 1_700_000_000u64;
        assert!(c.on_action("", Via::Overlay, false, t0).is_none());
        assert!(c.on_action("no-such-action", Via::Overlay, false, t0).is_none());
        assert!(c.on_action("shortcuts", Via::Overlay, false, t0).is_none());
        assert!(!d.join("coach.json").exists());
    }

    #[test]
    fn disabled_overlay_does_not_save() {
        let d = tmp("off-no-save");
        let mut c = Coach::load(&d, false);
        let t0 = 1_700_000_000u64;
        assert!(c.on_action("split-right", Via::Overlay, false, t0).is_none());
        assert!(!d.join("coach.json").exists());
    }

    #[test]
    fn disabled_key_saves_and_reloads() {
        let d = tmp("off-key-save");
        {
            let mut c = Coach::load(&d, false);
            let t0 = 1_700_000_000u64;
            assert!(c.on_action("split-right", Via::Key, false, t0).is_none());
        }
        let c = Coach::load(&d, false);
        assert_eq!(c.key_uses("split-right"), 1);
    }

    #[test]
    fn per_action_gap_boundary() {
        let d = tmp("gap-boundary");
        let mut c = Coach::load(&d, true);
        let t0 = 1_700_000_000u64;
        assert!(c.on_action("split-right", Via::Overlay, false, t0).is_some());
        assert!(c.on_action("split-right", Via::Overlay, false, t0 + 1199).is_none());
        assert!(c.on_action("split-right", Via::Overlay, false, t0 + 1200).is_some());
    }

    #[test]
    fn global_window_boundary() {
        let d = tmp("window-boundary");
        let mut c = Coach::load(&d, true);
        let t0 = 1_700_000_000u64;
        assert!(c.on_action("split-right", Via::Overlay, false, t0).is_some());
        assert!(c.on_action("split-down", Via::Click, false, t0 + 1).is_some());
        assert!(c.on_action("new-tab", Via::Typed, false, t0 + 2).is_some());
        assert!(c.on_action("next-tab", Via::Overlay, false, t0 + 599).is_none());
        assert!(c.on_action("next-tab", Via::Overlay, false, t0 + 600).is_some());
    }

    #[test]
    fn long_and_non_ascii_key_ids_count() {
        let d = tmp("long-key");
        let mut c = Coach::load(&d, true);
        let long = "a".repeat(10_000);
        let tamil = "\u{0ba4}\u{0bae}\u{0bbf}\u{0bb4}\u{0bcd}";
        let t0 = 1_700_000_000u64;
        assert!(c.on_action(&long, Via::Key, false, t0).is_none());
        assert!(c.on_action(tamil, Via::Key, false, t0 + 1).is_none());
        assert_eq!(c.key_uses(&long), 1);
        assert_eq!(c.key_uses(tamil), 1);
    }

    // review-fix: failed save must not panic and must not create state
    #[test]
    fn failed_save_does_not_panic() {
        let mut p = std::env::temp_dir();
        let n = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        p.push(format!("vaanam-coach-test-file-{}-{}", std::process::id(), n));
        let _ = std::fs::write(&p, b"not a directory");
        let mut c = Coach::load(&p, true);
        let t0 = 1_700_000_000u64;
        assert!(c.on_action("split-right", Via::Key, false, t0).is_none());
        assert_eq!(c.key_uses("split-right"), 1);
        assert!(!p.join("coach.json").exists());
        let _ = std::fs::remove_file(&p);
    }
}
