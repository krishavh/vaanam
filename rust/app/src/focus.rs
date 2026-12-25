//! Focus mode engine for ADHD: one goal, small steps, timers, parking lot.
//!
//! Rust port of `vaanam/focus.py`. Pure logic, no GTK. The window calls
//! `tick()` once per second and reacts to the returned events. Time comes
//! from injectable clock()/wall() functions. The JSON state file and the
//! parking-lot notes file use the same format as the Python version, so
//! the two apps can read each other's files.

use std::collections::{HashMap, HashSet};
use std::fs;
use std::io::Write;
use std::os::unix::fs::OpenOptionsExt;
use std::path::PathBuf;

use serde_json::{json, Value};

const BREAK_MESSAGES: [&str; 6] = [
    "Stand up and stretch.",
    "Drink some water.",
    "Look at something far away for 20 seconds.",
    "Roll your shoulders. Unclench your jaw.",
    "Walk to the door and back.",
    "Three slow breaths.",
];
const LONG_BREAK_MESSAGE: &str = "Long break. Leave the desk for ten minutes.";

const HYPER_STEP_MIN: f64 = 30.0;
const SLEEP_GAP_S: f64 = 600.0;
const MAX_STEPS: usize = 7;
const MAX_STEP_CHARS: usize = 120;
const MAX_NOTE_CHARS: usize = 300;
const MAX_CMD_CHARS: usize = 200;
const KEEP_DAYS: i64 = 60;

// ---------------------------------------------------------------------- config

pub trait FocusConfig {
    fn get_f64(&self, key: &str, default: f64) -> f64;
    fn get_i64(&self, key: &str, default: i64) -> i64;
    fn get_bool(&self, key: &str, default: bool) -> bool;
}

/// Config from a flat map with dotted keys (e.g. "focus.sprint_minutes").
/// Also the default when the app has no focus settings.
pub struct MapConfig(pub HashMap<String, Value>);

impl FocusConfig for MapConfig {
    fn get_f64(&self, key: &str, default: f64) -> f64 {
        let full = format!("focus.{}", key);
        match self.0.get(&full) {
            Some(Value::Number(n)) => n.as_f64().unwrap_or(default),
            Some(Value::String(s)) => s.parse().unwrap_or(default),
            _ => default,
        }
    }
    fn get_i64(&self, key: &str, default: i64) -> i64 {
        let full = format!("focus.{}", key);
        match self.0.get(&full) {
            Some(Value::Number(n)) => n.as_i64().unwrap_or(default),
            Some(Value::String(s)) => s.parse().unwrap_or(default),
            _ => default,
        }
    }
    fn get_bool(&self, key: &str, default: bool) -> bool {
        let full = format!("focus.{}", key);
        match self.0.get(&full) {
            Some(Value::Bool(b)) => *b,
            Some(Value::Number(n)) => n.as_i64().map(|v| v != 0).unwrap_or(default),
            _ => default,
        }
    }
}

// ---------------------------------------------------------------------- types

#[derive(Debug, Clone, PartialEq)]
pub struct Event {
    pub name: String,
    pub data: Value,
}

#[derive(Debug, Clone, Default)]
pub struct Snapshot {
    pub state: String,
    #[allow(dead_code)]
    pub reason: String,
    pub remaining_s: i64,
    #[allow(dead_code)]
    pub total_s: i64,
    pub progress: f64,
    pub goal: String,
    pub step: String,
    pub step_index: usize,
    pub step_total: usize,
    pub sprints_today: i64,
    #[allow(dead_code)]
    pub minutes_today: i64,
    #[allow(dead_code)]
    pub streak_days: i64,
    #[allow(dead_code)]
    pub skipped_in_row: i64,
    pub long_break: bool,
    pub message: String,
    #[allow(dead_code)]
    pub sprint_no: i64,
}

/// One item of the parking lot. Python returns a dict {"when": float, "text": str}.
#[cfg(test)]
#[derive(Debug, Clone)]
pub struct ParkingItem {
    pub when: f64,
    pub text: String,
}

#[derive(Debug, Clone)]
struct Step {
    text: String,
    done: bool,
}

#[derive(Debug, Clone, Default)]
struct DayRec {
    sprints: i64,
    minutes: i64,
    real_breaks: i64,
    skipped_breaks: i64,
}

// ---------------------------------------------------------------------- helpers

fn clamp_scale(value: f64) -> f64 {
    if !value.is_finite() {
        return 1.0;
    }
    if value < 0.01 {
        return 0.01;
    }
    if value > 10000.0 {
        return 10000.0;
    }
    value
}

/// Local date "YYYY-MM-DD" from unix seconds, via libc::localtime_r.
fn local_date_from_unix(secs: f64) -> String {
    let t = secs as libc::time_t;
    let mut tm: libc::tm = unsafe { std::mem::zeroed() };
    // SAFETY: localtime_r writes into tm and returns a pointer to it (or null).
    let res = unsafe { libc::localtime_r(&t, &mut tm) };
    if res.is_null() {
        return "1970-01-01".to_string();
    }
    format!(
        "{:04}-{:02}-{:02}",
        tm.tm_year + 1900,
        tm.tm_mon + 1,
        tm.tm_mday
    )
}

/// Local time "YYYY-MM-DD HH:MM" from unix seconds.
fn local_stamp_from_unix(secs: f64) -> String {
    let t = secs as libc::time_t;
    let mut tm: libc::tm = unsafe { std::mem::zeroed() };
    // SAFETY: localtime_r writes into tm and returns a pointer to it (or null).
    let res = unsafe { libc::localtime_r(&t, &mut tm) };
    if res.is_null() {
        return "1970-01-01 00:00".to_string();
    }
    format!(
        "{:04}-{:02}-{:02} {:02}:{:02}",
        tm.tm_year + 1900,
        tm.tm_mon + 1,
        tm.tm_mday,
        tm.tm_hour,
        tm.tm_min
    )
}

/// Parse "YYYY-MM-DD" to a libc::tm at noon local time.
fn parse_date(date_str: &str) -> Option<libc::tm> {
    let parts: Vec<&str> = date_str.split('-').collect();
    if parts.len() != 3 {
        return None;
    }
    let y: i32 = parts[0].parse().ok()?;
    let m: i32 = parts[1].parse().ok()?;
    let d: i32 = parts[2].parse().ok()?;
    let mut tm: libc::tm = unsafe { std::mem::zeroed() };
    tm.tm_year = y - 1900;
    tm.tm_mon = m - 1;
    tm.tm_mday = d;
    tm.tm_hour = 12;
    tm.tm_isdst = -1;
    Some(tm)
}

/// Date string minus `days` days.
fn date_minus_days(date_str: &str, days: i64) -> Option<String> {
    let mut tm = parse_date(date_str)?;
    // SAFETY: mktime normalizes the tm struct in place.
    let t = unsafe { libc::mktime(&mut tm) };
    if t == -1 {
        return None;
    }
    let t2 = t - days * 86400;
    let mut tm2: libc::tm = unsafe { std::mem::zeroed() };
    // SAFETY: localtime_r writes into tm2 and returns a pointer to it (or null).
    let res = unsafe { libc::localtime_r(&t2, &mut tm2) };
    if res.is_null() {
        return None;
    }
    Some(format!(
        "{:04}-{:02}-{:02}",
        tm2.tm_year + 1900,
        tm2.tm_mon + 1,
        tm2.tm_mday
    ))
}

/// Parse "YYYY-MM-DD HH:MM" to unix seconds (local time).
#[cfg(test)]
fn parse_stamp(s: &str) -> Option<f64> {
    let parts: Vec<&str> = s.split_whitespace().collect();
    if parts.len() != 2 {
        return None;
    }
    let dparts: Vec<&str> = parts[0].split('-').collect();
    let tparts: Vec<&str> = parts[1].split(':').collect();
    if dparts.len() != 3 || tparts.len() != 2 {
        return None;
    }
    let y: i32 = dparts[0].parse().ok()?;
    let mo: i32 = dparts[1].parse().ok()?;
    let d: i32 = dparts[2].parse().ok()?;
    let h: i32 = tparts[0].parse().ok()?;
    let mi: i32 = tparts[1].parse().ok()?;
    let mut tm: libc::tm = unsafe { std::mem::zeroed() };
    tm.tm_year = y - 1900;
    tm.tm_mon = mo - 1;
    tm.tm_mday = d;
    tm.tm_hour = h;
    tm.tm_min = mi;
    tm.tm_sec = 0;
    tm.tm_isdst = -1;
    // SAFETY: mktime normalizes the tm struct in place.
    let t = unsafe { libc::mktime(&mut tm) };
    if t == -1 {
        return None;
    }
    Some(t as f64)
}

// ---------------------------------------------------------------------- session

pub struct FocusSession {
    config: Box<dyn FocusConfig>,
    clock: Box<dyn Fn() -> f64>,
    wall: Box<dyn Fn() -> f64>,
    data_dir: PathBuf,
    state_path: PathBuf,
    parking_path: PathBuf,

    state: String,
    reason: String,
    goal: String,
    steps: Vec<Step>,
    remaining_s: f64,
    total_s: f64,
    sprint_no: i64,
    sprint_len_min: f64,
    long_break: bool,
    message: String,
    events: Vec<Event>,

    halfway_fired: bool,
    ending_fired: bool,
    break_ending_fired: bool,
    break_input_secs: HashSet<i64>,
    break_start_clock: f64,

    since_real_break_s: f64,
    hyper_count: i64,
    skipped_in_row: i64,

    last_input_t: f64,
    focused: bool,
    away_since: f64,

    last_command: String,
    last_cwd: String,
    last_command_wall: f64,

    days: HashMap<String, DayRec>,
    day: String,
    sprints_today: i64,
    minutes_today: i64,
    real_breaks_today: i64,
    skipped_breaks_today: i64,

