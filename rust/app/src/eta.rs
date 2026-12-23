//! Expected duration of a command from past runs (pure logic, no GTK).

#[allow(dead_code)] // wired into the window later
#[derive(Debug, Clone, PartialEq)]
pub struct Past {
    pub line: String,
    pub cwd: String,
    pub ms: i64,
    pub exit: i32,
    pub t: i64,
}

#[allow(dead_code)]
#[derive(Debug, Clone, PartialEq)]
pub struct Guess {
    pub ms: i64,
    pub sure: f64,
    pub n: usize,
}

const MIN_MS: i64 = 3000;
const HALF_LIFE_S: f64 = 14.0 * 86400.0;

fn tokens(line: &str) -> Vec<&str> {
    line.split_whitespace().collect()
}

fn same_tokens(a: &[&str], b: &str) -> bool {
    a.iter().copied().eq(b.split_whitespace())
}

fn recency(t: i64, now: i64) -> f64 {
    let age = (now - t).max(0) as f64;
    0.5f64.powf(age / HALF_LIFE_S)
}

fn skip_prefixes(toks: &[&str]) -> usize {
    let mut i = 0;
    while i < toks.len() {
        let t = toks[i];
        if t == "sudo" {
            i += 1;
            while i < toks.len() && toks[i].starts_with('-') {
                let f = toks[i];
                i += 1;
                if matches!(
                    f,
                    "-u" | "-g" | "-h" | "-p" | "-C" | "-T" | "-r" | "-t" | "-U"
                        | "--user" | "--group" | "--host" | "--prompt"
                ) && i < toks.len()
                {
                    i += 1;
                }
            }
            continue;
        }
        if t == "env" {
            i += 1;
            while i < toks.len() && (toks[i].starts_with('-') || toks[i].contains('=')) {
                let f = toks[i];
                i += 1;
                if (f == "-u" || f == "--unset") && i < toks.len() {
                    i += 1;
                }
            }
            continue;
        }
        if t.contains('=') && !t.starts_with('-') {
            let key = t.split('=').next().unwrap_or("");
            if !key.is_empty()
                && key.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
            {
                i += 1;
                continue;
            }
        }
        break;
    }
    i
}

/// True when the command opens a full-screen or interactive program.
#[allow(dead_code)]
pub fn interactive(line: &str) -> bool {
    let toks = tokens(line);
    if toks.is_empty() {
        return false;
    }
    let i = skip_prefixes(&toks);
    if i >= toks.len() {
        return false;
    }
    let prog = toks[i];
    let base = prog.rsplit('/').next().unwrap_or(prog);
    let args = &toks[i + 1..];
    match base {
        "vim" | "vi" | "nvim" | "nano" | "emacs" | "pico" | "micro" | "less" | "more"
        | "most" | "man" | "top" | "htop" | "btop" | "ssh" | "mosh" | "tmux" | "screen"
        | "mysql" | "psql" | "sqlite3" | "watch" | "claude" | "codex" | "irb" | "ghci"
        | "lua" | "R" | "bc" | "fzf" | "ranger" | "nnn" | "mc" | "alsamixer" | "nmtui"
        | "tig" | "lazygit" | "gitui" | "mutt" | "neomutt" | "weechat" | "irssi" => true,
        "tail" => args.iter().any(|a| {
            *a == "-f"
                || *a == "-F"
                || *a == "--follow"
                || a.starts_with("--follow=")
                || (a.starts_with("-f") && a.len() > 1)
                || (a.starts_with("-F") && a.len() > 1)
        }),
        "python" | "python3" | "node" | "ruby" | "perl" | "php" => {
            let mut has_code = false;
            for a in args {
                if *a == "-c" || *a == "-m" || *a == "-e" || *a == "--eval" {
                    has_code = true;
                    break;
                }
                if !a.starts_with('-') {
                    has_code = true;
                    break;
                }
            }
            !has_code
        }
        "git" => {
            if args.is_empty() {
                return false;
            }
            match args[0] {
                "rebase" => args.iter().any(|a| *a == "-i" || *a == "--interactive"),
                "add" => args.iter().any(|a| *a == "-p" || *a == "--patch"),
                "commit" => !args.iter().any(|a| {
                    *a == "-m" || *a == "--message" || a.starts_with("--message=")
                }),
                "mergetool" | "difftool" => true,
                _ => false,
            }
        }
        _ => false,
    }
}

