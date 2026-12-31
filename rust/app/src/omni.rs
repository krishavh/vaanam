//! Omni bar: one search field over everything the window knows.
//!
//! Pure ranking logic (no GTK). `search` ranks entries by fuzzy match,
//! kind weight, recency and use count. `fold` merges duplicate command
//! lines. `ago` formats a timestamp as a short relative string.

use crate::fuzzy;

#[allow(dead_code)] // omni API: used by tests and the palette
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum What {
    Action,
    Command,
    Host,
    Folder,
    Sky,
    Snippet,
    Tab,
    Answer,
    Task,
}

#[allow(dead_code)] // omni API: used by tests and the palette
#[derive(Debug, Clone, PartialEq)]
pub struct Entry {
    pub what: What,
    pub id: String,
    pub title: String,
    pub detail: String,
    pub t: i64,
    pub uses: u32,
}

#[allow(dead_code)] // omni API: used by tests and the palette
#[derive(Debug, Clone, PartialEq)]
pub struct Hit {
    pub entry: usize,
    pub score: f64,
    pub marks: Vec<(usize, usize)>,
}

#[allow(dead_code)] // omni API: used by tests and the palette
fn kind_weight(w: What) -> f64 {
    match w {
        What::Action => 6.0,
        What::Host => 5.0,
        What::Tab => 5.0,
        What::Folder => 3.0,
        What::Sky => 3.0,
        What::Snippet => 4.0,
        What::Command => 0.0,
        What::Answer => 0.0,
        What::Task => 5.0,
    }
}

#[allow(dead_code)] // omni API: used by tests and the palette
fn recency(t: i64, now: i64) -> f64 {
    if t <= 0 {
        return 0.0;
    }
    let age_hours = ((now - t) as f64 / 3600.0).max(0.0);
    8.0 * 0.5_f64.powf(age_hours / 24.0)
}

#[allow(dead_code)] // omni API: used by tests and the palette
fn parse_prefix(q: &str) -> (Option<What>, &str) {
    if let Some(rest) = q.strip_prefix('>') {
        (Some(What::Action), rest)
    } else if let Some(rest) = q.strip_prefix('$') {
        (Some(What::Command), rest)
    } else if let Some(rest) = q.strip_prefix('@') {
        (Some(What::Host), rest)
    } else if q.starts_with('/') || q.starts_with('~') {
        (Some(What::Folder), q)
    } else if let Some(rest) = q.strip_prefix(':') {
        (Some(What::Sky), rest)
    } else if let Some(rest) = q.strip_prefix('#') {
        (Some(What::Snippet), rest)
    } else if let Some(rest) = q.strip_prefix('!') {
        (Some(What::Task), rest)
    } else {
        (None, q)
    }
}

#[allow(dead_code)] // omni API: used by tests and the palette
fn quick_reject(query_chars: &[char], title_lower: &str, detail_lower: &str) -> bool {
    let mut mask = 0u128;
    for c in title_lower.chars() {
        if c.is_ascii() {
            mask |= 1u128 << (c as u8);
        }
    }
    for c in detail_lower.chars() {
        if c.is_ascii() {
            mask |= 1u128 << (c as u8);
        }
    }
    for &c in query_chars {
        if c.is_ascii() {
            if mask & (1u128 << (c as u8)) == 0 {
                return true;
            }
        } else if !title_lower.contains(c) && !detail_lower.contains(c) {
            return true;
        }
    }
    false
}

#[allow(dead_code)] // omni API: used by tests and the palette
fn merge_ranges(mut ranges: Vec<(usize, usize)>) -> Vec<(usize, usize)> {
    if ranges.is_empty() {
        return ranges;
    }
    ranges.sort_by_key(|r| r.0);
    let mut out = Vec::with_capacity(ranges.len());
    let mut cur = ranges[0];
    for &(s, e) in &ranges[1..] {
        if s <= cur.1 {
            if e > cur.1 {
                cur.1 = e;
            }
        } else {
            out.push(cur);
            cur = (s, e);
        }
    }
    out.push(cur);
    out
}

#[allow(dead_code)] // omni API: used by tests and the palette
/// What a new person sees first in the empty bar: things worth to find, not `Copy` and `Quit`.
fn first_look(id: &str) -> usize {
    const FIRST: [&str; 10] =
        ["ask-ai", "split-right", "new-tab", "lens", "starmap", "kolam-day", "next-sky", "ssh", "settings", "shortcuts"];
    let last = ["quit", "copy", "paste", "select-all", "close-pane"].contains(&id);
    FIRST.iter().position(|f| *f == id).unwrap_or(if last { 200 } else { 100 })
}

