//! Fuzzy matching for the palette and pickers.
//!
//! `score` and `highlight` use a dynamic-programming alignment that rewards
//! runs, word starts, camelCase edges and a match at index 0, and penalises
//! skipped characters between the first and last match (capped at 30) and
//! candidate length. The candidate is capped at 512 characters for scoring;
//! longer candidates are truncated (by character count) before matching.

#[allow(dead_code)] // fuzzy API: used by tests and the palette
const MAX_CANDIDATE_CHARS: usize = 512;
#[allow(dead_code)] // fuzzy API: used by tests and the palette
const MAX_SKIPPED_PENALTY: i32 = 30;
#[allow(dead_code)] // fuzzy API: used by tests and the palette
const NEG: i32 = i32::MIN / 4;

/// A candidate character with its lowercase form and byte range.
#[allow(dead_code)] // fuzzy API: used by tests and the palette
struct CandChar {
    orig: char,
    lower: String,
    byte_start: usize,
    byte_end: usize,
}

#[allow(dead_code)] // fuzzy API: used by tests and the palette
fn cand_chars(s: &str) -> Vec<CandChar> {
    let mut out = Vec::new();
    for (byte_start, ch) in s.char_indices() {
        if out.len() >= MAX_CANDIDATE_CHARS {
            break;
        }
        let lower: String = ch.to_lowercase().collect();
        out.push(CandChar {
            orig: ch,
            lower,
            byte_start,
            byte_end: byte_start + ch.len_utf8(),
        });
    }
    out
}

#[allow(dead_code)] // fuzzy API: used by tests and the palette
fn query_lower(s: &str) -> Vec<String> {
    s.chars()
        .filter(|c| !c.is_whitespace())
        .map(|c| c.to_lowercase().collect::<String>())
        .collect()
}

#[allow(dead_code)] // fuzzy API: used by tests and the palette
fn is_word_start(cands: &[CandChar], j: usize) -> bool {
    if j == 0 {
        return true;
    }
    matches!(cands[j - 1].orig, ' ' | '-' | '_' | '/' | '.' | ':')
}

#[allow(dead_code)] // fuzzy API: used by tests and the palette
fn is_camel_edge(cands: &[CandChar], j: usize) -> bool {
    if j == 0 {
        return false;
    }
    cands[j - 1].orig.is_lowercase() && cands[j].orig.is_uppercase()
}

#[allow(dead_code)] // fuzzy API: used by tests and the palette
fn base_score(cands: &[CandChar], j: usize) -> i32 {
    let mut s = 16;
    if is_word_start(cands, j) {
        s += 20;
    }
    if is_camel_edge(cands, j) {
        s += 12;
    }
    s
}

/// Compute the DP table for all i, j, s. Returns (dp, n, m).
/// dp[i][j][s] = best score for matching q[0..=i] with q[i] at cands[j],
/// where s = min(skipped, 30).
#[allow(dead_code)] // fuzzy API: used by tests and the palette
fn compute_dp(q: &[String], cands: &[CandChar]) -> Vec<Vec<Vec<i32>>> {
    let n = q.len();
    let m = cands.len();
    let mut dp = vec![vec![vec![NEG; 31]; m]; n];

    // i = 0
    for j in 0..m {
        if q[0] == cands[j].lower {
            let mut s = base_score(cands, j);
            if j == 0 {
                s += 30;
            }
            dp[0][j][0] = s;
        }
    }

    for i in 1..n {
        // Prefix maxima for each s': pref[s][k] = max_{k' <= k} dp[i-1][k'][s]
        let mut pref = vec![vec![NEG; m]; 31];
        for s in 0..=30 {
            let mut mx = NEG;
            for k in 0..m {
                if dp[i - 1][k][s] > mx {
                    mx = dp[i - 1][k][s];
                }
                pref[s][k] = mx;
            }
        }

        // Diagonal maxima: diag[d] = max over k, s' with k - s' = d of dp[i-1][k][s']
        // We maintain this incrementally as j increases.
        let offset = 31isize;
        let mut diag = vec![NEG; m + 31 + 1];

        for j in 0..m {
            // Add k = j - 2 to diag (all s')
            if j >= 2 {
                let k = j - 2;
                for s in 0..=30 {
                    let v = dp[i - 1][k][s];
                    if v > NEG {
                        let d = k as isize - s as isize + offset;
                        if d >= 0 && (d as usize) < diag.len() {
                            if v > diag[d as usize] {
                                diag[d as usize] = v;
                            }
                        }
                    }
                }
            }

            if q[i] != cands[j].lower {
                continue;
            }
            let bs = base_score(cands, j);

            // Case k == j - 1 (run)
            if j >= 1 {
                for s in 0..=30 {
                    let v = dp[i - 1][j - 1][s];
                    if v > NEG {
                        let cand = v + bs + 24;
                        if cand > dp[i][j][s] {
                            dp[i][j][s] = cand;
                        }
                    }
                }
            }

            // Case k < j - 1, s < 30: d = j - 1 - s
            for s in 0..30 {
                let d = j as isize - 1 - s as isize + offset;
                if d >= 0 && (d as usize) < diag.len() {
                    let v = diag[d as usize];
                    if v > NEG {
                        let cand = v + bs;
                        if cand > dp[i][j][s] {
                            dp[i][j][s] = cand;
                        }
                    }
                }
            }

            // Case k < j - 1, s == 30: need s' + (j - k - 1) >= 30
            // i.e. k <= j - 31 + s', and k <= j - 2 (k == j - 1 is the run case)
            if j >= 2 {
                for sp in 0..=30 {
                    let k_max = j as isize - 31 + sp as isize;
                    if k_max >= 0 {
                        let k_max = std::cmp::min(k_max as usize, j - 2);
                        let v = pref[sp][k_max];
                        if v > NEG {
                            let cand = v + bs;
                            if cand > dp[i][j][30] {
                                dp[i][j][30] = cand;
                            }
                        }
                    }
                }
            }
        }
    }

    dp
}