fn program_sub(line: &str) -> Option<(&str, &str)> {
    let toks = tokens(line);
    if toks.len() >= 2 {
        Some((toks[0], toks[1]))
    } else {
        None
    }
}

fn program_only(line: &str) -> Option<&str> {
    let toks = tokens(line);
    toks.first().copied()
}

fn quantile(sorted: &[i64], q: f64) -> f64 {
    let n = sorted.len();
    if n == 0 {
        return 0.0;
    }
    let pos = q * (n as f64 - 1.0);
    let lo = pos.floor() as usize;
    let hi = pos.ceil() as usize;
    if lo == hi {
        sorted[lo] as f64
    } else {
        let frac = pos - lo as f64;
        sorted[lo] as f64 * (1.0 - frac) + sorted[hi] as f64 * frac
    }
}

fn sure_of(n: usize, sorted: &[i64], median: f64) -> f64 {
    if n < 2 || median <= 0.0 {
        return 0.0;
    }
    let q1 = quantile(sorted, 0.25);
    let q3 = quantile(sorted, 0.75);
    let spread = ((q3 - q1) / median).max(0.0);
    let count_part = 1.0 - 0.5f64.powi((n as i32 - 1).max(0));
    let spread_part = (-spread).exp();
    (count_part * spread_part).clamp(0.0, 0.97)
}

/// Expected time of `line` in `cwd`. None when there is not enough: at least 2 runs
/// that worked (exit 0) and took 3 s or longer.
#[allow(dead_code)]
pub fn guess(line: &str, cwd: &str, past: &[Past], now: i64) -> Option<Guess> {
    if interactive(line) {
        return None;
    }
    let q_toks = tokens(line);
    if q_toks.is_empty() {
        return None;
    }

    let mut same_line: Vec<(i64, f64)> = Vec::new();
    let mut same_line_other: Vec<(i64, f64)> = Vec::new();
    let mut prog_sub: Vec<(i64, f64)> = Vec::new();

    let q_ps = program_sub(line);
    let q_prog = program_only(line);

    for p in past {
        if p.exit != 0 || p.ms < MIN_MS {
            continue;
        }
        if same_tokens(&q_toks, &p.line) {
            let w = recency(p.t, now);
            if p.cwd == cwd {
                same_line.push((p.ms, w));
            } else {
                same_line_other.push((p.ms, w * 0.4));
            }
            continue;
        }
        if p.cwd != cwd {
            continue;
        }
        if let Some((qp, qs)) = q_ps {
            if let Some((pp, ps)) = program_sub(&p.line) {
                if qp == pp && qs == ps {
                    prog_sub.push((p.ms, recency(p.t, now) * 0.25));
                }
            }
        } else if let Some(qp) = q_prog {
            if let Some(pp) = program_only(&p.line) {
                if qp == pp {
                    prog_sub.push((p.ms, recency(p.t, now) * 0.25));
                }
            }
        }
    }

    let mut used: Vec<(i64, f64)> = if !same_line.is_empty() || !same_line_other.is_empty() {
        same_line.extend(same_line_other);
        same_line
    } else {
        prog_sub
    };

    if used.len() < 2 {
        return None;
    }

    used.sort_by_key(|x| x.0);
    let total: f64 = used.iter().map(|x| x.1).sum();
    if total <= 0.0 {
        return None;
    }
    let half = total / 2.0;
    let mut acc = 0.0;
    let mut median = used[0].0;
    for (ms, w) in &used {
        acc += *w;
        if acc >= half {
            median = *ms;
            break;
        }
    }

    let sorted: Vec<i64> = used.iter().map(|x| x.0).collect();
    let sure = sure_of(used.len(), &sorted, median as f64);
    Some(Guess {
        ms: median,
        sure,
        n: used.len(),
    })
}