#[allow(dead_code)] // omni API: used by tests and the palette
fn start_page(entries: &[Entry], kind_filter: Option<What>, limit: usize) -> Vec<Hit> {
    let mut hits = Vec::new();
    if kind_filter.is_none() || kind_filter == Some(What::Task) {
        let mut tasks: Vec<usize> = entries
            .iter()
            .enumerate()
            .filter(|(_, e)| e.what == What::Task)
            .map(|(i, _)| i)
            .collect();
        tasks.sort_by(|&a, &b| {
            entries[a]
                .title
                .chars()
                .count()
                .cmp(&entries[b].title.chars().count())
                .then_with(|| a.cmp(&b))
        });
        for &i in &tasks {
            if hits.len() >= limit {
                break;
            }
            hits.push(Hit {
                entry: i,
                score: 0.0,
                marks: Vec::new(),
            });
        }
        if kind_filter == Some(What::Task) {
            hits.truncate(limit);
            return hits;
        }
    }
    if kind_filter.is_none() || kind_filter == Some(What::Command) {
        let mut cmds: Vec<usize> = entries
            .iter()
            .enumerate()
            .filter(|(_, e)| e.what == What::Command && e.t > 0)
            .map(|(i, _)| i)
            .collect();
        cmds.sort_by(|&a, &b| {
            entries[b]
                .t
                .cmp(&entries[a].t)
                .then_with(|| {
                    entries[a]
                        .title
                        .chars()
                        .count()
                        .cmp(&entries[b].title.chars().count())
                })
                .then_with(|| a.cmp(&b))
        });
        for &i in cmds.iter().take(5) {
            if hits.len() >= limit {
                break;
            }
            hits.push(Hit {
                entry: i,
                score: 0.0,
                marks: Vec::new(),
            });
        }
    }
    if kind_filter.is_none() || kind_filter == Some(What::Action) {
        let mut acts: Vec<usize> = entries
            .iter()
            .enumerate()
            .filter(|(_, e)| e.what == What::Action)
            .map(|(i, _)| i)
            .collect();
        acts.sort_by(|&a, &b| {
            entries[b]
                .uses
                .cmp(&entries[a].uses)
                .then_with(|| entries[b].t.cmp(&entries[a].t))
                .then_with(|| first_look(&entries[a].id).cmp(&first_look(&entries[b].id)))
                .then_with(|| {
                    entries[a]
                        .title
                        .chars()
                        .count()
                        .cmp(&entries[b].title.chars().count())
                })
                .then_with(|| a.cmp(&b))
        });
        for &i in &acts {
            if hits.len() >= limit {
                break;
            }
            hits.push(Hit {
                entry: i,
                score: 0.0,
                marks: Vec::new(),
            });
        }
    }
    if kind_filter.is_none() || kind_filter == Some(What::Host) {
        let mut hosts: Vec<usize> = entries
            .iter()
            .enumerate()
            .filter(|(_, e)| e.what == What::Host)
            .map(|(i, _)| i)
            .collect();
        hosts.sort_by(|&a, &b| {
            entries[b]
                .t
                .cmp(&entries[a].t)
                .then_with(|| entries[b].uses.cmp(&entries[a].uses))
                .then_with(|| {
                    entries[a]
                        .title
                        .chars()
                        .count()
                        .cmp(&entries[b].title.chars().count())
                })
                .then_with(|| a.cmp(&b))
        });
        for &i in &hosts {
            if hits.len() >= limit {
                break;
            }
            hits.push(Hit {
                entry: i,
                score: 0.0,
                marks: Vec::new(),
            });
        }
    }
    if let Some(k) = kind_filter {
        if k != What::Command && k != What::Action && k != What::Host {
            let mut others: Vec<usize> = entries
                .iter()
                .enumerate()
                .filter(|(_, e)| e.what == k)
                .map(|(i, _)| i)
                .collect();
            others.sort_by(|&a, &b| {
                entries[b]
                    .t
                    .cmp(&entries[a].t)
                    .then_with(|| entries[b].uses.cmp(&entries[a].uses))
                    .then_with(|| {
                        entries[a]
                            .title
                            .chars()
                            .count()
                            .cmp(&entries[b].title.chars().count())
                    })
                    .then_with(|| a.cmp(&b))
            });
            for &i in &others {
                if hits.len() >= limit {
                    break;
                }
                hits.push(Hit {
                    entry: i,
                    score: 0.0,
                    marks: Vec::new(),
                });
            }
        }
    }
    hits.truncate(limit);
    hits
}