    last_tick: f64,
    last_save: f64,
    dirty: bool,
    last_break_msg: String,
}

impl FocusSession {
    pub fn new(
        config: Box<dyn FocusConfig>,
        clock: Box<dyn Fn() -> f64>,
        wall: Box<dyn Fn() -> f64>,
        data_dir: PathBuf,
    ) -> FocusSession {
        let state_path = data_dir.join("focus.json");
        let parking_path = data_dir.join("parking-lot.md");
        let now = clock();
        let mut s = FocusSession {
            config,
            clock,
            wall,
            data_dir,
            state_path,
            parking_path,
            state: "off".to_string(),
            reason: String::new(),
            goal: String::new(),
            steps: Vec::new(),
            remaining_s: 0.0,
            total_s: 0.0,
            sprint_no: 0,
            sprint_len_min: 0.0,
            long_break: false,
            message: String::new(),
            events: Vec::new(),
            halfway_fired: false,
            ending_fired: false,
            break_ending_fired: false,
            break_input_secs: HashSet::new(),
            break_start_clock: 0.0,
            since_real_break_s: 0.0,
            hyper_count: 0,
            skipped_in_row: 0,
            last_input_t: now,
            focused: true,
            away_since: 0.0,
            last_command: String::new(),
            last_cwd: String::new(),
            last_command_wall: 0.0,
            days: HashMap::new(),
            day: String::new(),
            sprints_today: 0,
            minutes_today: 0,
            real_breaks_today: 0,
            skipped_breaks_today: 0,
            last_tick: now,
            last_save: now,
            dirty: false,
            last_break_msg: String::new(),
        };
        s.day = s.today();
        s.load();
        s
    }

    // ------------------------------------------------------------------ config

    fn cfg_f64(&self, key: &str, default: f64) -> f64 {
        self.config.get_f64(key, default)
    }
    fn cfg_i64(&self, key: &str, default: i64) -> i64 {
        self.config.get_i64(key, default)
    }
    fn cfg_bool(&self, key: &str, default: bool) -> bool {
        self.config.get_bool(key, default)
    }

    fn scale(&self) -> f64 {
        clamp_scale(self.cfg_f64("time_scale", 1.0))
    }
    fn sprint_minutes(&self) -> f64 {
        self.cfg_f64("sprint_minutes", 15.0).max(0.01)
    }
    fn break_minutes(&self) -> f64 {
        self.cfg_f64("break_minutes", 2.0).max(0.01)
    }
    fn long_break_minutes(&self) -> f64 {
        self.cfg_f64("long_break_minutes", 10.0).max(0.01)
    }
    fn sprints_per_set(&self) -> i64 {
        self.cfg_i64("sprints_per_set", 4).max(1)
    }
    fn auto_break(&self) -> bool {
        self.cfg_bool("auto_break", true)
    }
    fn auto_next(&self) -> bool {
        self.cfg_bool("auto_next", true)
    }
    fn away_minutes(&self) -> f64 {
        self.cfg_f64("away_minutes", 5.0).max(0.01)
    }
    fn hyperfocus_minutes(&self) -> f64 {
        self.cfg_f64("hyperfocus_minutes", 90.0).max(1.0)
    }

    // ------------------------------------------------------------------ helpers

    fn today(&self) -> String {
        local_date_from_unix((self.wall)())
    }

    fn emit(&mut self, name: &str, data: Value) {
        self.events.push(Event {
            name: name.to_string(),
            data,
        });
    }

    fn drain(&mut self) -> Vec<Event> {
        std::mem::take(&mut self.events)
    }

    fn roll_day(&mut self) {
        let today = self.today();
        if today == self.day {
            return;
        }
        self.day = today.clone();
        let rec = self.days.get(&today).cloned().unwrap_or_default();
        self.sprints_today = rec.sprints;
        self.minutes_today = rec.minutes;
        self.real_breaks_today = rec.real_breaks;
        self.skipped_breaks_today = rec.skipped_breaks;
        if self.state == "off" {
            self.sprint_no = 0;
        }
        self.prune_days();
        self.dirty = true;
    }

    fn prune_days(&mut self) {
        let cutoff = match date_minus_days(&self.day, KEEP_DAYS) {
            Some(c) => c,
            None => return,
        };
        self.days.retain(|k, _| k.as_str() >= cutoff.as_str());
    }

    fn sync_day(&mut self) {
        let day = self.day.clone();
        let rec = self.days.entry(day).or_default();
        rec.sprints = self.sprints_today;
        rec.minutes = self.minutes_today;
        rec.real_breaks = self.real_breaks_today;
        rec.skipped_breaks = self.skipped_breaks_today;
    }

    fn streak_days(&self) -> i64 {
        let today = self.today();
        let mut d = today.clone();
        let today_sprints = self
            .days
            .get(&d)
            .map(|r| r.sprints)
            .unwrap_or(0);
        if today_sprints < 1 {
            d = match date_minus_days(&d, 1) {
                Some(x) => x,
                None => return 0,
            };
        }
        let mut n = 0;
        loop {
            let rec = self.days.get(&d);
            match rec {
                Some(r) if r.sprints >= 1 => {
                    n += 1;
                    d = match date_minus_days(&d, 1) {
                        Some(x) => x,
                        None => break,
                    };
                    if n > KEEP_DAYS + 2 {
                        break;
                    }
                }
                _ => break,
            }
        }
        n
    }

    fn pick_break_message(&mut self, long_break: bool) -> String {
        if long_break {
            return LONG_BREAK_MESSAGE.to_string();
        }
        let last = self.last_break_msg.clone();
        let pos = BREAK_MESSAGES.iter().position(|m| *m == last);
        let start = match pos {
            Some(p) => (p + 1) % BREAK_MESSAGES.len(),
            None => 0,
        };
        let mut idx = start;
        if BREAK_MESSAGES[idx] == last {
            idx = (idx + 1) % BREAK_MESSAGES.len();
        }
        let msg = BREAK_MESSAGES[idx].to_string();
        self.last_break_msg = msg.clone();
        msg
    }

    // ------------------------------------------------------------------ state transitions

    fn begin_sprint(&mut self, minutes: Option<f64>) {
        let scale = self.scale();
        let mins = match minutes {
            None => self.sprint_minutes(),
            Some(m) => m.max(0.01),
        };
        self.sprint_len_min = mins;
        self.sprint_no = self.sprints_today + 1;
        self.total_s = mins * 60.0 / scale;
        self.remaining_s = self.total_s;
        self.state = "sprint".to_string();
        self.reason = String::new();
        self.halfway_fired = false;
        self.ending_fired = false;
        self.long_break = false;
        self.message = String::new();
        self.away_since = 0.0;
        let now = (self.clock)();
        self.last_input_t = now;
        self.last_tick = now;
        self.dirty = true;
        let data = json!({"number": self.sprint_no, "goal": self.goal});
        self.emit("sprint-start", data);
    }

    fn begin_break(&mut self, minutes: Option<f64>) {
        let scale = self.scale();
        let per_set = self.sprints_per_set();
        let long_break = minutes.is_none()
            && self.sprints_today > 0
            && (self.sprints_today % per_set) == 0;
        let (mins, long_break) = match minutes {
            None => {
                let m = if long_break {
                    self.long_break_minutes()
                } else {
                    self.break_minutes()
                };
                (m, long_break)
            }
            Some(m) => (m.max(0.01), false),
        };
        self.long_break = long_break;
        self.total_s = mins * 60.0 / scale;
        self.remaining_s = self.total_s;
        self.state = "break".to_string();
        self.reason = String::new();
        self.break_ending_fired = false;
        self.break_input_secs.clear();
        self.break_start_clock = (self.clock)();
        self.message = self.pick_break_message(long_break);
        self.last_tick = (self.clock)();
        self.dirty = true;
        let data = json!({
            "minutes": mins,
            "long": self.long_break,
            "message": self.message,
        });
        self.emit("break-start", data);
    }

    fn finish_sprint(&mut self) {
        let mins = if self.sprint_len_min > 0.0 {
            self.sprint_len_min
        } else {
            self.sprint_minutes()
        };
        self.sprints_today += 1;
        self.minutes_today += (mins.round()) as i64;
        self.sync_day();
        self.dirty = true;
        let data = json!({
            "number": self.sprints_today,
            "minutes": (mins.round()) as i64,
        });
        self.emit("sprint-done", data);
        if self.auto_break() {
            self.begin_break(None);
        } else {
            self.state = "paused".to_string();
            self.reason = "user".to_string();
            self.remaining_s = 0.0;
            self.total_s = 0.0;
            self.dirty = true;
        }
    }

    fn finish_break(&mut self) {
        let skipped = (self.break_input_secs.len() as f64) > (self.total_s / 3.0);
        if skipped {
            self.skipped_breaks_today += 1;
            self.skipped_in_row += 1;
        } else {
            self.real_breaks_today += 1;
            self.skipped_in_row = 0;
            self.since_real_break_s = 0.0;
            self.hyper_count = 0;
        }
        self.sync_day();
        self.dirty = true;
        self.emit("break-done", json!({"skipped": skipped}));
        self.message = String::new();
        self.long_break = false;
        if self.auto_next() {
            self.begin_sprint(None);
        } else {
            self.state = "paused".to_string();
            self.reason = "user".to_string();
            let scale = self.scale();
            self.total_s = self.sprint_minutes() * 60.0 / scale;
            self.remaining_s = self.total_s;
            self.sprint_no = self.sprints_today + 1;
            self.dirty = true;
        }
    }

    // ------------------------------------------------------------------ public API

    pub fn state(&self) -> &str {
        &self.state
    }

    #[cfg(test)]
    pub fn goal(&self) -> String {
        self.goal.clone()
    }