/// None when `query` is not a subsequence of `candidate` (case-insensitive, Unicode lowercase).
/// An empty query matches everything with score 0. Higher is better.
/// The candidate is capped at 512 characters for scoring.
#[allow(dead_code)] // fuzzy API: used by tests and the palette
pub fn score(query: &str, candidate: &str) -> Option<i32> {
    let q = query_lower(query);
    if q.is_empty() {
        return Some(0);
    }
    let cands = cand_chars(candidate);
    if q.len() > cands.len() {
        return None;
    }
    let dp = compute_dp(&q, &cands);
    let n = q.len();
    let m = cands.len();

    let mut best = NEG;
    for j in 0..m {
        for s in 0..=30 {
            let v = dp[n - 1][j][s];
            if v > NEG {
                let cand = v - s as i32;
                if cand > best {
                    best = cand;
                }
            }
        }
    }
    if best <= NEG {
        return None;
    }

    // Global bonuses/penalties
    let q_norm: String = query.chars().filter(|c| !c.is_whitespace()).flat_map(|c| c.to_lowercase()).collect();
    let c_norm: String = candidate.chars().filter(|c| !c.is_whitespace()).flat_map(|c| c.to_lowercase()).collect();
    if q_norm == c_norm {
        best += 40;
    }
    let len_penalty = (cands.len() / 4) as i32;
    best -= len_penalty;

    Some(best)
}

/// Byte ranges (start, end) of the matched characters in `candidate`, merged when adjacent,
/// for the SAME alignment that `score` used. Empty for an empty query or no match.
/// The candidate is capped at 512 characters for scoring.
#[allow(dead_code)] // fuzzy API: used by tests and the palette
pub fn highlight(query: &str, candidate: &str) -> Vec<(usize, usize)> {
    let q = query_lower(query);
    if q.is_empty() {
        return Vec::new();
    }
    let cands = cand_chars(candidate);
    if q.len() > cands.len() {
        return Vec::new();
    }
    let dp = compute_dp(&q, &cands);
    let n = q.len();
    let m = cands.len();

    // Find best final state
    let mut best = NEG;
    let mut best_j = 0;
    let mut best_s = 0;
    for j in 0..m {
        for s in 0..=30 {
            let v = dp[n - 1][j][s];
            if v > NEG {
                let cand = v - s as i32;
                if cand > best {
                    best = cand;
                    best_j = j;
                    best_s = s;
                }
            }
        }
    }
    if best <= NEG {
        return Vec::new();
    }

    // Backtrack
    let mut matched = vec![0usize; n];
    let mut j = best_j;
    let mut s = best_s;
    matched[n - 1] = j;

    for i in (1..n).rev() {
        // Find k and s' that produced dp[i][j][s]
        let target = dp[i][j][s];
        let mut found = false;
        // Try k == j - 1 (run)
        if j >= 1 {
            for sp in 0..=30 {
                let v = dp[i - 1][j - 1][sp];
                if v > NEG {
                    let cand = v + base_score(&cands, j) + 24;
                    if cand == target && sp == s {
                        matched[i - 1] = j - 1;
                        j = j - 1;
                        s = sp;
                        found = true;
                        break;
                    }
                }
            }
        }
        if found {
            continue;
        }
        // Try k < j - 1
        for k in (0..j.saturating_sub(1)).rev() {
            for sp in 0..=30 {
                let v = dp[i - 1][k][sp];
                if v > NEG {
                    let skipped = (j - k - 1) as i32;
                    let ns = std::cmp::min(sp as i32 + skipped, 30) as usize;
                    if ns == s {
                        let cand = v + base_score(&cands, j);
                        if cand == target {
                            matched[i - 1] = k;
                            j = k;
                            s = sp;
                            found = true;
                            break;
                        }
                    }
                }
            }
            if found {
                break;
            }
        }
        if !found {
            break;
        }
    }

    // Convert matched indices to byte ranges, merge adjacent
    let mut ranges: Vec<(usize, usize)> = Vec::new();
    for &idx in &matched {
        let start = cands[idx].byte_start;
        let end = cands[idx].byte_end;
        if let Some(last) = ranges.last_mut() {
            if last.1 == start {
                last.1 = end;
                continue;
            }
        }
        ranges.push((start, end));
    }
    ranges
}