/// Best entries for `query`, at most `limit`.
#[allow(dead_code)] // omni API: used by tests and the palette
pub fn search(entries: &[Entry], query: &str, now: i64, limit: usize) -> Vec<Hit> {
    if limit == 0 {
        return Vec::new();
    }
    let q = query.trim();
    let (kind_filter, text) = parse_prefix(q);
    let text = text.trim();
    if text.is_empty() {
        let filter = if kind_filter.is_none()
            && !entries.is_empty()
            && entries.iter().all(|e| e.what == What::Tab)
        {
            Some(What::Tab)
        } else {
            kind_filter
        };
        return start_page(entries, filter, limit);
    }
    let text_lower = text.to_lowercase();
    let words: Vec<&str> = text.split_whitespace().collect();
    let query_chars: Vec<char> = text_lower
        .chars()
        .filter(|c| !c.is_whitespace())
        .collect();
    let mut hits = Vec::new();
    for (idx, e) in entries.iter().enumerate() {
        if let Some(k) = kind_filter {
            if e.what != k {
                continue;
            }
        }
        let title_lower = e.title.to_lowercase();
        let detail_lower = e.detail.to_lowercase();
        if quick_reject(&query_chars, &title_lower, &detail_lower) {
            continue;
        }
        let mut score = 0.0f64;
        let mut ok = true;
        for w in &words {
            let st = fuzzy::score(w, &e.title);
            let sd = fuzzy::score(w, &e.detail);
            match (st, sd) {
                (Some(s), _) => score += s as f64,
                (None, Some(s)) => score += (s as f64) * 0.5,
                (None, None) => {
                    ok = false;
                    break;
                }
            }
        }
        if !ok {
            continue;
        }
        score += kind_weight(e.what);
        score += recency(e.t, now);
        score += 2.0 * (1.0 + e.uses as f64).ln();
        if title_lower == text_lower {
            score += 20.0;
        }
        if title_lower.starts_with(&text_lower) {
            score += 10.0;
        }
        if !score.is_finite() {
            score = 0.0;
        }
        let mut marks = Vec::new();
        for w in &words {
            let h = fuzzy::highlight(w, &e.title);
            marks.extend(h);
        }
        marks = merge_ranges(marks);
        hits.push(Hit {
            entry: idx,
            score,
            marks,
        });
    }
    hits.sort_by(|a, b| {
        b.score
            .partial_cmp(&a.score)
            .unwrap_or(std::cmp::Ordering::Equal)
            .then_with(|| {
                let la = entries[a.entry].title.chars().count();
                let lb = entries[b.entry].title.chars().count();
                la.cmp(&lb)
            })
            .then_with(|| a.entry.cmp(&b.entry))
    });
    hits.truncate(limit);
    hits
}

/// "2 min ago", "3 h ago", "yesterday", "5 days ago", "" for 0.
#[allow(dead_code)] // omni API: used by tests and the palette
pub fn ago(t: i64, now: i64) -> String {
    if t <= 0 {
        return String::new();
    }
    let secs = now - t;
    if secs < 0 {
        return "just now".to_string();
    }
    if secs < 60 {
        return "just now".to_string();
    }
    let mins = secs / 60;
    if mins < 60 {
        return format!("{} min ago", mins);
    }
    let hours = mins / 60;
    if hours < 24 {
        return format!("{} h ago", hours);
    }
    let days = hours / 24;
    if days == 1 {
        return "yesterday".to_string();
    }
    format!("{} days ago", days)
}