    pub fn start(&mut self, goal: Option<&str>, minutes: Option<f64>) {
        self.roll_day();
        if let Some(g) = goal {
            let text = g.trim().to_string();
            // Steps belong to a goal that was already set. When no goal was
            // set yet, steps prepared before start() are kept for the new one.
            if !self.goal.is_empty() && !text.is_empty() && text != self.goal {
                self.steps.clear();
            }
            self.goal = text;
        }
        self.begin_sprint(minutes);
    }

    pub fn stop(&mut self) {
        self.state = "off".to_string();
        self.reason = String::new();
        self.remaining_s = 0.0;
        self.total_s = 0.0;
        self.sprint_no = 0;
        self.message = String::new();
        self.long_break = false;
        self.away_since = 0.0;
        self.dirty = true;
        self.save();
    }

    pub fn pause(&mut self, reason: &str) {
        if self.state != "sprint" {
            return;
        }
        self.state = "paused".to_string();
        self.reason = reason.to_string();
        if self.reason == "away" {
            self.away_since = (self.clock)();
        }
        self.dirty = true;
    }

    pub fn resume(&mut self) {
        if self.state != "paused" {
            return;
        }
        self.reason = String::new();
        self.away_since = 0.0;
        if self.remaining_s <= 0.0 {
            self.begin_sprint(None);
        } else {
            self.state = "sprint".to_string();
            let now = (self.clock)();
            self.last_tick = now;
            self.last_input_t = now;
        }
        self.dirty = true;
    }

    pub fn take_break(&mut self, minutes: Option<f64>) {
        if self.state != "sprint" && self.state != "paused" {
            return;
        }
        if self.state == "sprint" && self.total_s > 0.0 {
            let passed = (self.total_s - self.remaining_s) / self.total_s;
            if passed >= 0.6 {
                let mins = if self.sprint_len_min > 0.0 {
                    self.sprint_len_min
                } else {
                    self.sprint_minutes()
                };
                self.sprints_today += 1;
                self.minutes_today += (mins.round()) as i64;
                self.sync_day();
                let data = json!({
                    "number": self.sprints_today,
                    "minutes": (mins.round()) as i64,
                });
                self.emit("sprint-done", data);
            }
        }
        self.begin_break(minutes);
    }

    pub fn skip_break(&mut self) {
        if self.state != "break" {
            return;
        }
        self.skipped_breaks_today += 1;
        self.skipped_in_row += 1;
        self.sync_day();
        self.dirty = true;
        self.emit("break-done", json!({"skipped": true}));
        self.message = String::new();
        self.long_break = false;
        self.begin_sprint(None);
    }

    pub fn extend(&mut self, minutes: f64) {
        if self.state != "sprint" && self.state != "break" {
            return;
        }
        let scale = self.scale();
        let add = minutes.max(0.0) * 60.0 / scale;
        self.remaining_s += add;
        self.total_s += add;
        self.dirty = true;
    }

    #[cfg(test)]
    pub fn set_goal(&mut self, text: &str) {
        self.goal = text.trim().to_string();
        self.dirty = true;
    }

    #[cfg(test)]
    pub fn set_steps(&mut self, steps: &[String]) {
        let mut out = Vec::new();
        for item in steps {
            if out.len() >= MAX_STEPS {
                break;
            }
            let text: String = item
                .trim()
                .replace('\n', " ")
                .chars()
                .take(MAX_STEP_CHARS)
                .collect();
            if !text.is_empty() {
                out.push(Step {
                    text,
                    done: false,
                });
            }
        }
        self.steps = out;
        self.dirty = true;
    }

    #[cfg(test)]
    pub fn steps(&self) -> Vec<(String, bool)> {
        self.steps
            .iter()
            .map(|s| (s.text.clone(), s.done))
            .collect()
    }

    pub fn check_next(&mut self) -> Option<String> {
        for s in self.steps.iter_mut() {
            if !s.done {
                s.done = true;
                self.dirty = true;
                return Some(s.text.clone());
            }
        }
        None
    }

    /// Python returns (index, total, text) or None.
    pub fn current_step(&self) -> Option<(usize, usize, String)> {
        let total = self.steps.len();
        for (i, s) in self.steps.iter().enumerate() {
            if !s.done {
                return Some((i + 1, total, s.text.clone()));
            }
        }
        None
    }

    pub fn jot(&mut self, text: &str) -> String {
        let clean: String = text
            .replace('\r', " ")
            .replace('\n', " ")
            .trim()
            .chars()
            .take(MAX_NOTE_CHARS)
            .collect();
        if clean.is_empty() {
            return String::new();
        }
        let _ = fs::create_dir_all(&self.data_dir);
        let stamp = local_stamp_from_unix((self.wall)());
        let line = format!("- {}  {}\n", stamp, clean);
        let res = fs::OpenOptions::new()
            .create(true)
            .append(true)
            .mode(0o600)
            .open(&self.parking_path)
            .and_then(|mut f| f.write_all(line.as_bytes()));
        if res.is_err() {
            return String::new();
        }
        let _ = fs::set_permissions(
            &self.parking_path,
            std::os::unix::fs::PermissionsExt::from_mode(0o600),
        );
        self.parking_path.to_string_lossy().to_string()
    }

    /// Python returns a list of {"when": float, "text": str} dicts, newest first.
    #[cfg(test)]
    pub fn parking(&self, n: usize) -> Vec<ParkingItem> {
        if n == 0 {
            return Vec::new();
        }
        let content = match fs::read_to_string(&self.parking_path) {
            Ok(c) => c,
            Err(_) => return Vec::new(),
        };
        let mut out = Vec::new();
        for line in content.lines().rev() {
            if !line.starts_with("- ") {
                continue;
            }
            let body = &line[2..];
            let mut parts = body.splitn(2, "  ");
            let when_s = match parts.next() {
                Some(s) => s,
                None => continue,
            };
            let text = match parts.next() {
                Some(s) => s,
                None => continue,
            };
            let when = parse_stamp(when_s.trim()).unwrap_or(0.0);
            out.push(ParkingItem {
                when,
                text: text.to_string(),
            });
            if out.len() >= n {
                break;
            }
        }
        out
    }

    pub fn note_input(&mut self) {
        let now = (self.clock)();
        self.last_input_t = now;
        if self.state == "break" {
            let secs = (now - self.break_start_clock) as i64;
            self.break_input_secs.insert(secs.max(0));
        } else if self.state == "paused" && self.reason == "away" {
            self.resume();
            let w = self.where_was_i();
            self.emit("welcome-back", w);
        }
    }

    pub fn note_command(&mut self, line: &str, cwd: Option<&str>) {
        if line.is_empty() || line.starts_with(' ') || crate::history::is_secret_line(line) {
            return;
        }
        self.last_command = line.chars().take(MAX_CMD_CHARS).collect();
        self.last_cwd = cwd.unwrap_or("").to_string();
        self.last_command_wall = (self.wall)();
        self.dirty = true;
    }

    pub fn note_window(&mut self, focused: bool) {
        self.focused = focused;
        if self.focused {
            self.last_input_t = (self.clock)();
            if self.state == "paused" && self.reason == "away" {
                self.resume();
                let w = self.where_was_i();
                self.emit("welcome-back", w);
            }
        }
    }

    pub fn where_was_i(&self) -> Value {
        let now = (self.clock)();
        let step = self.current_step();
        let ago = if self.last_command_wall > 0.0 {
            ((self.wall)() - self.last_command_wall).max(0.0) as i64
        } else {
            0
        };
        let away = if self.state == "paused"
            && self.reason == "away"
            && self.away_since > 0.0
        {
            (now - self.away_since).max(0.0) as i64
        } else {
            0
        };
        json!({
            "goal": self.goal,
            "step": step.as_ref().map(|s| s.2.clone()).unwrap_or_default(),
            "last_command": self.last_command,
            "cwd": self.last_cwd,
            "ago_s": ago,
            "sprint_no": self.sprint_no,
            "away_s": away,
        })
    }

    pub fn tick(&mut self) -> Vec<Event> {
        self.roll_day();
        let now = (self.clock)();
        let mut dt = now - self.last_tick;
        if dt < 0.0 {
            dt = 0.0;
        }
        self.last_tick = now;

        if (self.state == "sprint" || self.state == "break") && dt > SLEEP_GAP_S {
            self.state = "paused".to_string();
            self.reason = "away".to_string();
            self.away_since = now;
            self.dirty = true;
            self.emit("away", json!({}));
            self.maybe_save(now);
            return self.drain();
        }

        if self.state == "sprint" {
            self.tick_sprint(now, dt);
        } else if self.state == "break" {
            self.tick_break(dt);
        }

        self.maybe_save(now);
        self.drain()
    }

    fn tick_sprint(&mut self, now: f64, dt: f64) {
        let scale = self.scale();
        self.since_real_break_s += dt;
        self.remaining_s -= dt;

        let hyper_min = self.hyperfocus_minutes();
        let work_min = self.since_real_break_s * scale / 60.0;
        if work_min >= hyper_min {
            let step = ((work_min - hyper_min) / HYPER_STEP_MIN).floor() as i64;
            if step >= self.hyper_count {
                let mins = (hyper_min + HYPER_STEP_MIN * step as f64).round() as i64;
                self.emit("hyperfocus", json!({"minutes": mins}));
                self.hyper_count = step + 1;
            }
        }

        if !self.focused {
            let away_s = self.away_minutes() * 60.0 / scale;
            if (now - self.last_input_t) >= away_s {
                self.state = "paused".to_string();
                self.reason = "away".to_string();
                self.away_since = now;
                self.dirty = true;
                self.emit("away", json!({}));
                return;
            }
        }

        if !self.halfway_fired && self.total_s > 0.0 && self.remaining_s <= self.total_s / 2.0 {
            self.halfway_fired = true;
            self.emit("halfway", json!({}));
        }

        if !self.ending_fired
            && self.sprint_minutes() >= 3.0
            && self.remaining_s <= 60.0 / scale
        {
            self.ending_fired = true;
            self.emit("sprint-ending", json!({"seconds": 60}));
        }

        if self.remaining_s <= 0.0 {
            self.remaining_s = 0.0;
            self.finish_sprint();
        }
    }