/// Indexes into `items` with their scores, best first; ties keep the input order.
#[allow(dead_code)] // fuzzy API: used by tests and the palette
pub fn rank(query: &str, items: &[&str], limit: usize) -> Vec<(usize, i32)> {
    let mut scored: Vec<(usize, i32)> = Vec::new();
    for (i, item) in items.iter().enumerate() {
        if let Some(s) = score(query, item) {
            scored.push((i, s));
        }
    }
    scored.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(&b.0)));
    scored.truncate(limit);
    scored
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_gst_git_status() {
        assert!(score("gst", "git status").unwrap() > score("gst", "get latest").unwrap());
    }

    #[test]
    fn test_ss_split() {
        assert!(score("ss", "Split side by side").is_some());
        assert!(score("ss", "Close pane").is_none());
    }

    #[test]
    fn test_zz_git() {
        assert!(score("zz", "git").is_none());
    }

    #[test]
    fn test_empty_query() {
        assert_eq!(score("", "x"), Some(0));
    }

    #[test]
    fn test_case_insensitive() {
        assert_eq!(score("GIT", "git status"), score("git", "git status"));
    }

    #[test]
    fn test_highlight_gst() {
        assert_eq!(highlight("gst", "git status"), vec![(0, 1), (4, 6)]);
    }

    #[test]
    fn test_highlight_tamil() {
        let h = highlight("வா", "வானம்");
        assert!(!h.is_empty());
        for (start, end) in h {
            assert!(end <= "வானம்".len());
            assert!(start < end);
        }
    }

    #[test]
    fn test_rank_s() {
        let r = rank("s", &["bash", "ssh", "less"], 2);
        assert_eq!(r[0].0, 1); // ssh
    }

    #[test]
    fn test_long_candidate() {
        let long = "a".repeat(2000);
        let mut best = u128::MAX;
        for _ in 0..5 {
            let start = std::time::Instant::now();
            let _ = score("aaa", &long);
            let dt = start.elapsed().as_millis();
            if dt < best {
                best = dt;
            }
        }
        assert!(best < 500, "fastest took {} ms", best);
    }

    // review-fix: length penalty must use the 512-character candidate cap
    #[test]
    fn test_length_penalty_uses_capped_candidate() {
        let long = "a".repeat(2000);
        let capped = "a".repeat(512);
        assert_eq!(score("a", &long), score("a", &capped));
    }

    #[test]
    fn test_spaces_ignored() {
        assert_eq!(score("git st", "git status"), score("gitst", "git status"));
    }

    #[test]
    fn test_exact_match_bonus() {
        let exact = score("git status", "git status").unwrap();
        let partial = score("git", "git status").unwrap();
        assert!(exact > partial);
    }

    #[test]
    fn test_word_start_bonus() {
        let a = score("s", "status").unwrap();
        let b = score("s", "assets").unwrap();
        assert!(a > b);
    }

    #[test]
    fn test_camel_case_bonus() {
        let a = score("b", "fooBar").unwrap();
        let b = score("b", "foobar").unwrap();
        assert!(a > b);
    }

    #[test]
    fn test_run_bonus() {
        let a = score("ab", "ab").unwrap();
        let b = score("ab", "a_b").unwrap();
        assert!(a > b);
    }

    #[test]
    fn test_highlight_empty() {
        assert!(highlight("", "x").is_empty());
        assert!(highlight("zz", "git").is_empty());
    }

    #[test]
    fn test_rank_limit() {
        let r = rank("s", &["bash", "ssh", "less"], 1);
        assert_eq!(r.len(), 1);
    }

    #[test]
    fn test_rank_ties_order() {
        let r = rank("a", &["a", "a", "a"], 3);
        assert_eq!(r[0].0, 0);
        assert_eq!(r[1].0, 1);
        assert_eq!(r[2].0, 2);
    }
}
