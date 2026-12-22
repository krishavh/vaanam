//! starmap.rs: the day as a sky full of stars (pure layout, no GTK).
//! Part 1: turns finished commands into star positions, lines, names and hour labels.
//! Part 2 (later) draws them.

#![allow(dead_code)] // part 2 (drawing) is not wired yet

use std::collections::HashMap;

#[derive(Debug, Clone, PartialEq)]
pub struct Dot {
    pub i: usize,
    pub x: f64,
    pub y: f64,
    pub r: f64,
    pub failed: bool,
    pub glow: f64,
    pub group: usize,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Sky2 {
    pub dots: Vec<Dot>,
    pub lines: Vec<(usize, usize)>,
    pub names: Vec<Name>,
    pub hours: Vec<(f64, String)>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Name {
    pub text: String,
    pub x: f64,
    pub y: f64,
}

const MARGIN_L: f64 = 70.0;
const MARGIN_R: f64 = 70.0;
const MARGIN_T: f64 = 90.0;
const MARGIN_B: f64 = 80.0;
const MAX_ITEMS: usize = 600;
const MAX_BANDS: usize = 7;
const SQUEEZE_SECS: f64 = 1200.0; // 20 minutes
const LINK_GAP_SECS: i64 = 5400; // 90 minutes
const MIN_DIST: f64 = 9.0;
const MIN_DIST_SQ: f64 = MIN_DIST * MIN_DIST;
const STEP_PX: f64 = 4.0;
const MAX_STEPS: usize = 12;

fn hash_str(s: &str) -> u64 {
    let mut h: u64 = 0xcbf29ce484222325;
    for b in s.bytes() {
        h ^= b as u64;
        h = h.wrapping_mul(0x100000001b3);
    }
    h
}

fn hash_unit(h: u64) -> f64 {
    ((h >> 11) as f64) / ((1u64 << 53) as f64)
}

fn clamp(v: f64, lo: f64, hi: f64) -> f64 {
    if v < lo {
        lo
    } else if v > hi {
        hi
    } else {
        v
    }
}

fn cwd_label(cwd: &str, home: &str) -> String {
    if cwd == home {
        return "~".to_string();
    }
    if cwd == "/" {
        return "/".to_string();
    }
    let trimmed = cwd.trim_end_matches('/');
    if trimmed.is_empty() {
        return "/".to_string();
    }
    match trimmed.rsplit('/').next() {
        Some(s) if !s.is_empty() => s.to_string(),
        _ => "/".to_string(),
    }
}

fn radius_for_ms(ms: i64) -> f64 {
    if ms <= 0 {
        return 1.6;
    }
    let log_ms = (ms as f64).log10();
    let log_max = 600_000f64.log10();
    let r = 1.6 + 4.4 * (log_ms / log_max);
    clamp(r, 1.6, 6.0)
}

fn is_failed(exit: i32) -> bool {
    exit != 0 && exit != 130 && exit != 143
}

fn glow_for(t: i64, t_first: i64, t_last: i64) -> f64 {
    let span = (t_last - t_first) as f64;
    if span <= 0.0 {
        return 1.0;
    }
    let ratio = ((t_last - t) as f64 / span).clamp(0.0, 1.0);
    0.35 + 0.65 * (1.0 - ratio)
}

/// `items` = (t unix seconds, ms, exit, line, cwd), oldest first. `w`,`h` = size of the drawing area.
pub fn layout(
    items: &[(i64, i64, i32, &str, &str)],
    w: f64,
    h: f64,
    now: i64,
    utc_offset: i64,
    home: &str,
) -> Sky2 {
    let empty = Sky2 {
        dots: Vec::new(),
        lines: Vec::new(),
        names: Vec::new(),
        hours: Vec::new(),
    };
    if w < 200.0 || h < 200.0 || items.is_empty() {
        return empty;
    }

    let start = if items.len() > MAX_ITEMS {
        items.len() - MAX_ITEMS
    } else {
        0
    };
    let slice = &items[start..];
    let n = slice.len();
    if n == 0 {
        return empty;
    }

    // Group assignment by cwd, order of first use, max 7 bands.
    let mut group_map: HashMap<&str, usize> = HashMap::new();
    let mut group_ids: Vec<usize> = Vec::with_capacity(n);
    let mut next_group = 0usize;
    for it in slice {
        let cwd = it.4;
        let gid = if let Some(&g) = group_map.get(cwd) {
            g
        } else {
            let g = if next_group < MAX_BANDS {
                next_group
            } else {
                MAX_BANDS - 1
            };
            group_map.insert(cwd, g);
            next_group += 1;
            g
        };
        group_ids.push(gid);
    }
    let num_bands = next_group.min(MAX_BANDS).max(1);
    let avail_h = h - MARGIN_T - MARGIN_B;
    let band_h = avail_h / (num_bands as f64);

    // Time compression.
    let t_first = slice[0].0;
    let t_last = slice[n - 1].0;
    let mut c = vec![0.0f64; n];
    for k in 1..n {
        let gap = (slice[k].0 - slice[k - 1].0) as f64;
        let gap = if gap < 0.0 { 0.0 } else { gap };
        c[k] = c[k - 1] + gap.min(SQUEEZE_SECS);
    }
    let tail = ((now - t_last) as f64).clamp(0.0, SQUEEZE_SECS);
    let c_end = c[n - 1] + tail;

    let span_x = w - MARGIN_L - MARGIN_R;
    let all_same_time = t_last == t_first;

    // Mix time and rank: x = left + width * (0.55 * time_part + 0.45 * rank_part).
    // Time still dominates, so x grows with time, but a burst of commands in a
    // few minutes spreads out instead of stacking in one column.
    let x_for = |k: usize, c_val: f64| -> f64 {
        if n == 1 || all_same_time || c_end <= 0.0 {
            return w / 2.0;
        }
        let time_part = (c_val / c_end).clamp(0.0, 1.0);
        let rank_part = if n > 1 {
            (k as f64) / ((n - 1) as f64)
        } else {
            0.0
        };
        MARGIN_L + span_x * (0.55 * time_part + 0.45 * rank_part)
    };

    let mut dots: Vec<Dot> = Vec::with_capacity(n);
    for k in 0..n {
        let (t, ms, exit, line, _cwd) = slice[k];
        let x = x_for(k, c[k]);
        let gid = group_ids[k];
        let band_top = MARGIN_T + (gid as f64) * band_h;
        let hval = hash_unit(hash_str(line));
        let y = band_top + band_h * (0.15 + 0.7 * hval);
        let y = clamp(y, MARGIN_T, h - MARGIN_B);
        dots.push(Dot {
            i: start + k,
            x,
            y,
            r: radius_for_ms(ms),
            failed: is_failed(exit),
            glow: glow_for(t, t_first, t_last),
            group: gid,
        });
    }

    // Resolve overlaps deterministically: sort by x then original index.
    let mut order: Vec<usize> = (0..n).collect();
    order.sort_by(|&a, &b| {
        dots[a]
            .x
            .partial_cmp(&dots[b].x)
            .unwrap_or(std::cmp::Ordering::Equal)
            .then_with(|| dots[a].i.cmp(&dots[b].i))
    });

    let mut placed: Vec<(f64, f64)> = Vec::with_capacity(n);
    let mut offsets: Vec<f64> = Vec::with_capacity(MAX_STEPS);
    offsets.push(0.0);
    for s in 1..=(MAX_STEPS / 2) {
        offsets.push((s as f64) * STEP_PX);
        offsets.push(-(s as f64) * STEP_PX);
    }
    // Ensure exactly MAX_STEPS candidates (12).
    offsets.truncate(MAX_STEPS);

    for &idx in &order {
        let base_y = dots[idx].y;
        let x = dots[idx].x;
        let mut best_y = base_y;
        let mut best_min = -1.0f64;
        let mut found = false;
        for &off in &offsets {
            let y = clamp(base_y + off, MARGIN_T, h - MARGIN_B);
            let mut min_d = f64::INFINITY;
            for &(px, py) in &placed {
                let dx = x - px;
                let dy = y - py;
                let d2 = dx * dx + dy * dy;
                if d2 < min_d {
                    min_d = d2;
                }
            }
            if min_d >= MIN_DIST_SQ {
                best_y = y;
                found = true;
                break;
            }
            if min_d > best_min {
                best_min = min_d;
                best_y = y;
            }
        }
        let _ = found;
        dots[idx].y = best_y;
        placed.push((x, best_y));
    }

    // Lines: neighbours in time of the same group when pause < 20 min.
    let mut lines: Vec<(usize, usize)> = Vec::new();
    let mut last_in_group: HashMap<usize, usize> = HashMap::new();
    for k in 0..n {
        let gid = dots[k].group;
        if let Some(&prev) = last_in_group.get(&gid) {
            let gap = slice[k].0 - slice[prev].0;
            if gap < LINK_GAP_SECS {
                lines.push((prev, k));
            }
        }
        last_in_group.insert(gid, k);
    }

    // Names: one per group with >= 2 stars.
    let mut names: Vec<Name> = Vec::new();
    let mut group_stats: HashMap<usize, (f64, f64, usize)> = HashMap::new();
    for d in &dots {
        let e = group_stats.entry(d.group).or_insert((0.0, f64::INFINITY, 0));
        e.0 += d.x;
        if d.y < e.1 {
            e.1 = d.y;
        }
        e.2 += 1;
    }
    let mut group_keys: Vec<usize> = group_stats.keys().copied().collect();
    group_keys.sort();
    for gid in group_keys {
        let (sum_x, min_y, count) = group_stats[&gid];
        if count >= 2 {
            let avg_x = sum_x / (count as f64);
            let y_name = clamp(min_y - 26.0, 12.0, h - 12.0);
            let x_name = clamp(avg_x, MARGIN_L, w - MARGIN_R);
            // Find a cwd for this group.
            let mut cwd_str = "";
            for it in slice {
                let g = group_map.get(it.4).copied().unwrap_or(0);
                if g == gid {
                    cwd_str = it.4;
                    break;
                }
            }
            names.push(Name {
                text: cwd_label(cwd_str, home),
                x: x_name,
                y: y_name,
            });
        }
    }

    // Hours: full local hours between first and last star.
    let mut hours: Vec<(f64, String)> = Vec::new();
    if !all_same_time && c_end > 0.0 {
        let local_first = t_first + utc_offset;
        let local_last = t_last + utc_offset;
        let mut hour_local = ((local_first + 3599) / 3600) * 3600;
        let mut last_x: Option<f64> = None;
        while hour_local <= local_last {
            let t_hour = hour_local - utc_offset;
            // Find compressed coordinate.
            let mut c_hour = 0.0f64;
            let mut found = false;
            for k in 0..n {
                if slice[k].0 <= t_hour {
                    if k + 1 < n && slice[k + 1].0 >= t_hour {
                        let gap = (t_hour - slice[k].0) as f64;
                        c_hour = c[k] + gap.min(SQUEEZE_SECS);
                        found = true;
                        break;
                    } else if k + 1 == n {
                        let gap = (t_hour - slice[k].0) as f64;
                        c_hour = c[k] + gap.min(SQUEEZE_SECS);
                        found = true;
                        break;
                    }
                }
            }
            if found {
                // Interpolate the rank part between the two neighbours of this hour.
                let mut rank_part = 0.0f64;
                for k in 0..n {
                    if slice[k].0 <= t_hour {
                        if k + 1 < n && slice[k + 1].0 >= t_hour {
                            let span = (slice[k + 1].0 - slice[k].0) as f64;
                            let frac = if span > 0.0 {
                                ((t_hour - slice[k].0) as f64 / span).clamp(0.0, 1.0)
                            } else {
                                0.0
                            };
                            let r0 = (k as f64) / ((n - 1) as f64);
                            let r1 = ((k + 1) as f64) / ((n - 1) as f64);
                            rank_part = r0 + (r1 - r0) * frac;
                            break;
                        } else if k + 1 == n {
                            rank_part = 1.0;
                            break;
                        }
                    }
                }
                let time_part = (c_hour / c_end).clamp(0.0, 1.0);
                let x = MARGIN_L + span_x * (0.55 * time_part + 0.45 * rank_part);
                let ok = match last_x {
                    None => true,
                    Some(lx) => (x - lx).abs() >= 60.0,
                };
                if ok {
                    let hh = ((hour_local / 3600).rem_euclid(24)) as u32;
                    hours.push((x, format!("{:02}:00", hh)));
                    last_x = Some(x);
                }
            }
            hour_local += 3600;
        }
    }

    Sky2 {
        dots,
        lines,
        names,
        hours,
    }
}

/// The dot nearest to (x, y) within `max` pixels.
pub fn pick(sky: &Sky2, x: f64, y: f64, max: f64) -> Option<usize> {
    let max_sq = max * max;
    let mut best: Option<(usize, f64)> = None;
    for (idx, d) in sky.dots.iter().enumerate() {
        let dx = d.x - x;
        let dy = d.y - y;
        let d2 = dx * dx + dy * dy;
        if d2 <= max_sq {
            match best {
                None => best = Some((idx, d2)),
                Some((_, bd)) if d2 < bd => best = Some((idx, d2)),
                _ => {}
            }
        }
    }
    best.map(|(i, _)| i)
}

/// The next dot from `cur` in a direction (dx, dy one of -1, 0, 1), by smallest angle-weighted distance; None at the edge.
pub fn step(sky: &Sky2, cur: usize, dx: i32, dy: i32) -> Option<usize> {
    if cur >= sky.dots.len() || (dx == 0 && dy == 0) {
        return None;
    }
    let c = &sky.dots[cur];
    let mut best: Option<(usize, f64)> = None;
    for (idx, d) in sky.dots.iter().enumerate() {
        if idx == cur {
            continue;
        }
        let vx = d.x - c.x;
        let vy = d.y - c.y;
        if dx != 0 && vx * (dx as f64) <= 0.0 {
            continue;
        }
        if dy != 0 && vy * (dy as f64) <= 0.0 {
            continue;
        }
        let dist = (vx * vx + vy * vy).sqrt();
        let score = if dx != 0 && dy != 0 {
            let ax = vx.abs();
            let ay = vy.abs();
            dist * (1.0 + 2.0 * ((ax - ay).abs() / (ax + ay + 1e-9)))
        } else if dx != 0 {
            dist * (1.0 + 2.0 * (vy.abs() / (vx.abs() + 1e-9)))
        } else {
            dist * (1.0 + 2.0 * (vx.abs() / (vy.abs() + 1e-9)))
        };
        match best {
            None => best = Some((idx, score)),
            Some((_, bs)) if score < bs => best = Some((idx, score)),
            _ => {}
        }
    }
    best.map(|(i, _)| i)
}

/// Which dots match a typed text: every word of `q` (lower case) is in the line or the cwd. Empty q = all.
pub fn matches(items: &[(i64, i64, i32, &str, &str)], q: &str) -> Vec<bool> {
    let words: Vec<String> = q
        .to_lowercase()
        .split_whitespace()
        .map(|s| s.to_string())
        .collect();
    if words.is_empty() {
        return vec![true; items.len()];
    }
    items
        .iter()
        .map(|it| {
            let hay = format!("{} {}", it.3, it.4).to_lowercase();
            words.iter().all(|w| hay.contains(w))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lcg(seed: &mut u64) -> u64 {
        *seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
        *seed
    }

    fn make_items(n: usize, seed: u64) -> Vec<(i64, i64, i32, &'static str, &'static str)> {
        let mut s = seed;
        let mut out = Vec::with_capacity(n);
        let mut t = 1_700_000_000i64;
        let cwds = ["/home/u/a", "/home/u/b", "/home/u/c", "/home/u/d", "/home/u/e", "/home/u/f", "/home/u/g", "/home/u/h"];
        for k in 0..n {
            let r = lcg(&mut s);
            t += (r % 600) as i64;
            let ms = (r % 100_000) as i64;
            let exit = if r % 7 == 0 { 1 } else { 0 };
            let line = "cmd";
            let cwd = cwds[(r as usize) % cwds.len()];
            out.push((t, ms, exit, line, cwd));
            let _ = k;
        }
        out
    }

    #[test]
    fn test_empty() {
        let sky = layout(&[], 800.0, 600.0, 1_700_000_000, 0, "/home/u");
        assert!(sky.dots.is_empty());
        assert!(sky.lines.is_empty());
        assert!(sky.names.is_empty());
        assert!(sky.hours.is_empty());
    }

    #[test]
    fn test_small_size() {
        let items = vec![(1_700_000_000, 100, 0, "ls", "/home/u")];
        let sky = layout(&items, 100.0, 100.0, 1_700_000_100, 0, "/home/u");
        assert!(sky.dots.is_empty());
    }

    #[test]
    fn test_single_item() {
        let items = vec![(1_700_000_000, 100, 0, "ls", "/home/u")];
        let sky = layout(&items, 800.0, 600.0, 1_700_000_100, 0, "/home/u");
        assert_eq!(sky.dots.len(), 1);
        let d = &sky.dots[0];
        assert!((d.x - 400.0).abs() < 1e-6);
        assert!(d.y >= 90.0 && d.y <= 520.0);
        assert!((d.r - 1.6).abs() < 1e-6 || d.r > 1.6);
        assert!(!d.failed);
        assert!((d.glow - 1.0).abs() < 1e-6);
    }

    #[test]
    fn test_determinism() {
        let items = make_items(50, 42);
        let a = layout(&items, 800.0, 600.0, 1_700_100_000, 0, "/home/u");
        let b = layout(&items, 800.0, 600.0, 1_700_100_000, 0, "/home/u");
        assert_eq!(a, b);
    }

    #[test]
    fn test_margins_600() {
        let items = make_items(600, 7);
        let sky = layout(&items, 1920.0, 1080.0, 1_700_100_000, 0, "/home/u");
        assert_eq!(sky.dots.len(), 600);
        for d in &sky.dots {
            assert!(d.x >= 70.0 - 1e-6 && d.x <= 1920.0 - 70.0 + 1e-6);
            assert!(d.y >= 90.0 - 1e-6 && d.y <= 1080.0 - 80.0 + 1e-6);
        }
    }

    #[test]
    fn test_no_overlap_100() {
        let items = make_items(100, 99);
        let sky = layout(&items, 1920.0, 1080.0, 1_700_100_000, 0, "/home/u");
        for i in 0..sky.dots.len() {
            for j in (i + 1)..sky.dots.len() {
                let dx = sky.dots[i].x - sky.dots[j].x;
                let dy = sky.dots[i].y - sky.dots[j].y;
                let d = (dx * dx + dy * dy).sqrt();
                assert!(d >= 5.0, "dots {} and {} too close: {}", i, j, d);
            }
        }
    }

    #[test]
    fn test_squeeze_pause() {
        // With rank mixed in, two items always sit at the same rank positions,
        // so the gap is the same for a long pause and a short one.
        let items1 = vec![
            (1_700_000_000, 100, 0, "a", "/home/u"),
            (1_700_003_600, 100, 0, "b", "/home/u"),
        ];
        let items2 = vec![
            (1_700_000_000, 100, 0, "a", "/home/u"),
            (1_700_001_200, 100, 0, "b", "/home/u"),
        ];
        let s1 = layout(&items1, 800.0, 600.0, 1_700_003_600, 0, "/home/u");
        let s2 = layout(&items2, 800.0, 600.0, 1_700_001_200, 0, "/home/u");
        let dx1 = (s1.dots[1].x - s1.dots[0].x).abs();
        let dx2 = (s2.dots[1].x - s2.dots[0].x).abs();
        assert!((dx1 - dx2).abs() < 1e-6);
    }

    #[test]
    fn test_x_grows_with_time() {
        let items = vec![
            (1_700_000_000, 100, 0, "a", "/home/u"),
            (1_700_000_100, 100, 0, "b", "/home/u"),
            (1_700_000_200, 100, 0, "c", "/home/u"),
        ];
        let sky = layout(&items, 800.0, 600.0, 1_700_000_300, 0, "/home/u");
        assert!(sky.dots[0].x < sky.dots[1].x);
        assert!(sky.dots[1].x < sky.dots[2].x);
    }

    #[test]
    fn test_burst_spreads() {
        // Ten commands in ten seconds must not stack in one column.
        let mut items = Vec::new();
        for k in 0..10i64 {
            items.push((1_700_000_000 + k, 100, 0, "cmd", "/home/u"));
        }
        let sky = layout(&items, 800.0, 600.0, 1_700_000_100, 0, "/home/u");
        let mut xs: Vec<f64> = sky.dots.iter().map(|d| d.x).collect();
        xs.sort_by(|a, b| a.partial_cmp(b).unwrap());
        for w in xs.windows(2) {
            assert!(w[1] - w[0] > 1.0, "dots too close: {} {}", w[0], w[1]);
        }
    }

    #[test]
    fn test_radius_limits() {
        assert!((radius_for_ms(-1) - 1.6).abs() < 1e-6);
        assert!((radius_for_ms(0) - 1.6).abs() < 1e-6);
        assert!((radius_for_ms(600_000) - 6.0).abs() < 1e-6);
        assert!((radius_for_ms(10_000_000) - 6.0).abs() < 1e-6);
        let r = radius_for_ms(100);
        assert!(r >= 1.6 && r <= 6.0);
    }

    #[test]
    fn test_failed_rule() {
        assert!(!is_failed(0));
        assert!(is_failed(1));
        assert!(!is_failed(130));
        assert!(!is_failed(143));
        assert!(is_failed(2));
    }

    #[test]
    fn test_pick() {
        let items = vec![
            (1_700_000_000, 100, 0, "a", "/home/u"),
            (1_700_000_100, 100, 0, "b", "/home/u"),
        ];
        let sky = layout(&items, 800.0, 600.0, 1_700_000_200, 0, "/home/u");
        let d0 = &sky.dots[0];
        let p = pick(&sky, d0.x + 2.0, d0.y + 2.0, 10.0);
        assert_eq!(p, Some(0));
        let p2 = pick(&sky, 0.0, 0.0, 5.0);
        assert_eq!(p2, None);
    }

    #[test]
    fn test_step_right() {
        let items = vec![
            (1_700_000_000, 100, 0, "a", "/home/u"),
            (1_700_000_100, 100, 0, "b", "/home/u"),
            (1_700_000_200, 100, 0, "c", "/home/u"),
        ];
        let sky = layout(&items, 800.0, 600.0, 1_700_000_300, 0, "/home/u");
        let nxt = step(&sky, 0, 1, 0);
        assert!(nxt.is_some());
        let nxt2 = step(&sky, 2, 1, 0);
        assert!(nxt2.is_none());
    }

    #[test]
    fn test_hours_follow_mixed_x() {
        let items = vec![
            (1_700_000_000, 100, 0, "a", "/home/u"),
            (1_700_007_200, 100, 0, "b", "/home/u"),
        ];
        let sky = layout(&items, 1920.0, 1080.0, 1_700_007_200, 0, "/home/u");
        for (x, _) in &sky.hours {
            assert!(*x >= 70.0 - 1e-6 && *x <= 1920.0 - 70.0 + 1e-6);
        }
    }

    #[test]
    fn test_step_left() {
        let items = vec![
            (1_700_000_000, 100, 0, "a", "/home/u"),
            (1_700_000_100, 100, 0, "b", "/home/u"),
        ];
        let sky = layout(&items, 800.0, 600.0, 1_700_000_200, 0, "/home/u");
        let nxt = step(&sky, 1, -1, 0);
        assert_eq!(nxt, Some(0));
    }

    #[test]
    fn test_step_down() {
        let items = vec![
            (1_700_000_000, 100, 0, "a", "/home/u"),
            (1_700_000_100, 100, 0, "b", "/home/v"),
        ];
        let sky = layout(&items, 800.0, 600.0, 1_700_000_200, 0, "/home/u");
        // Different groups -> different bands, so one is below the other.
        let nxt = step(&sky, 0, 0, 1);
        assert!(nxt.is_some());
    }

    #[test]
    fn test_matches() {
        let items = vec![
            (1_700_000_000, 100, 0, "git status", "/home/u/proj"),
            (1_700_000_100, 100, 0, "ls -la", "/home/u/other"),
        ];
        let m = matches(&items, "git");
        assert_eq!(m, vec![true, false]);
        let m2 = matches(&items, "proj");
        assert_eq!(m2, vec![true, false]);
        let m3 = matches(&items, "");
        assert_eq!(m3, vec![true, true]);
        let m4 = matches(&items, "ls other");
        assert_eq!(m4, vec![false, true]);
    }

    #[test]
    fn test_names() {
        let items = vec![
            (1_700_000_000, 100, 0, "a", "/home/u/proj"),
            (1_700_000_100, 100, 0, "b", "/home/u/proj"),
        ];
        let sky = layout(&items, 800.0, 600.0, 1_700_000_200, 0, "/home/u");
        assert_eq!(sky.names.len(), 1);
        assert_eq!(sky.names[0].text, "proj");
    }

    #[test]
    fn test_names_home() {
        let items = vec![
            (1_700_000_000, 100, 0, "a", "/home/u"),
            (1_700_000_100, 100, 0, "b", "/home/u"),
        ];
        let sky = layout(&items, 800.0, 600.0, 1_700_000_200, 0, "/home/u");
        assert_eq!(sky.names.len(), 1);
        assert_eq!(sky.names[0].text, "~");
    }

    #[test]
    fn test_hours_negative_offset() {
        let items = vec![
            (1_700_000_000, 100, 0, "a", "/home/u"),
            (1_700_007_200, 100, 0, "b", "/home/u"),
        ];
        let sky = layout(&items, 1920.0, 1080.0, 1_700_007_200, -7200, "/home/u");
        assert!(!sky.hours.is_empty());
        for (_, label) in &sky.hours {
            assert!(label.ends_with(":00"));
        }
    }

    #[test]
    fn test_no_nan_all_equal() {
        let items = vec![
            (1_700_000_000, 100, 0, "a", "/home/u"),
            (1_700_000_000, 100, 0, "b", "/home/u"),
        ];
        let sky = layout(&items, 800.0, 600.0, 1_700_000_000, 0, "/home/u");
        for d in &sky.dots {
            assert!(!d.x.is_nan() && !d.y.is_nan());
        }
    }

    #[test]
    fn test_no_nan_future() {
        let items = vec![
            (1_700_000_000, 100, 0, "a", "/home/u"),
            (1_700_000_100, 100, 0, "b", "/home/u"),
        ];
        let sky = layout(&items, 800.0, 600.0, 1_600_000_000, 0, "/home/u");
        for d in &sky.dots {
            assert!(!d.x.is_nan() && !d.y.is_nan());
        }
    }

    #[test]
    fn test_max_600() {
        let items = make_items(700, 3);
        let sky = layout(&items, 1920.0, 1080.0, 1_700_100_000, 0, "/home/u");
        assert_eq!(sky.dots.len(), 600);
        assert_eq!(sky.dots[0].i, 100);
        assert_eq!(sky.dots[599].i, 699);
    }

    #[test]
    fn test_lines() {
        let items = vec![
            (1_700_000_000, 100, 0, "a", "/home/u"),
            (1_700_000_100, 100, 0, "b", "/home/u"),
            (1_700_002_000, 100, 0, "c", "/home/u"),
        ];
        let sky = layout(&items, 800.0, 600.0, 1_700_002_100, 0, "/home/u");
        // Gaps 100s and 1900s are both under 90 minutes -> two lines.
        assert_eq!(sky.lines.len(), 2);
        assert_eq!(sky.lines[0], (0, 1));
        assert_eq!(sky.lines[1], (1, 2));
    }

    #[test]
    fn test_lines_gap_over_90_min() {
        let items = vec![
            (1_700_000_000, 100, 0, "a", "/home/u"),
            (1_700_000_100, 100, 0, "b", "/home/u"),
            (1_700_006_000, 100, 0, "c", "/home/u"),
        ];
        let sky = layout(&items, 800.0, 600.0, 1_700_006_100, 0, "/home/u");
        // Second gap 5900s >= 5400 -> no line.
        assert_eq!(sky.lines.len(), 1);
        assert_eq!(sky.lines[0], (0, 1));
    }

    #[test]
    fn test_glow() {
        let items = vec![
            (1_700_000_000, 100, 0, "a", "/home/u"),
            (1_700_000_100, 100, 0, "b", "/home/u"),
        ];
        let sky = layout(&items, 800.0, 600.0, 1_700_000_200, 0, "/home/u");
        assert!((sky.dots[0].glow - 0.35).abs() < 0.01);
        assert!((sky.dots[1].glow - 1.0).abs() < 0.01);
    }
}