/// Same command line many times in the list -> one entry with uses added and the newest t.
#[allow(dead_code)] // omni API: used by tests and the palette
pub fn fold(entries: Vec<Entry>) -> Vec<Entry> {
    let mut out: Vec<Entry> = Vec::new();
    let mut map: std::collections::HashMap<(What, String), usize> =
        std::collections::HashMap::new();
    for e in entries {
        let key = (e.what, e.id.clone());
        if let Some(&idx) = map.get(&key) {
            let existing = &mut out[idx];
            existing.uses = existing.uses.saturating_add(e.uses);
            if e.t > existing.t {
                existing.t = e.t;
            }
        } else {
            map.insert(key, out.len());
            out.push(e);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn e(what: What, id: &str, title: &str, detail: &str, t: i64, uses: u32) -> Entry {
        Entry {
            what,
            id: id.to_string(),
            title: title.to_string(),
            detail: detail.to_string(),
            t,
            uses,
        }
    }

    #[test]
    fn test_empty_query_start_page() {
        let entries = vec![
            e(What::Command, "ls", "ls", "", 100, 1),
            e(What::Command, "git status", "git status", "", 200, 1),
            e(What::Action, "new-tab", "New tab", "", 0, 5),
            e(What::Action, "close-pane", "Close pane", "", 0, 2),
            e(What::Host, "web", "web", "", 300, 1),
        ];
        let hits = search(&entries, "", 1000, 10);
        assert_eq!(hits.len(), 5);
        assert_eq!(hits[0].entry, 1); // most recent command
        assert_eq!(hits[1].entry, 0); // next command
        assert_eq!(hits[2].entry, 2); // most used action
        assert_eq!(hits[3].entry, 3); // next action
        assert_eq!(hits[4].entry, 4); // host
    }

    #[test]
    fn test_prefix_action() {
        let entries = vec![
            e(What::Action, "new-tab", "New tab", "", 0, 1),
            e(What::Command, "new", "new", "", 0, 1),
        ];
        let hits = search(&entries, ">new", 1000, 10);
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].entry, 0);
    }

    #[test]
    fn test_prefix_command() {
        let entries = vec![
            e(What::Action, "new-tab", "New tab", "", 0, 1),
            e(What::Command, "new", "new", "", 0, 1),
        ];
        let hits = search(&entries, "$new", 1000, 10);
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].entry, 1);
    }

    #[test]
    fn test_prefix_host() {
        let entries = vec![
            e(What::Host, "web", "web", "", 0, 1),
            e(What::Command, "web", "web", "", 0, 1),
        ];
        let hits = search(&entries, "@web", 1000, 10);
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].entry, 0);
    }

    #[test]
    fn test_prefix_folder_keeps_prefix() {
        let entries = vec![
            e(What::Folder, "/etc", "/etc", "", 0, 1),
            e(What::Folder, "etc", "etc", "", 0, 1),
        ];
        let hits = search(&entries, "/etc", 1000, 10);
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].entry, 0);
    }

    #[test]
    fn test_prefix_sky() {
        let entries = vec![
            e(What::Sky, "aurora", "Aurora", "", 0, 1),
            e(What::Action, "aurora", "Aurora", "", 0, 1),
        ];
        let hits = search(&entries, ":aurora", 1000, 10);
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].entry, 0);
    }

    #[test]
    fn test_prefix_snippet() {
        let entries = vec![
            e(What::Snippet, "git", "git", "", 0, 1),
            e(What::Command, "git", "git", "", 0, 1),
        ];
        let hits = search(&entries, "#git", 1000, 10);
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].entry, 0);
    }

    #[test]
    fn test_exact_title_bonus() {
        let entries = vec![
            e(What::Command, "git", "git", "", 0, 1),
            e(What::Command, "git status", "git status", "", 0, 1),
        ];
        let hits = search(&entries, "git", 1000, 10);
        assert_eq!(hits[0].entry, 0); // exact title
    }

    #[test]
    fn test_starts_with_bonus() {
        let entries = vec![
            e(What::Command, "git status", "git status", "", 0, 1),
            e(What::Command, "status git", "status git", "", 0, 1),
        ];
        let hits = search(&entries, "git", 1000, 10);
        assert_eq!(hits[0].entry, 0); // starts with
    }

    #[test]
    fn test_recency_bonus() {
        let entries = vec![
            e(What::Command, "a", "a", "", 1000, 1),
            e(What::Command, "b", "b", "", 100, 1),
        ];
        let hits = search(&entries, "a", 1000, 10);
        assert_eq!(hits[0].entry, 0);
    }

    #[test]
    fn test_uses_bonus() {
        let entries = vec![
            e(What::Command, "a", "a", "", 0, 10),
            e(What::Command, "b", "b", "", 0, 1),
        ];
        let hits = search(&entries, "a", 1000, 10);
        assert_eq!(hits[0].entry, 0);
    }

    #[test]
    fn test_kind_weight() {
        let entries = vec![
            e(What::Action, "a", "a", "", 0, 1),
            e(What::Host, "a", "a", "", 0, 1),
            e(What::Folder, "a", "a", "", 0, 1),
            e(What::Command, "a", "a", "", 0, 1),
        ];
        let hits = search(&entries, "a", 1000, 10);
        assert_eq!(hits[0].entry, 0); // Action
        assert_eq!(hits[1].entry, 1); // Host
        assert_eq!(hits[2].entry, 2); // Folder
        assert_eq!(hits[3].entry, 3); // Command
    }

    #[test]
    fn test_word_match_detail_half() {
        let entries = vec![
            e(What::Command, "a", "a", "foo", 0, 1),
            e(What::Command, "b", "foo", "", 0, 1),
        ];
        let hits = search(&entries, "foo", 1000, 10);
        assert_eq!(hits[0].entry, 1); // title match
        assert_eq!(hits[1].entry, 0); // detail match
    }

    #[test]
    fn test_multi_word_all_must_match() {
        let entries = vec![
            e(What::Command, "a", "git status", "", 0, 1),
            e(What::Command, "b", "git", "", 0, 1),
        ];
        let hits = search(&entries, "git status", 1000, 10);
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].entry, 0);
    }

    #[test]
    fn test_tie_shorter_title() {
        let entries = vec![
            e(What::Command, "a", "aa", "", 0, 1),
            e(What::Command, "b", "a", "", 0, 1),
        ];
        let hits = search(&entries, "a", 1000, 10);
        assert_eq!(hits[0].entry, 1); // shorter title
    }

    #[test]
    fn test_tie_input_order() {
        let entries = vec![
            e(What::Command, "a", "aa", "", 0, 1),
            e(What::Command, "b", "aa", "", 0, 1),
        ];
        let hits = search(&entries, "a", 1000, 10);
        assert_eq!(hits[0].entry, 0);
        assert_eq!(hits[1].entry, 1);
    }

    #[test]
    fn test_highlight_marks() {
        let entries = vec![e(What::Command, "a", "git status", "", 0, 1)];
        let hits = search(&entries, "gst", 1000, 10);
        assert_eq!(hits.len(), 1);
        assert!(!hits[0].marks.is_empty());
    }

    #[test]
    fn test_ago() {
        assert_eq!(ago(0, 1000), "");
        assert_eq!(ago(1000, 1000), "just now");
        assert_eq!(ago(1000, 1000 + 120), "2 min ago");
        assert_eq!(ago(1000, 1000 + 3 * 3600), "3 h ago");
        assert_eq!(ago(1000, 1000 + 24 * 3600), "yesterday");
        assert_eq!(ago(1000, 1000 + 5 * 24 * 3600), "5 days ago");
    }

    #[test]
    fn test_fold() {
        let entries = vec![
            e(What::Command, "ls", "ls", "", 100, 1),
            e(What::Command, "ls", "ls", "", 200, 2),
            e(What::Command, "pwd", "pwd", "", 50, 1),
        ];
        let folded = fold(entries);
        assert_eq!(folded.len(), 2);
        assert_eq!(folded[0].uses, 3);
        assert_eq!(folded[0].t, 200);
    }

    #[test]
    fn test_limit() {
        let entries = vec![
            e(What::Command, "a", "a", "", 0, 1),
            e(What::Command, "b", "b", "", 0, 1),
            e(What::Command, "c", "c", "", 0, 1),
        ];
        let hits = search(&entries, "a", 1000, 1);
        assert_eq!(hits.len(), 1);
    }

    #[test]
    fn test_no_nan() {
        let entries = vec![e(What::Command, "a", "a", "", 0, 1)];
        let hits = search(&entries, "a", 1000, 10);
        assert!(hits[0].score.is_finite());
    }

    #[test]
    fn test_quick_reject() {
        let entries = vec![
            e(What::Command, "a", "abc", "", 0, 1),
            e(What::Command, "b", "xyz", "", 0, 1),
        ];
        let hits = search(&entries, "abc", 1000, 10);
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].entry, 0);
    }

    #[test]
    fn test_empty_query_limit() {
        let entries = vec![
            e(What::Command, "a", "a", "", 100, 1),
            e(What::Command, "b", "b", "", 200, 1),
            e(What::Command, "c", "c", "", 300, 1),
            e(What::Command, "d", "d", "", 400, 1),
            e(What::Command, "e", "e", "", 500, 1),
            e(What::Command, "f", "f", "", 600, 1),
        ];
        let hits = search(&entries, "", 1000, 3);
        assert_eq!(hits.len(), 3);
    }

    #[test]
    fn test_empty_query_all_tabs() {
        let entries = vec![
            e(What::Tab, "1", "one", "", 1, 0),
            e(What::Tab, "2", "two", "", 998, 0),
            e(What::Tab, "3", "three", "", 999, 0),
        ];
        let hits = search(&entries, "", 1000, 10);
        assert_eq!(hits.len(), 3);
        assert_eq!(hits[0].entry, 2);
        assert_eq!(hits[1].entry, 1);
        assert_eq!(hits[2].entry, 0);
    }

    #[test]
    fn test_prefix_only() {
        let entries = vec![
            e(What::Action, "a", "a", "", 0, 1),
            e(What::Command, "b", "b", "", 0, 1),
        ];
        let hits = search(&entries, ">", 1000, 10);
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].entry, 0);
    }
}