    fn tick_break(&mut self, dt: f64) {
        let scale = self.scale();
        self.remaining_s -= dt;
        if !self.break_ending_fired
            && self.total_s > 15.0 / scale
            && self.remaining_s <= 15.0 / scale
        {
            self.break_ending_fired = true;
            self.emit("break-ending", json!({"seconds": 15}));
        }
        if self.remaining_s <= 0.0 {
            self.remaining_s = 0.0;
            self.finish_break();
        }
    }

    pub fn snapshot(&self) -> Snapshot {
        let step = self.current_step();
        let mut progress = 0.0;
        if (self.state == "sprint" || self.state == "break") && self.total_s > 0.0 {
            progress = 1.0 - (self.remaining_s / self.total_s);
            if progress < 0.0 {
                progress = 0.0;
            }
            if progress > 1.0 {
                progress = 1.0;
            }
        }
        Snapshot {
            state: self.state.clone(),
            reason: self.reason.clone(),
            remaining_s: self.remaining_s.round().max(0.0) as i64,
            total_s: self.total_s.round().max(0.0) as i64,
            progress,
            goal: self.goal.clone(),
            step: step.as_ref().map(|s| s.2.clone()).unwrap_or_default(),
            step_index: step.as_ref().map(|s| s.0).unwrap_or(0),
            step_total: self.steps.len(),
            sprints_today: self.sprints_today,
            minutes_today: self.minutes_today,
            streak_days: self.streak_days(),
            skipped_in_row: self.skipped_in_row,
            long_break: self.long_break,
            message: if self.state == "break" {
                self.message.clone()
            } else {
                String::new()
            },
            sprint_no: self.sprint_no,
        }
    }

    // ------------------------------------------------------------------ persistence

    fn maybe_save(&mut self, now: f64) {
        if self.dirty && (now - self.last_save) >= 30.0 {
            self.save();
        }
    }

    pub fn save(&mut self) {
        self.sync_day();
        let steps_json: Vec<Value> = self
            .steps
            .iter()
            .map(|s| json!({"text": s.text, "done": s.done}))
            .collect();
        let mut days_json = serde_json::Map::new();
        for (k, v) in &self.days {
            days_json.insert(
                k.clone(),
                json!({
                    "sprints": v.sprints,
                    "minutes": v.minutes,
                    "real_breaks": v.real_breaks,
                    "skipped_breaks": v.skipped_breaks,
                }),
            );
        }
        let payload = json!({
            "goal": self.goal,
            "steps": steps_json,
            "days": days_json,
            "last_command": self.last_command,
            "last_cwd": self.last_cwd,
            "last_command_wall": self.last_command_wall,
            "skipped_in_row": self.skipped_in_row,
            "since_real_break_s": self.since_real_break_s,
            "hyper_count": self.hyper_count,
            "last_break_msg": self.last_break_msg,
        });
        let _ = fs::create_dir_all(&self.data_dir);
        let tmp = self.data_dir.join(format!(".focus-{}.tmp", std::process::id()));
        let text = match serde_json::to_string_pretty(&payload) {
            Ok(t) => t + "\n",
            Err(_) => return,
        };
        let write_res = fs::OpenOptions::new()
            .create(true)
            .write(true)
            .truncate(true)
            .mode(0o600)
            .open(&tmp)
            .and_then(|mut f| f.write_all(text.as_bytes()));
        if write_res.is_err() {
            let _ = fs::remove_file(&tmp);
            return;
        }
        if fs::rename(&tmp, &self.state_path).is_err() {
            let _ = fs::remove_file(&tmp);
            return;
        }
        let _ = fs::set_permissions(
            &self.state_path,
            std::os::unix::fs::PermissionsExt::from_mode(0o600),
        );
        self.dirty = false;
        self.last_save = (self.clock)();
    }

    fn load(&mut self) {
        let text = match fs::read_to_string(&self.state_path) {
            Ok(t) => t,
            Err(_) => return,
        };
        let data: Value = match serde_json::from_str(&text) {
            Ok(v) => v,
            Err(_) => return,
        };
        let obj = match data.as_object() {
            Some(o) => o,
            None => return,
        };
        if let Some(Value::String(g)) = obj.get("goal") {
            self.goal = g.clone();
        }
        if let Some(Value::Array(steps)) = obj.get("steps") {
            let mut out = Vec::new();
            for item in steps {
                if out.len() >= MAX_STEPS {
                    break;
                }
                if let Some(o) = item.as_object() {
                    if let Some(Value::String(t)) = o.get("text") {
                        let text: String = t.chars().take(MAX_STEP_CHARS).collect();
                        let done = o
                            .get("done")
                            .and_then(|v| v.as_bool())
                            .unwrap_or(false);
                        out.push(Step { text, done });
                    }
                }
            }
            self.steps = out;
        }
        if let Some(Value::Object(days)) = obj.get("days") {
            for (day, rec) in days {
                if let Some(r) = rec.as_object() {
                    let sprints = r.get("sprints").and_then(|v| v.as_i64()).unwrap_or(0);
                    let minutes = r.get("minutes").and_then(|v| v.as_i64()).unwrap_or(0);
                    let real_breaks = r
                        .get("real_breaks")
                        .and_then(|v| v.as_i64())
                        .unwrap_or(0);
                    let skipped_breaks = r
                        .get("skipped_breaks")
                        .and_then(|v| v.as_i64())
                        .unwrap_or(0);
                    self.days.insert(
                        day.clone(),
                        DayRec {
                            sprints,
                            minutes,
                            real_breaks,
                            skipped_breaks,
                        },
                    );
                }
            }
        }
        if let Some(Value::String(c)) = obj.get("last_command") {
            self.last_command = c.chars().take(MAX_CMD_CHARS).collect();
        }
        if let Some(Value::String(c)) = obj.get("last_cwd") {
            self.last_cwd = c.clone();
        }
        self.last_command_wall = obj
            .get("last_command_wall")
            .and_then(|v| v.as_f64())
            .unwrap_or(0.0);
        self.skipped_in_row = obj
            .get("skipped_in_row")
            .and_then(|v| v.as_i64())
            .unwrap_or(0);
        self.since_real_break_s = obj
            .get("since_real_break_s")
            .and_then(|v| v.as_f64())
            .unwrap_or(0.0);
        self.hyper_count = obj
            .get("hyper_count")
            .and_then(|v| v.as_i64())
            .unwrap_or(0);
        if let Some(Value::String(m)) = obj.get("last_break_msg") {
            self.last_break_msg = m.clone();
        }
        self.roll_day();
        self.prune_days();
        let rec = self.days.get(&self.day).cloned().unwrap_or_default();
        self.sprints_today = rec.sprints;
        self.minutes_today = rec.minutes;
        self.real_breaks_today = rec.real_breaks;
        self.skipped_breaks_today = rec.skipped_breaks;
    }
}