/// Progress for the picture: linear up to 85 % at 0.9 x the expected time, then
/// slows down and approaches 97 % but never reaches 1. None when sure < 0.35.
#[allow(dead_code)]
pub fn progress(elapsed_ms: i64, g: &Guess) -> Option<f32> {
    if g.sure < 0.35 || g.ms <= 0 {
        return None;
    }
    let e = elapsed_ms.max(0) as f64;
    let m = g.ms as f64;
    let knee = 0.9 * m;
    let p = if e <= knee {
        0.85 * (e / knee)
    } else {
        let over = e - knee;
        let tau = 0.5 * m;
        0.85 + 0.12 * (1.0 - (-over / tau).exp())
    };
    Some(p.clamp(0.0, 0.97) as f32)
}

/// "about 40 s left", "about 3 min left", "any moment now" (over 90 % of the time),
/// "longer than usual" (over 1.5 x), None in the first 2 s.
#[allow(dead_code)]
pub fn left_words(elapsed_ms: i64, g: &Guess) -> Option<String> {
    if g.ms <= 0 {
        return None;
    }
    let e = elapsed_ms.max(0);
    if e < 2000 {
        return None;
    }
    if e as f64 > 1.5 * g.ms as f64 {
        return Some("longer than usual".to_string());
    }
    if e as f64 > 0.9 * g.ms as f64 {
        return Some("any moment now".to_string());
    }
    let rem_s = (g.ms - e) as f64 / 1000.0;
    if rem_s < 60.0 {
        let rounded = ((rem_s / 5.0).round() * 5.0).max(5.0) as i64;
        Some(format!("about {} s left", rounded))
    } else {
        let mins = (rem_s / 60.0).round().max(1.0) as i64;
        Some(format!("about {} min left", mins))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn p(line: &str, cwd: &str, ms: i64, exit: i32, t: i64) -> Past {
        Past {
            line: line.to_string(),
            cwd: cwd.to_string(),
            ms,
            exit,
            t,
        }
    }

    const NOW: i64 = 1_800_000_000;

    #[test]
    fn interactive_list() {
        assert!(interactive("vim foo.rs"));
        assert!(interactive("nano"));
        assert!(interactive("less /etc/passwd"));
        assert!(interactive("man ls"));
        assert!(interactive("top"));
        assert!(interactive("htop"));
        assert!(interactive("ssh host"));
        assert!(interactive("tmux new"));
        assert!(interactive("screen -r"));
        assert!(interactive("mysql"));
        assert!(interactive("psql"));
        assert!(interactive("watch ls"));
        assert!(interactive("tail -f log"));
        assert!(interactive("claude"));
        assert!(interactive("codex"));
    }

    #[test]
    fn interactive_python_node() {
        assert!(interactive("python"));
        assert!(interactive("python3"));
        assert!(interactive("node"));
        assert!(!interactive("python script.py"));
        assert!(!interactive("python3 -c 'print(1)'"));
        assert!(!interactive("node app.js"));
        assert!(!interactive("node -e 'console.log(1)'"));
    }

    #[test]
    fn interactive_look_past_sudo_env() {
        assert!(interactive("sudo vim /etc/hosts"));
        assert!(interactive("sudo -u root nano"));
        assert!(interactive("env FOO=1 vim x"));
        assert!(interactive("FOO=1 BAR=2 htop"));
        assert!(!interactive("sudo apt update"));
        assert!(!interactive("env FOO=1 cargo build"));
    }

    #[test]
    fn interactive_tail_variants() {
        assert!(interactive("tail -f /var/log/syslog"));
        assert!(interactive("tail -F log"));
        assert!(interactive("tail --follow=name log"));
        assert!(!interactive("tail -n 20 log"));
        assert!(!interactive("tail log"));
    }

    #[test]
    fn interactive_git() {
        assert!(interactive("git rebase -i HEAD~3"));
        assert!(interactive("git add -p"));
        assert!(interactive("git commit"));
        assert!(!interactive("git commit -m 'x'"));
        assert!(!interactive("git status"));
    }

    #[test]
    fn interactive_plain_commands() {
        assert!(!interactive("cargo build"));
        assert!(!interactive("make test"));
        assert!(!interactive("ls -la"));
        assert!(!interactive(""));
    }

    #[test]
    fn guess_needs_two_runs() {
        let past = vec![p("cargo build", "/p", 40000, 0, NOW - 100)];
        assert!(guess("cargo build", "/p", &past, NOW).is_none());
    }

    #[test]
    fn guess_ignores_failed_and_short() {
        let past = vec![
            p("cargo build", "/p", 40000, 0, NOW - 100),
            p("cargo build", "/p", 41000, 1, NOW - 200),
            p("cargo build", "/p", 2000, 0, NOW - 300),
        ];
        assert!(guess("cargo build", "/p", &past, NOW).is_none());
    }

    #[test]
    fn guess_basic_median() {
        let past = vec![
            p("cargo build", "/p", 40000, 0, NOW - 100),
            p("cargo build", "/p", 42000, 0, NOW - 200),
            p("cargo build", "/p", 44000, 0, NOW - 300),
        ];
        let g = guess("cargo build", "/p", &past, NOW).unwrap();
        assert_eq!(g.ms, 42000);
        assert_eq!(g.n, 3);
        assert!(g.sure > 0.5);
    }

    #[test]
    fn guess_whitespace_folded() {
        let past = vec![
            p("cargo   build", "/p", 40000, 0, NOW - 100),
            p("cargo build", "/p", 42000, 0, NOW - 200),
        ];
        let g = guess("cargo\tbuild", "/p", &past, NOW).unwrap();
        assert_eq!(g.n, 2);
    }

    #[test]
    fn guess_other_cwd_weaker() {
        let past = vec![
            p("cargo build", "/other", 40000, 0, NOW - 100),
            p("cargo build", "/other", 42000, 0, NOW - 200),
        ];
        let g = guess("cargo build", "/p", &past, NOW).unwrap();
        assert_eq!(g.n, 2);
        assert_eq!(g.ms, 40000);
    }

    #[test]
    fn guess_same_line_beats_prog_sub() {
        let past = vec![
            p("cargo build", "/p", 40000, 0, NOW - 100),
            p("cargo build", "/p", 42000, 0, NOW - 200),
            p("cargo build --release", "/p", 90000, 0, NOW - 300),
            p("cargo build --release", "/p", 92000, 0, NOW - 400),
        ];
        let g = guess("cargo build", "/p", &past, NOW).unwrap();
        assert_eq!(g.ms, 40000);
        assert_eq!(g.n, 2);
    }

    #[test]
    fn guess_prog_sub_fallback() {
        let past = vec![
            p("cargo build --release", "/p", 90000, 0, NOW - 100),
            p("cargo build --release", "/p", 92000, 0, NOW - 200),
        ];
        let g = guess("cargo build", "/p", &past, NOW).unwrap();
        assert_eq!(g.ms, 90000);
        assert_eq!(g.n, 2);
    }

    #[test]
    fn guess_prog_sub_other_cwd_ignored() {
        let past = vec![
            p("cargo build --release", "/other", 90000, 0, NOW - 100),
            p("cargo build --release", "/other", 92000, 0, NOW - 200),
        ];
        assert!(guess("cargo build", "/p", &past, NOW).is_none());
    }

    #[test]
    fn guess_interactive_none() {
        let past = vec![
            p("vim foo", "/p", 40000, 0, NOW - 100),
            p("vim foo", "/p", 42000, 0, NOW - 200),
        ];
        assert!(guess("vim foo", "/p", &past, NOW).is_none());
    }

    #[test]
    fn guess_recency_weights() {
        let old = vec![
            p("make test", "/p", 10000, 0, NOW - 60 * 86400),
            p("make test", "/p", 10000, 0, NOW - 60 * 86400),
            p("make test", "/p", 100000, 0, NOW - 10),
            p("make test", "/p", 100000, 0, NOW - 20),
        ];
        let g = guess("make test", "/p", &old, NOW).unwrap();
        assert_eq!(g.ms, 100000);
    }

    #[test]
    fn guess_future_timestamp_no_panic() {
        let past = vec![
            p("make test", "/p", 40000, 0, NOW + 1000),
            p("make test", "/p", 42000, 0, NOW + 2000),
        ];
        let g = guess("make test", "/p", &past, NOW).unwrap();
        assert_eq!(g.n, 2);
    }

    #[test]
    fn guess_zero_ms_no_panic() {
        let past = vec![
            p("make test", "/p", 0, 0, NOW),
            p("make test", "/p", -5, 0, NOW),
        ];
        assert!(guess("make test", "/p", &past, NOW).is_none());
    }

    #[test]
    fn sure_two_even_about_half() {
        let past = vec![
            p("make test", "/p", 40000, 0, NOW - 100),
            p("make test", "/p", 40100, 0, NOW - 200),
        ];
        let g = guess("make test", "/p", &past, NOW).unwrap();
        assert!((g.sure - 0.5).abs() < 0.05, "sure={}", g.sure);
    }

    #[test]
    fn sure_five_even_high() {
        let past = vec![
            p("make test", "/p", 40000, 0, NOW - 100),
            p("make test", "/p", 40100, 0, NOW - 200),
            p("make test", "/p", 40200, 0, NOW - 300),
            p("make test", "/p", 40300, 0, NOW - 400),
            p("make test", "/p", 40400, 0, NOW - 500),
        ];
        let g = guess("make test", "/p", &past, NOW).unwrap();
        assert!(g.sure > 0.85, "sure={}", g.sure);
    }

    #[test]
    fn sure_wild_spread_low() {
        let past = vec![
            p("make test", "/p", 5000, 0, NOW - 100),
            p("make test", "/p", 300000, 0, NOW - 200),
        ];
        let g = guess("make test", "/p", &past, NOW).unwrap();
        assert!(g.sure < 0.3, "sure={}", g.sure);
    }

    #[test]
    fn progress_none_when_unsure() {
        let g = Guess {
            ms: 40000,
            sure: 0.2,
            n: 2,
        };
        assert!(progress(1000, &g).is_none());
    }

    #[test]
    fn progress_linear_then_slow() {
        let g = Guess {
            ms: 40000,
            sure: 0.9,
            n: 5,
        };
        let p0 = progress(0, &g).unwrap();
        assert!(p0.abs() < 1e-6);
        let p_half = progress(18000, &g).unwrap();
        assert!((p_half - 0.425).abs() < 0.01, "p={}", p_half);
        let p_knee = progress(36000, &g).unwrap();
        assert!((p_knee - 0.85).abs() < 0.01, "p={}", p_knee);
        let p_late = progress(80000, &g).unwrap();
        assert!(p_late > 0.85 && p_late <= 0.97, "p={}", p_late);
        let p_huge = progress(10_000_000, &g).unwrap();
        assert!(p_huge <= 0.97, "p={}", p_huge);
    }

    #[test]
    fn left_words_first_two_seconds_none() {
        let g = Guess {
            ms: 40000,
            sure: 0.9,
            n: 5,
        };
        assert!(left_words(0, &g).is_none());
        assert!(left_words(1999, &g).is_none());
        assert!(left_words(2000, &g).is_some());
    }

    #[test]
    fn left_words_phrases() {
        let g = Guess {
            ms: 40000,
            sure: 0.9,
            n: 5,
        };
        assert_eq!(left_words(5000, &g).unwrap(), "about 35 s left");
        assert_eq!(left_words(37000, &g).unwrap(), "any moment now");
        assert_eq!(left_words(70000, &g).unwrap(), "longer than usual");
        let g2 = Guess {
            ms: 180000,
            sure: 0.9,
            n: 5,
        };
        assert_eq!(left_words(5000, &g2).unwrap(), "about 3 min left");
    }

    #[test]
    fn left_words_zero_ms_no_panic() {
        let g = Guess {
            ms: 0,
            sure: 0.9,
            n: 2,
        };
        assert!(left_words(5000, &g).is_none());
    }

    #[test]
    fn four_thousand_entries_fast() {
        let mut past = Vec::with_capacity(4000);
        for i in 0..4000 {
            past.push(p(
                if i % 2 == 0 { "cargo build" } else { "make test" },
                if i % 3 == 0 { "/p" } else { "/q" },
                40000 + (i as i64 % 7) * 100,
                0,
                NOW - i as i64 * 60,
            ));
        }
        let mut best = u128::MAX;
        for _ in 0..5 {
            let t0 = std::time::Instant::now();
            let g = guess("cargo build", "/p", &past, NOW);
            let dt = t0.elapsed().as_millis();
            assert!(g.is_some());
            if dt < best {
                best = dt;
            }
        }
        // The debug build is slow; the real limit is for the release build.
        assert!(best < if cfg!(debug_assertions) { 20 } else { 2 }, "fastest took {} ms", best);
    }
}