// ---------------------------------------------------------------------- tests

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::Cell;
    use std::rc::Rc;
    use std::sync::atomic::{AtomicU64, Ordering};

    static COUNTER: AtomicU64 = AtomicU64::new(0);

    fn tmpdir() -> PathBuf {
        let n = COUNTER.fetch_add(1, Ordering::SeqCst);
        let p = std::env::temp_dir().join(format!(
            "vaanam-focus-unit-{}-{}",
            std::process::id(),
            n
        ));
        let _ = fs::create_dir_all(&p);
        p
    }

    fn mk(scale: f64, over: &[(&str, Value)]) -> Box<dyn FocusConfig> {
        let mut map: HashMap<String, Value> = HashMap::new();
        map.insert("focus.sprint_minutes".into(), json!(15));
        map.insert("focus.break_minutes".into(), json!(2));
        map.insert("focus.long_break_minutes".into(), json!(10));
        map.insert("focus.sprints_per_set".into(), json!(4));
        map.insert("focus.auto_break".into(), json!(true));
        map.insert("focus.auto_next".into(), json!(true));
        map.insert("focus.away_minutes".into(), json!(5));
        map.insert("focus.hyperfocus_minutes".into(), json!(90));
        map.insert("focus.time_scale".into(), json!(scale));
        for (k, v) in over {
            map.insert(format!("focus.{}", k), v.clone());
        }
        Box::new(MapConfig(map))
    }

    struct Clocks {
        now: Rc<Cell<f64>>,
        wall: Rc<Cell<f64>>,
    }

    impl Clocks {
        fn new() -> Clocks {
            Clocks {
                now: Rc::new(Cell::new(1000.0)),
                wall: Rc::new(Cell::new(1766000000.0)),
            }
        }
        fn session(&self, cfg: Box<dyn FocusConfig>, dir: PathBuf) -> FocusSession {
            let n = self.now.clone();
            let w = self.wall.clone();
            FocusSession::new(
                cfg,
                Box::new(move || n.get()),
                Box::new(move || w.get()),
                dir,
            )
        }
        fn step(&self, s: &mut FocusSession, secs: f64) -> Vec<Event> {
            self.now.set(self.now.get() + secs);
            self.wall.set(self.wall.get() + secs);
            s.tick()
        }
    }

    #[test]
    fn focus_start_and_goal() {
        let c = Clocks::new();
        let mut s = c.session(mk(1.0, &[]), tmpdir());
        s.start(Some("write the report"), None);
        assert_eq!(s.state(), "sprint");
        assert_eq!(s.goal(), "write the report");
    }

    #[test]
    fn focus_first_sprint_events() {
        let c = Clocks::new();
        let mut s = c.session(mk(1.0, &[]), tmpdir());
        s.start(Some("write the report"), None);
        let mut evs = Vec::new();
        for _ in 0..2000 {
            evs.extend(c.step(&mut s, 1.0));
            if s.state() == "break" {
                break;
            }
        }
        let names: Vec<String> = evs.iter().map(|e| e.name.clone()).collect();
        let half: Vec<&Event> = evs.iter().filter(|e| e.name == "halfway").collect();
        assert_eq!(half.len(), 1);
        let ending: Vec<&Event> = evs.iter().filter(|e| e.name == "sprint-ending").collect();
        assert_eq!(ending.len(), 1);
        assert!(names.contains(&"sprint-done".to_string()));
        assert!(names.contains(&"break-start".to_string()));
        assert_eq!(s.state(), "break");
        let i_done = names.iter().position(|n| n == "sprint-done").unwrap();
        let i_break = names.iter().position(|n| n == "break-start").unwrap();
        assert!(i_done < i_break);
    }

    #[test]
    fn focus_break_done_and_next_sprint() {
        let c = Clocks::new();
        let mut s = c.session(mk(1.0, &[]), tmpdir());
        s.start(Some("g"), None);
        for _ in 0..2000 {
            c.step(&mut s, 1.0);
            if s.state() == "break" {
                break;
            }
        }
        let mut evs = Vec::new();
        for _ in 0..300 {
            evs.extend(c.step(&mut s, 1.0));
            if s.state() == "sprint" {
                break;
            }
        }
        let names: Vec<String> = evs.iter().map(|e| e.name.clone()).collect();
        assert!(names.contains(&"break-done".to_string()));
        assert!(names.contains(&"sprint-start".to_string()));
        assert_eq!(s.state(), "sprint");
    }

    #[test]
    fn focus_messages_rotate() {
        let c = Clocks::new();
        let mut s = c.session(mk(1.0, &[]), tmpdir());
        s.start(Some("g"), None);
        let mut msgs = Vec::new();
        for _ in 0..6 {
            s.take_break(None);
            msgs.push(s.snapshot().message);
            s.skip_break();
        }
        for i in 0..msgs.len() - 1 {
            assert_ne!(msgs[i], msgs[i + 1]);
        }
    }

    #[test]
    fn focus_take_break_before_60_no_count() {
        let c = Clocks::new();
        let mut s = c.session(mk(1.0, &[]), tmpdir());
        s.start(Some("g"), None);
        let before = s.snapshot().sprints_today;
        for _ in 0..60 {
            c.step(&mut s, 1.0);
        }
        s.take_break(None);
        assert_eq!(s.snapshot().sprints_today, before);
    }

    #[test]
    fn focus_take_break_after_60_counts() {
        let c = Clocks::new();
        let mut s = c.session(mk(1.0, &[]), tmpdir());
        s.start(Some("g"), None);
        for _ in 0..600 {
            c.step(&mut s, 1.0);
        }
        s.take_break(None);
        assert_eq!(s.snapshot().sprints_today, 1);
    }

    #[test]
    fn focus_skip_break_skipped() {
        let c = Clocks::new();
        let mut s = c.session(mk(1.0, &[]), tmpdir());
        s.start(Some("g"), None);
        s.take_break(None);
        s.skip_break();
        assert_eq!(s.snapshot().skipped_in_row, 1);
    }

    #[test]
    fn focus_worked_through_break_skipped() {
        let c = Clocks::new();
        let mut s = c.session(mk(1.0, &[]), tmpdir());
        s.start(Some("g"), None);
        s.take_break(None);
        for _ in 0..200 {
            c.now.set(c.now.get() + 1.0);
            c.wall.set(c.wall.get() + 1.0);
            s.note_input();
            s.tick();
            if s.state() != "break" {
                break;
            }
        }
        assert!(s.snapshot().skipped_in_row >= 1);
    }

    #[test]
    fn focus_hyperfocus_fires() {
        let c = Clocks::new();
        let mut s = c.session(mk(60.0, &[]), tmpdir());
        s.start(Some("g"), None);
        let mut evs = Vec::new();
        for _ in 0..4000 {
            c.now.set(c.now.get() + 1.0);
            c.wall.set(c.wall.get() + 1.0);
            if s.state() == "break" {
                s.skip_break();
            }
            evs.extend(s.tick());
        }
        assert!(evs.iter().any(|e| e.name == "hyperfocus"));
    }

    #[test]
    fn focus_no_hyperfocus_with_real_breaks() {
        let c = Clocks::new();
        let mut s = c.session(mk(60.0, &[]), tmpdir());
        s.start(Some("g"), None);
        let mut evs = Vec::new();
        for _ in 0..4000 {
            c.now.set(c.now.get() + 1.0);
            c.wall.set(c.wall.get() + 1.0);
            evs.extend(s.tick());
        }
        assert!(!evs.iter().any(|e| e.name == "hyperfocus"));
    }

    #[test]
    fn focus_away_pauses_and_welcome_back() {
        let c = Clocks::new();
        let mut s = c.session(mk(1.0, &[]), tmpdir());
        s.start(Some("g"), None);
        s.note_command("ls -la", Some("/tmp"));
        s.note_window(false);
        let mut evs = Vec::new();
        for _ in 0..400 {
            c.now.set(c.now.get() + 1.0);
            c.wall.set(c.wall.get() + 1.0);
            evs.extend(s.tick());
            if s.state() == "paused" {
                break;
            }
        }
        assert_eq!(s.state(), "paused");
        assert!(evs.iter().any(|e| e.name == "away"));
        s.note_input();
        assert_eq!(s.state(), "sprint");
        let wb = s.where_was_i();
        assert_eq!(wb["goal"], "g");
        assert_eq!(wb["last_command"], "ls -la");
    }

    #[test]
    fn focus_user_pause_stays_paused() {
        let c = Clocks::new();
        let mut s = c.session(mk(1.0, &[]), tmpdir());
        s.start(Some("g"), None);
        s.pause("user");
        s.note_input();
        assert_eq!(s.state(), "paused");
    }

    #[test]
    fn focus_late_tick_no_burst() {
        let c = Clocks::new();
        let mut s = c.session(mk(1.0, &[]), tmpdir());
        s.start(Some("g"), None);
        c.now.set(c.now.get() + 1200.0);
        c.wall.set(c.wall.get() + 1200.0);
        let evs = s.tick();
        assert!(evs.len() <= 2);
        assert_eq!(s.state(), "paused");
    }

    #[test]
    fn focus_extend_adds_time() {
        let c = Clocks::new();
        let mut s = c.session(mk(1.0, &[]), tmpdir());
        s.start(Some("g"), None);
        let before = s.snapshot().remaining_s;
        s.extend(5.0);
        assert!(s.snapshot().remaining_s > before);
    }

    #[test]
    fn focus_steps_and_current_step() {
        let c = Clocks::new();
        let mut s = c.session(mk(1.0, &[]), tmpdir());
        let steps: Vec<String> = ["a", "b", "c", "d", "e", "f", "g", "h", "i"]
            .iter()
            .map(|x| x.to_string())
            .collect();
        s.set_steps(&steps);
        assert_eq!(s.steps().len(), 7);
        assert_eq!(s.current_step(), Some((1, 7, "a".to_string())));
        assert_eq!(s.check_next(), Some("a".to_string()));
        assert_eq!(s.check_next(), Some("b".to_string()));
        assert_eq!(s.current_step(), Some((3, 7, "c".to_string())));
    }

    #[test]
    fn focus_jot_and_parking() {
        let c = Clocks::new();
        let mut s = c.session(mk(1.0, &[]), tmpdir());
        let p = s.jot("hello\nworld");
        assert!(!p.is_empty());
        assert!(std::path::Path::new(&p).exists());
        let content = fs::read_to_string(&p).unwrap();
        assert!(content.starts_with("- "));
        assert!(content.contains("  hello world"));
        assert!(content.contains('\n'));
        let mode = std::os::unix::fs::PermissionsExt::mode(
            &fs::metadata(&p).unwrap().permissions(),
        );
        assert_eq!(mode & 0o777, 0o600);
        assert_eq!(s.jot("   "), "");
        s.jot("first");
        s.jot("second");
        let pk = s.parking(10);
        assert!(pk.len() >= 2);
        assert_eq!(pk[0].text, "second");
    }

    #[test]
    fn focus_note_command_leading_space_ignored() {
        let c = Clocks::new();
        let mut s = c.session(mk(1.0, &[]), tmpdir());
        s.note_command("secret", Some("/tmp"));
        s.note_command(" hidden", Some("/tmp"));
        assert_eq!(s.where_was_i()["last_command"], "secret");
    }

    #[test]
    fn focus_round_trip() {
        let c = Clocks::new();
        let dir = tmpdir();
        let mut s = c.session(mk(60.0, &[]), dir.clone());
        s.set_goal("round trip");
        s.set_steps(&["one".to_string(), "two".to_string()]);
        s.start(Some("round trip"), None);
        let mut reached_break = false;
        for _ in 0..2000 {
            c.now.set(c.now.get() + 1.0);
            c.wall.set(c.wall.get() + 1.0);
            s.tick();
            if s.state() == "break" {
                reached_break = true;
                break;
            }
        }
        assert!(reached_break);
        s.save();
        let s2 = c.session(mk(60.0, &[]), dir);
        assert_eq!(s2.goal(), "round trip");
        let texts: Vec<String> = s2.steps().into_iter().map(|(t, _)| t).collect();
        assert_eq!(texts, vec!["one".to_string(), "two".to_string()]);
        assert!(s2.snapshot().sprints_today >= 1);
    }

    #[test]
    fn focus_broken_json_fresh() {
        let c = Clocks::new();
        let dir = tmpdir();
        let _ = fs::write(dir.join("focus.json"), "{not json");
        let s = c.session(mk(1.0, &[]), dir);
        assert_eq!(s.state(), "off");
        assert_eq!(s.goal(), "");
    }

    #[test]
    fn focus_time_scale_60_sprint_ends() {
        let c = Clocks::new();
        let mut s = c.session(mk(60.0, &[]), tmpdir());
        s.start(Some("g"), None);
        for _ in 0..16 {
            c.now.set(c.now.get() + 1.0);
            c.wall.set(c.wall.get() + 1.0);
            s.tick();
        }
        assert_ne!(s.state(), "sprint");
    }

    #[test]
    fn focus_snapshot_keys() {
        let c = Clocks::new();
        let mut s = c.session(mk(60.0, &[]), tmpdir());
        s.start(Some("g"), None);
        for _ in 0..16 {
            c.now.set(c.now.get() + 1.0);
            c.wall.set(c.wall.get() + 1.0);
            s.tick();
        }
        let snap = s.snapshot();
        // Every field is present by construction; just touch them.
        let _ = (
            &snap.state,
            &snap.reason,
            snap.remaining_s,
            snap.total_s,
            snap.progress,
            &snap.goal,
            &snap.step,
            snap.step_index,
            snap.step_total,
            snap.sprints_today,
            snap.minutes_today,
            snap.streak_days,
            snap.skipped_in_row,
            snap.long_break,
            &snap.message,
            snap.sprint_no,
        );
    }

    #[test]
    fn focus_explicit_minutes_counted() {
        let c = Clocks::new();
        let mut s = c.session(mk(1.0, &[]), tmpdir());
        s.start(Some("g"), Some(5.0));
        for _ in 0..400 {
            c.now.set(c.now.get() + 1.0);
            c.wall.set(c.wall.get() + 1.0);
            s.tick();
            if s.state() != "sprint" {
                break;
            }
        }
        assert_eq!(s.snapshot().minutes_today, 5);
    }

    #[test]
    fn focus_hyperfocus_one_per_tick_and_fast() {
        let c = Clocks::new();
        let mut s = c.session(mk(10000.0, &[]), tmpdir());
        s.start(Some("g"), None);
        s.since_real_break_s = 86400.0;
        let t0 = std::time::Instant::now();
        let evs = s.tick();
        let dt = t0.elapsed();
        let hf: Vec<&Event> = evs.iter().filter(|e| e.name == "hyperfocus").collect();
        assert!(hf.len() <= 1);
        assert!(dt.as_secs_f64() < 0.2);
    }

    #[test]
    fn focus_none_input_safe() {
        let c = Clocks::new();
        let mut s = c.session(mk(1.0, &[]), tmpdir());
        s.start(None, None);
        s.set_goal("");
        s.set_steps(&[]);
        s.jot("");
        s.note_command("", None);
        s.note_window(true);
        let _ = s.parking(0);
        s.extend(0.0);
        s.take_break(None);
        let _ = s.snapshot();
        let _ = s.where_was_i();
    }

    #[test]
    fn focus_clamp_scale_edges() {
        assert_eq!(clamp_scale(f64::NAN), 1.0);
        assert_eq!(clamp_scale(f64::INFINITY), 1.0);
        assert_eq!(clamp_scale(f64::NEG_INFINITY), 1.0);
        assert_eq!(clamp_scale(0.0), 0.01);
        assert_eq!(clamp_scale(-5.0), 0.01);
        assert_eq!(clamp_scale(0.01), 0.01);
        assert_eq!(clamp_scale(10000.0), 10000.0);
        assert_eq!(clamp_scale(10000.1), 10000.0);
        assert_eq!(clamp_scale(1.0), 1.0);
    }

    #[test]
    fn focus_map_config_wrong_types_and_strings() {
        let mut map: HashMap<String, Value> = HashMap::new();
        map.insert("focus.f".into(), json!("2.5"));
        map.insert("focus.i".into(), json!("7"));
        map.insert("focus.b".into(), json!(1));
        map.insert("focus.bad_f".into(), json!(true));
        map.insert("focus.bad_i".into(), json!(7.9));
        map.insert("focus.bad_b".into(), json!("true"));
        let cfg = MapConfig(map);
        assert_eq!(cfg.get_f64("f", 0.0), 2.5);
        assert_eq!(cfg.get_i64("i", 0), 7);
        assert!(cfg.get_bool("b", false));
        assert_eq!(cfg.get_f64("bad_f", 9.0), 9.0);
        assert_eq!(cfg.get_i64("bad_i", 9), 9);
        assert!(!cfg.get_bool("bad_b", false));
        assert_eq!(cfg.get_f64("missing", 3.0), 3.0);
        assert_eq!(cfg.get_i64("missing", 4), 4);
        assert!(cfg.get_bool("missing", true));
    }

    #[test]
    fn focus_parse_date_and_date_minus_days() {
        assert!(parse_date("").is_none());
        assert!(parse_date("2024-01").is_none());
        assert!(parse_date("2024-01-01-01").is_none());
        assert!(parse_date("abcd-01-01").is_none());
        assert!(parse_date("2024-01-01").is_some());
        assert_eq!(date_minus_days("bad", 1), None);
        assert_eq!(date_minus_days("2024-03-01", 1), Some("2024-02-29".to_string()));
        assert_eq!(date_minus_days("2024-01-01", 0), Some("2024-01-01".to_string()));
        assert_eq!(date_minus_days("2024-01-01", -1), Some("2024-01-02".to_string()));
    }

    #[test]
    fn focus_parse_stamp_round_trip_and_invalid() {
        assert!(parse_stamp("").is_none());
        assert!(parse_stamp("2024-01-01").is_none());
        assert!(parse_stamp("2024-01-01 12").is_none());
        assert!(parse_stamp("2024-01-01 12:00").is_some());
        let t = 1766000040.0;
        let s = local_stamp_from_unix(t);
        assert_eq!(s.len(), 16);
        assert_eq!(&s[4..5], "-");
        assert_eq!(&s[7..8], "-");
        assert_eq!(&s[10..11], " ");
        assert_eq!(&s[13..14], ":");
        let t2 = parse_stamp(&s).unwrap();
        assert!((t2 - t).abs() < 1.0);
    }

    #[test]
    fn focus_jot_non_ascii_and_long_truncation() {
        let c = Clocks::new();
        let mut s = c.session(mk(1.0, &[]), tmpdir());
        let tamil = "\u{0BA4}\u{0BAE}\u{0BBF}\u{0BB4}\u{0BCD}";
        let emoji = "\u{1F600}";
        let combining = "e\u{0301}";
        let long_tamil: String = tamil.repeat(100);
        let long_emoji: String = emoji.repeat(400);
        let long_combining: String = combining.repeat(200);
        s.jot(&long_tamil);
        s.jot(&long_emoji);
        s.jot(&long_combining);
        let pk = s.parking(3);
        assert_eq!(pk.len(), 3);
        assert_eq!(pk[0].text.chars().count(), 300);
        assert_eq!(pk[1].text.chars().count(), 300);
        assert_eq!(pk[2].text.chars().count(), 300);
        assert_eq!(s.jot("\n\t\r"), "");
    }

    #[test]
    fn focus_parking_missing_and_malformed() {
        let c = Clocks::new();
        let dir = tmpdir();
        let s = c.session(mk(1.0, &[]), dir.clone());
        assert!(s.parking(5).is_empty());
        let _ = fs::write(
            dir.join("parking-lot.md"),
            "not a line\n- bad  text\n- 2024-01-01 12:00  good\n- onlyone\n",
        );
        let pk = s.parking(10);
        assert_eq!(pk.len(), 2);
        assert_eq!(pk[0].text, "good");
        assert_eq!(pk[1].text, "text");
        assert_eq!(pk[1].when, 0.0);
    }

    #[test]
    fn focus_steps_non_ascii_and_long_truncation() {
        let c = Clocks::new();
        let mut s = c.session(mk(1.0, &[]), tmpdir());
        let tamil = "\u{0BA4}\u{0BAE}\u{0BBF}\u{0BB4}\u{0BCD}";
        let long_tamil: String = tamil.repeat(100);
        let long_emoji: String = "\u{1F600}".repeat(200);
        let long_combining: String = "e\u{0301}".repeat(200);
        s.set_steps(&[
            long_tamil,
            long_emoji,
            long_combining,
            "  ".to_string(),
            "a\nb".to_string(),
        ]);
        let steps = s.steps();
        assert_eq!(steps.len(), 4);
        assert_eq!(steps[0].0.chars().count(), 120);
        assert_eq!(steps[1].0.chars().count(), 120);
        assert_eq!(steps[2].0.chars().count(), 120);
        assert_eq!(steps[3].0, "a b");
    }

    #[test]
    fn focus_check_next_and_current_step_exhausted() {
        let c = Clocks::new();
        let mut s = c.session(mk(1.0, &[]), tmpdir());
        s.set_steps(&["one".to_string(), "two".to_string()]);
        assert_eq!(s.check_next(), Some("one".to_string()));
        assert_eq!(s.check_next(), Some("two".to_string()));
        assert_eq!(s.check_next(), None);
        assert_eq!(s.check_next(), None);
        assert_eq!(s.current_step(), None);
    }

    #[test]
    fn focus_note_command_long_and_non_ascii() {
        let c = Clocks::new();
        let mut s = c.session(mk(1.0, &[]), tmpdir());
        let long_cmd: String = "\u{0BA4}\u{0BAE}\u{0BBF}\u{0BB4}\u{0BCD}".repeat(100);
        s.note_command(&long_cmd, None);
        let w = s.where_was_i();
        assert_eq!(w["last_command"].as_str().unwrap().chars().count(), 200);
        assert_eq!(w["cwd"], "");
        s.note_command("short", Some("/tmp"));
        assert_eq!(s.where_was_i()["last_command"], "short");
        assert_eq!(s.where_was_i()["cwd"], "/tmp");
        s.note_command("", Some("/x"));
        assert_eq!(s.where_was_i()["last_command"], "short");
    }

    #[test]
    fn focus_extend_negative_and_off() {
        let c = Clocks::new();
        let mut s = c.session(mk(1.0, &[]), tmpdir());
        s.extend(5.0);
        assert_eq!(s.snapshot().remaining_s, 0);
        s.start(Some("g"), None);
        let before = s.snapshot().remaining_s;
        s.extend(-5.0);
        assert_eq!(s.snapshot().remaining_s, before);
        s.extend(0.0);
        assert_eq!(s.snapshot().remaining_s, before);
        s.extend(5.0);
        assert!(s.snapshot().remaining_s > before);
    }

    #[test]
    fn focus_pause_resume_guards() {
        let c = Clocks::new();
        let mut s = c.session(mk(1.0, &[]), tmpdir());
        s.pause("user");
        assert_eq!(s.state(), "off");
        s.resume();
        assert_eq!(s.state(), "off");
        s.start(Some("g"), None);
        s.resume();
        assert_eq!(s.state(), "sprint");
        s.pause("user");
        assert_eq!(s.state(), "paused");
        s.pause("away");
        assert_eq!(s.snapshot().reason, "user");
        s.resume();
        assert_eq!(s.state(), "sprint");
        s.take_break(None);
        s.pause("user");
        assert_eq!(s.state(), "break");
    }

    #[test]
    fn focus_take_break_and_skip_break_guards() {
        let c = Clocks::new();
        let mut s = c.session(mk(1.0, &[]), tmpdir());
        s.take_break(None);
        assert_eq!(s.state(), "off");
        s.skip_break();
        assert_eq!(s.state(), "off");
        s.start(Some("g"), None);
        s.skip_break();
        assert_eq!(s.state(), "sprint");
        s.take_break(None);
        assert_eq!(s.state(), "break");
        s.skip_break();
        assert_eq!(s.state(), "sprint");
        assert_eq!(s.snapshot().skipped_in_row, 1);
    }

    #[test]
    fn focus_long_break_selection() {
        let c = Clocks::new();
        let mut s = c.session(mk(1.0, &[]), tmpdir());
        s.start(Some("g"), None);
        s.sprints_today = 3;
        s.take_break(None);
        assert!(!s.snapshot().long_break);
        s.skip_break();
        s.sprints_today = 4;
        s.take_break(None);
        assert!(s.snapshot().long_break);
        assert_eq!(s.snapshot().message, LONG_BREAK_MESSAGE);
        s.skip_break();
        s.sprints_today = 0;
        s.take_break(None);
        assert!(!s.snapshot().long_break);
    }

    #[test]
    fn focus_auto_break_false_pauses() {
        let c = Clocks::new();
        let mut s = c.session(mk(60.0, &[("auto_break", json!(false))]), tmpdir());
        s.start(Some("g"), None);
        for _ in 0..20 {
            c.now.set(c.now.get() + 1.0);
            c.wall.set(c.wall.get() + 1.0);
            s.tick();
            if s.state() != "sprint" {
                break;
            }
        }
        assert_eq!(s.state(), "paused");
        assert_eq!(s.snapshot().reason, "user");
        assert_eq!(s.snapshot().remaining_s, 0);
        assert_eq!(s.snapshot().total_s, 0);
    }

    #[test]
    fn focus_auto_next_false_pauses() {
        let c = Clocks::new();
        let mut s = c.session(mk(60.0, &[("auto_next", json!(false))]), tmpdir());
        s.start(Some("g"), None);
        s.take_break(None);
        for _ in 0..5 {
            c.now.set(c.now.get() + 1.0);
            c.wall.set(c.wall.get() + 1.0);
            s.tick();
            if s.state() != "break" {
                break;
            }
        }
        assert_eq!(s.state(), "paused");
        assert_eq!(s.snapshot().reason, "user");
        assert_eq!(s.snapshot().remaining_s, 15);
        assert_eq!(s.snapshot().sprint_no, s.snapshot().sprints_today + 1);
    }

    #[test]
    fn focus_note_window_resumes_away() {
        let c = Clocks::new();
        let mut s = c.session(mk(1.0, &[]), tmpdir());
        s.start(Some("g"), None);
        s.note_window(false);
        for _ in 0..400 {
            c.now.set(c.now.get() + 1.0);
            c.wall.set(c.wall.get() + 1.0);
            s.tick();
            if s.state() == "paused" {
                break;
            }
        }
        assert_eq!(s.state(), "paused");
        let _ = s.drain();
        s.note_window(true);
        assert_eq!(s.state(), "sprint");
        let evs = s.drain();
        assert!(evs.iter().any(|e| e.name == "welcome-back"));
    }

    #[test]
    fn focus_note_input_during_break_records_seconds() {
        let c = Clocks::new();
        let mut s = c.session(mk(1.0, &[]), tmpdir());
        s.start(Some("g"), None);
        s.take_break(None);
        c.now.set(c.now.get() + 5.0);
        s.note_input();
        assert!(s.break_input_secs.contains(&5));
        c.now.set(c.now.get() + 5.0);
        s.note_input();
        assert!(s.break_input_secs.contains(&10));
    }

    #[test]
    fn focus_where_was_i_away_seconds() {
        let c = Clocks::new();
        let mut s = c.session(mk(1.0, &[]), tmpdir());
        s.start(Some("g"), None);
        s.pause("away");
        c.now.set(c.now.get() + 10.0);
        let w = s.where_was_i();
        assert_eq!(w["away_s"], 10);
        s.resume();
        assert_eq!(s.where_was_i()["away_s"], 0);
    }

    #[test]
    fn focus_tick_clock_backwards_no_progress() {
        let c = Clocks::new();
        let mut s = c.session(mk(1.0, &[]), tmpdir());
        s.start(Some("g"), None);
        let before = s.snapshot().remaining_s;
        c.now.set(c.now.get() - 10.0);
        c.wall.set(c.wall.get() - 10.0);
        s.tick();
        assert_eq!(s.snapshot().remaining_s, before);
    }

    #[test]
    fn focus_tick_off_empty() {
        let c = Clocks::new();
        let mut s = c.session(mk(1.0, &[]), tmpdir());
        let evs = s.tick();
        assert!(evs.is_empty());
        assert_eq!(s.state(), "off");
    }

    #[test]
    fn focus_break_ending_once() {
        let c = Clocks::new();
        let mut s = c.session(mk(1.0, &[]), tmpdir());
        s.start(Some("g"), None);
        s.take_break(None);
        c.now.set(c.now.get() + 105.0);
        c.wall.set(c.wall.get() + 105.0);
        let evs = s.tick();
        assert_eq!(evs.iter().filter(|e| e.name == "break-ending").count(), 1);
        c.now.set(c.now.get() + 1.0);
        c.wall.set(c.wall.get() + 1.0);
        let evs2 = s.tick();
        assert_eq!(evs2.iter().filter(|e| e.name == "break-ending").count(), 0);
    }

    #[test]
    fn focus_sprint_ending_requires_three_minutes() {
        let c = Clocks::new();
        let mut s = c.session(mk(1.0, &[("sprint_minutes", json!(2))]), tmpdir());
        s.start(Some("g"), None);
        c.now.set(c.now.get() + 70.0);
        c.wall.set(c.wall.get() + 70.0);
        let evs = s.tick();
        assert!(!evs.iter().any(|e| e.name == "sprint-ending"));
        let mut s2 = c.session(mk(1.0, &[("sprint_minutes", json!(3))]), tmpdir());
        s2.start(Some("g"), None);
        c.now.set(c.now.get() + 120.0);
        c.wall.set(c.wall.get() + 120.0);
        let evs2 = s2.tick();
        assert_eq!(evs2.iter().filter(|e| e.name == "sprint-ending").count(), 1);
        c.now.set(c.now.get() + 1.0);
        c.wall.set(c.wall.get() + 1.0);
        let evs3 = s2.tick();
        assert_eq!(evs3.iter().filter(|e| e.name == "sprint-ending").count(), 0);
    }

    #[test]
    fn focus_hyperfocus_threshold_and_no_repeat() {
        let c = Clocks::new();
        let mut s = c.session(mk(1.0, &[]), tmpdir());
        s.start(Some("g"), None);
        s.since_real_break_s = 5399.0;
        c.now.set(c.now.get() + 1.0);
        c.wall.set(c.wall.get() + 1.0);
        let evs = s.tick();
        assert_eq!(evs.iter().filter(|e| e.name == "hyperfocus").count(), 1);
        c.now.set(c.now.get() + 1.0);
        c.wall.set(c.wall.get() + 1.0);
        let evs2 = s.tick();
        assert_eq!(evs2.iter().filter(|e| e.name == "hyperfocus").count(), 0);
    }

    #[test]
    fn focus_focused_true_never_away_pauses() {
        let c = Clocks::new();
        let mut s = c.session(mk(1.0, &[]), tmpdir());
        s.start(Some("g"), None);
        s.note_window(true);
        for _ in 0..400 {
            c.now.set(c.now.get() + 1.0);
            c.wall.set(c.wall.get() + 1.0);
            s.tick();
        }
        assert_eq!(s.state(), "sprint");
    }

    #[test]
    fn focus_stop_resets_and_saves() {
        let c = Clocks::new();
        let dir = tmpdir();
        let mut s = c.session(mk(1.0, &[]), dir.clone());
        s.start(Some("g"), None);
        s.stop();
        assert_eq!(s.state(), "off");
        assert_eq!(s.snapshot().remaining_s, 0);
        assert_eq!(s.snapshot().total_s, 0);
        assert_eq!(s.snapshot().sprint_no, 0);
        assert_eq!(s.snapshot().message, "");
        assert!(!s.snapshot().long_break);
        assert!(dir.join("focus.json").exists());
    }

    #[test]
    fn focus_start_goal_change_clears_steps() {
        let c = Clocks::new();
        let mut s = c.session(mk(1.0, &[]), tmpdir());
        s.set_steps(&["one".to_string()]);
        s.start(Some("same"), None);
        s.start(Some("same"), None);
        assert_eq!(s.steps().len(), 1);
        s.start(Some("other"), None);
        assert!(s.steps().is_empty());
        s.set_steps(&["two".to_string()]);
        s.start(None, None);
        assert_eq!(s.goal(), "other");
        assert_eq!(s.steps().len(), 1);
    }

    #[test]
    fn focus_snapshot_off_and_progress_bounds() {
        let c = Clocks::new();
        let mut s = c.session(mk(1.0, &[]), tmpdir());
        let snap = s.snapshot();
        assert_eq!(snap.state, "off");
        assert_eq!(snap.remaining_s, 0);
        assert_eq!(snap.total_s, 0);
        assert_eq!(snap.progress, 0.0);
        assert_eq!(snap.message, "");
        s.start(Some("g"), None);
        assert_eq!(s.snapshot().progress, 0.0);
        s.remaining_s = -5.0;
        assert_eq!(s.snapshot().progress, 1.0);
        s.total_s = 0.0;
        assert_eq!(s.snapshot().progress, 0.0);
    }

    #[test]
    fn focus_load_wrong_types_no_crash() {
        let c = Clocks::new();
        let dir = tmpdir();
        let today = local_date_from_unix(1766000000.0);
        let payload = json!({
            "goal": 123,
            "steps": "not array",
            "days": {
                today.clone(): {
                    "sprints": "x",
                    "minutes": 5,
                    "real_breaks": null,
                    "skipped_breaks": true
                }
            },
            "last_command": 5,
            "last_cwd": true,
            "last_command_wall": "x",
            "skipped_in_row": "y",
            "since_real_break_s": null,
            "hyper_count": [],
            "last_break_msg": 9
        });
        let _ = fs::write(dir.join("focus.json"), payload.to_string());
        let s = c.session(mk(1.0, &[]), dir);
        assert_eq!(s.goal(), "");
        assert!(s.steps().is_empty());
        assert_eq!(s.last_command, "");
        assert_eq!(s.last_cwd, "");
        assert_eq!(s.last_command_wall, 0.0);
        assert_eq!(s.skipped_in_row, 0);
        assert_eq!(s.since_real_break_s, 0.0);
        assert_eq!(s.hyper_count, 0);
        assert_eq!(s.last_break_msg, "");
        let rec = s.days.get(&today).unwrap();
        assert_eq!(rec.sprints, 0);
        assert_eq!(rec.minutes, 5);
        assert_eq!(rec.real_breaks, 0);
        assert_eq!(rec.skipped_breaks, 0);
    }

    #[test]
    fn focus_load_steps_wrong_items() {
        let c = Clocks::new();
        let dir = tmpdir();
        let payload = json!({
            "steps": [
                123,
                {"text": 5, "done": true},
                {"text": "ok", "done": "yes"},
                {"text": "done", "done": true}
            ]
        });
        let _ = fs::write(dir.join("focus.json"), payload.to_string());
        let s = c.session(mk(1.0, &[]), dir);
        let steps = s.steps();
        assert_eq!(steps.len(), 2);
        assert_eq!(steps[0], ("ok".to_string(), false));
        assert_eq!(steps[1], ("done".to_string(), true));
    }

    #[test]
    fn focus_save_load_non_ascii_round_trip() {
        let c = Clocks::new();
        let dir = tmpdir();
        let mut s = c.session(mk(1.0, &[]), dir.clone());
        let goal = "\u{0BA4}\u{0BAE}\u{0BBF}\u{0BB4}\u{0BCD} \u{1F600}";
        let step = "\u{0BA4}\u{0BAE}\u{0BBF}\u{0BB4}\u{0BCD}";
        s.set_goal(goal);
        s.set_steps(&[step.to_string()]);
        s.note_command("\u{1F600}cmd", Some("/tmp"));
        s.save();
        let s2 = c.session(mk(1.0, &[]), dir);
        assert_eq!(s2.goal(), goal);
        assert_eq!(s2.steps()[0].0, step);
        assert_eq!(s2.where_was_i()["last_command"], "\u{1F600}cmd");
    }

    #[test]
    fn focus_save_file_mode_and_no_tmp_left() {
        let c = Clocks::new();
        let dir = tmpdir();
        let mut s = c.session(mk(1.0, &[]), dir.clone());
        s.start(Some("g"), None);
        s.save();
        let path = dir.join("focus.json");
        let mode = std::os::unix::fs::PermissionsExt::mode(
            &fs::metadata(&path).unwrap().permissions(),
        );
        assert_eq!(mode & 0o777, 0o600);
        let leftovers: Vec<_> = fs::read_dir(&dir)
            .unwrap()
            .filter_map(|e| e.ok())
            .filter(|e| e.file_name().to_string_lossy().starts_with(".focus-"))
            .collect();
        assert!(leftovers.is_empty());
    }

    #[test]
    fn focus_maybe_save_threshold() {
        let c = Clocks::new();
        let dir = tmpdir();
        let mut s = c.session(mk(1.0, &[]), dir.clone());
        s.start(Some("g"), None);
        c.now.set(c.now.get() + 29.0);
        c.wall.set(c.wall.get() + 29.0);
        s.tick();
        assert!(!dir.join("focus.json").exists());
        c.now.set(c.now.get() + 1.0);
        c.wall.set(c.wall.get() + 1.0);
        s.tick();
        assert!(dir.join("focus.json").exists());
    }

    #[test]
    fn focus_roll_day_and_prune_days() {
        let c = Clocks::new();
        let mut s = c.session(mk(1.0, &[]), tmpdir());
        let today = s.today();
        let old = date_minus_days(&today, KEEP_DAYS + 1).unwrap();
        let edge = date_minus_days(&today, KEEP_DAYS).unwrap();
        s.days.insert(old.clone(), DayRec { sprints: 1, ..Default::default() });
        s.days.insert(edge.clone(), DayRec { sprints: 2, ..Default::default() });
        s.days.insert(today.clone(), DayRec { sprints: 3, ..Default::default() });
        s.day = "2000-01-01".to_string();
        s.sprints_today = 9;
        s.state = "off".to_string();
        s.sprint_no = 7;
        s.roll_day();
        assert_eq!(s.day, today);
        assert_eq!(s.sprints_today, 3);
        assert_eq!(s.sprint_no, 0);
        assert!(!s.days.contains_key(&old));
        assert!(s.days.contains_key(&edge));
        assert!(s.days.contains_key(&today));
    }

    #[test]
    fn focus_streak_days_counts() {
        let c = Clocks::new();
        let mut s = c.session(mk(1.0, &[]), tmpdir());
        assert_eq!(s.streak_days(), 0);
        let today = s.today();
        let y1 = date_minus_days(&today, 1).unwrap();
        let y2 = date_minus_days(&today, 2).unwrap();
        s.days.insert(today.clone(), DayRec { sprints: 1, ..Default::default() });
        s.days.insert(y1.clone(), DayRec { sprints: 1, ..Default::default() });
        s.days.insert(y2.clone(), DayRec { sprints: 0, ..Default::default() });
        assert_eq!(s.streak_days(), 2);
        s.days.remove(&today);
        assert_eq!(s.streak_days(), 1);
        s.days.remove(&y1);
        assert_eq!(s.streak_days(), 0);
    }

    #[test]
    fn focus_pick_break_message_long_and_rotation() {
        let c = Clocks::new();
        let mut s = c.session(mk(1.0, &[]), tmpdir());
        assert_eq!(s.pick_break_message(true), LONG_BREAK_MESSAGE);
        let mut prev = String::new();
        for _ in 0..12 {
            let m = s.pick_break_message(false);
            assert_ne!(m, prev);
            assert!(BREAK_MESSAGES.contains(&m.as_str()));
            prev = m;
        }
    }

    #[test]
    fn focus_resume_zero_remaining_starts_new_sprint() {
        let c = Clocks::new();
        let mut s = c.session(mk(1.0, &[]), tmpdir());
        s.start(Some("g"), None);
        s.pause("user");
        s.remaining_s = 0.0;
        s.resume();
        assert_eq!(s.state(), "sprint");
        assert_eq!(s.snapshot().sprint_no, s.snapshot().sprints_today + 1);
    }

    #[test]
    fn focus_note_input_away_resumes_and_emits() {
        let c = Clocks::new();
        let mut s = c.session(mk(1.0, &[]), tmpdir());
        s.start(Some("g"), None);
        s.pause("away");
        let _ = s.drain();
        s.note_input();
        assert_eq!(s.state(), "sprint");
        let evs = s.drain();
        assert!(evs.iter().any(|e| e.name == "welcome-back"));
    }

    // break messages cycle through only half the list
    #[test]
    fn focus_pick_break_message_all_six_distinct() {
        let c = Clocks::new();
        let mut s = c.session(mk(1.0, &[]), tmpdir());
        let mut seen: HashSet<String> = HashSet::new();
        for _ in 0..BREAK_MESSAGES.len() {
            seen.insert(s.pick_break_message(false));
        }
        assert_eq!(seen.len(), BREAK_MESSAGES.len());
    }
}
