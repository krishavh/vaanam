//! Terminal text is full of letters that are longer than one byte, and of half escapes. Every text
//! function of the window gets such lines here. A panic or a freeze in one of them reached the
//! person as a window that closed. More rounds: VAANAM_FUZZ=200 cargo test --release fuzz
//! A failure names the function and the shortest line that breaks it.

use super::*;
use std::collections::BTreeMap;
use std::panic::{catch_unwind, AssertUnwindSafe};

const LINES: &[&str] = &[
    "", " ", "git commit -m \"fix: 2024-05-01 abcdef1234 done\"", "head -5 notes.txt 2>&1 | tail -n 3 > out.txt",
    "ls -la /usr/share/doc && cd ~/work/app", "echo hi > a.txt; rm -rf ./build", "sudo apt install vim=2:9.1", "for i in 1 2 3; do echo $i; done",
    "export DB_PASSWORD=hunter2", "curl -u me:pw https://example.org:8080/a/b?x=1&y=2#z", "mysql -uroot -ppw shop", "docker run -it --rm -p 80:80 img:latest",
    "src/main.rs:12:5: error[E0382]: borrow of moved value: `x`", "  File \"/srv/app/run.py\", line 7, in <module>", "bash: gti: command not found",
    "ls: cannot access 'nope': No such file or directory", "fatal: The current branch dev has no upstream branch.", "ModuleNotFoundError: No module named 'yaml'",
    "error: listen EADDRINUSE: address already in use :::3000", "-rw-r--r-- 1 me me 1.2M May  1 09:30 report final.pdf", "drwxr-xr-x 2 me me 4096 2024-05-01 09:30 .",
    "PID TTY          TIME CMD", " 1234 pts/0    00:00:01 bash", "Filesystem  Size  Used Avail Use% Mounted on", "/dev/sda1    50G   20G   28G  42% /",
    "| name | size |", "|------|------|", "| a | 1.5 GiB |", "id,name,price\n1,\"a, b\",2.50\n2,c,NaN", "{\"a\": [1, 2.5e3, \"x\\u0bb5\", null], \"b\": {\"c\": true}}",
    "[1, {\"k\": \"v\"}, [[]], -0]", "[=====>    ] 45.5% 12/40 ETA 0:03", "Downloading 3.4 MB of 10 MB", "  5 of 17 files", "100%|##########| 7/7 [00:01<00:00]",
    "12 * (3 + 4) / 7", "= 20% of 340", "5 km in miles", "1700000000", "#ff8a5c", "192.0.2.7", "3 days from now", "2024-02-30", "14:30 + 90m", "1e400 - 1", "0/0", "2**70",
    "HISTTIMEFORMAT", ": 1700000000:0;git push", "- cmd: ls -la\n  when: 1700000000", "Host nova atlas *.example.org", "  HostName 192.0.2.4", "alias ll='ls -la'",
    "FOO=bar BAZ=\"q x\" make -j8 all", "echo \"unterminated", "echo 'it''s' $(date +%F) `id` ${HOME:-/x}", "cat <<EOF", "kill port 3000", "who is using port 8080", "open the ember sky",
    "font-family = \"Mono\"", "size = 12.5", "[font]", "background_opacity 0.9", "{\"theme\": \"kolam\", \"font_scale\": 1.2}", "[org/gnome/terminal]\nfont='Mono 12'",
    "## main...origin/main [ahead 1, behind 2]", "1 .M N... 100644 100644 100644 abc def src/a b.rs", "cpu  1 2 3 4 5 6 7 8", "MemAvailable:  123 kB", "  eth0: 1 2 3 4 5 6 7 8 9 10",
    "12 (a) b) S 1 2 3 4 5 6 7 8 9 10 11 12 13 14 15", "Pages free:   1234.", "Mach Virtual Memory Statistics: (page size of 16384 bytes)", " -InternalBattery-0 (id=1)\t87%; discharging; 4:10 remaining",
    "{ sec = 1700000000, usec = 5 } Mon", "en0 1500 <Link#4> aa:bb 1 0 2 3 0 4 0", "  1234   0:01.23 some prog", "3f2a9c1b7d4e   nginx   \"/docker-entry\"   2 hours ago",
    "<pre><font color=\"#ff0000\">a &amp; b</font> <span style=\"background-color:#123\">x</span></pre>", "color0 = \"#1a2b3c\"", "PROMPT_COMMAND", "|0|12|", "1|0|12|ls\\s-la", "2|echo \\\\n",
];
const NASTY: &[&str] = &[
    "\u{b95}\u{bcb}\u{bb2}\u{bae}\u{bcd}", "\u{bb5}\u{bbe}", "\u{b9f}", "\u{1f600}", "\u{1f469}\u{200d}\u{1f467}", "\u{4e2d}", "\u{3000}", "\u{e9}", "e\u{301}", "\u{130}", "\u{1e9e}", "\u{23a}", "\u{212a}",
    "\u{a0}", "\u{85}", "\u{2028}", "\u{202e}", "\u{feff}", "\u{fffd}", "\u{0}", "\u{1b}[31m", "\u{1b}]0;", "\u{1b}", "\u{7}", "\u{8}", "\t", "\r", "\n", "\"", "'", "`", "\\", "$", "%", ":", "/", "~", "=",
    "(", ")", "[", "]", "{", "}", "<", ">", "|", ";", "&", "#", ",", ".", "-", "\u{2500}", "\u{2588}", "0", "9", "99999999999999999999", "1e999", "NaN", " ", "  ", "\u{221e}", "\u{bd}", "\u{660}",
];

struct Rng(u64);
impl Rng {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }
    fn below(&mut self, n: usize) -> usize {
        (self.next() % n.max(1) as u64) as usize
    }
    fn pick<'a>(&mut self, v: &[&'a str]) -> &'a str {
        v[self.below(v.len())]
    }
    fn line(&mut self) -> String {
        let mut c: Vec<char> = self.pick(LINES).chars().collect();
        if self.below(4) == 0 {
            let sep = self.pick(&[" ", "\n", ";", "|", ""]);
            c.extend(sep.chars());
            c.extend(self.pick(LINES).chars());
        }
        for _ in 0..self.below(5) {
            let at = self.below(c.len() + 1);
            match self.below(4) {
                0 => { c.truncate(at); }
                1 if at < c.len() => { c.remove(at); }
                2 if at < c.len() => { let n: Vec<char> = self.pick(NASTY).chars().collect(); c.splice(at..at + 1, n); }
                _ => { let n: Vec<char> = self.pick(NASTY).chars().collect(); c.splice(at..at, n); }
            }
        }
        let s: String = c.into_iter().collect();
        match self.below(12) { 0 => s.to_uppercase(), 1 => s.repeat(3), _ => s }
    }
}

struct Fake;
impl complete::World for Fake {
    fn cwd(&self) -> String { "/srv/\u{b95}\u{bcb}".into() }
    fn home(&self) -> String { "/home/me".into() }
    fn list(&self, _: &str) -> Vec<(String, bool, u64)> { NASTY.iter().enumerate().map(|(i, n)| (format!("a{}b", n), i % 2 == 0, i as u64)).collect() }
    fn read(&self, _: &str) -> Option<String> { Some(LINES.join("\n")) }
    fn commands(&self) -> Vec<String> { ["git", "ls", "cd", "docker", "make", "npm"].iter().map(|s| s.to_string()).collect() }
    fn hosts(&self) -> Vec<String> { vec!["nova".into(), "\u{b95}".into()] }
    fn table(&self, _: &str) -> Option<(Vec<String>, Vec<String>, String)> { Some((vec!["run ".into(), "\u{b95}".into()], vec!["--all".into()], "x".into())) }
    fn vars(&self) -> Vec<String> { vec!["HOME".into()] }
    fn history(&self, _: &str) -> Vec<String> { LINES.iter().map(|s| s.to_string()).collect() }
}

type Call = (&'static str, Box<dyn Fn(&str)>);

fn calls() -> Vec<Call> {
    let mut v: Vec<Call> = Vec::new();
    macro_rules! c { ($n:literal, $f:expr) => { v.push(($n, Box::new($f))) }; }
    let cwd = "/srv/\u{b95}\u{bcb}\u{bb2}";
    let home = "/home/me";
    const NOW: i64 = 1_700_000_000;
    c!("oracle::shape", |s| { oracle::shape(s); });
    c!("oracle::next", move |s| {
        let mut o = oracle::Oracle::new();
        for l in s.lines().chain(["git status", "ls"]) {
            o.learn(1, &oracle::Seen { line: l.into(), cwd: cwd.into(), t: NOW, ok: true });
        }
        let last = oracle::Seen { line: s.into(), cwd: cwd.into(), t: NOW, ok: true };
        o.next(Some(&last), cwd, NOW);
    });
    let engine = RefCell::new({
        let mut e = SuggestEngine::new(None, 4000, None, None);
        for l in LINES { e.remember(l, Some(cwd)); }
        e
    });
    c!("suggest", move |s| {
        let mut e = engine.borrow_mut();
        e.suggest(s, Some("/tmp"), false);
        e.suggest(s, None, true);
        e.is_command(s);
        e.next_word(s);
    });
    c!("links::find", |s| { links::find(s); });
    c!("links::at", |s| { for i in 0..s.len().min(80) + 2 { links::at(s, i); } });
    c!("links::resolve", move |s| { links::resolve(s, cwd, home); });
    c!("calc", |s| { calc::answer(s, NOW, 19800); let _ = calc::eval(s); });
    c!("grab", |s| { let l: Vec<&str> = s.split('\n').collect(); grab::find(&l); });
    c!("progress", |s| { progress::of_line(s); });
    c!("history", |s| { history::is_secret_line(s); history::normalize(s); history::parse_bash(s); history::parse_zsh(s); history::parse_fish(s); });
    c!("complete", |s| { complete::complete(s, &Fake, 50); complete::quote_word(s); });
    c!("nl", |s| { nl::shell_quote(s); nl::quote_path(s); nl::shortcut_request(s); });
    c!("intents", |s| {
        intents::normalize(s);
        let names = vec!["nova".to_string(), "\u{b95}\u{bcb}".to_string()];
        intents::best_match(s, &names, 0.5);
        intents::parse(s, &[("lab".into(), names.clone())], &names, &["ember".to_string()]);
    });
    c!("peek", move |s| {
        peek::is_private(s);
        for i in 0..s.len().min(80) + 2 { peek::candidates(s, i); }
        let rows: Vec<&str> = s.split('\n').collect();
        peek::last_name(&rows, &|n| Some(n.len() % 2 == 0));
    });
    c!("shellmarks", |s| {
        shellmarks::percent_decode(s);
        for cut in 0..s.len().min(60) {
            let mut sc = shellmarks::Scanner::new();
            sc.feed(&s.as_bytes()[..cut]);
            sc.feed(&s.as_bytes()[cut..]);
        }
    });
    c!("ansi", |s| {
        ansi::strip(s); ansi::osc_title(s); ansi::width(s);
        for n in [0, 1, 2, 7, 40] { ansi::truncate(s, n); ansi::tail(s, n, 30); ansi::tail(s, 3, n); }
    });
    c!("recap", move |s| {
        let rows: Vec<recap::Row> = s.lines().enumerate().map(|(i, l)| (NOW - 9000 + i as i64, 5, (i % 2) as i32, l, cwd)).map(|r| r.into()).collect();
        recap::back(&rows, NOW, 19800, home); recap::day(&rows, 19800, home);
    });
    c!("flow", move |s| { flow::sky_for(s, 1, 6000); flow::branch_names_from_packed_refs(s); flow::expand_home(s, home); });
    c!("eta", move |s| {
        eta::interactive(s);
        let past: Vec<eta::Past> = (0..5).map(|i| eta::Past { line: s.into(), cwd: cwd.into(), ms: 6000 + i, exit: 0, t: NOW - i }).collect();
        eta::guess(s, cwd, &past, NOW);
    });
    c!("snippets", |s| {
        snippets::parse(s); snippets::open_line(s); snippets::blanks(s); let _ = snippets::fill(s, &[("x", "\u{b95}")]);
        let one = snippets::from_history_line(s);
        snippets::search(&[one], s, 5);
    });
    c!("postcard", |s| { postcard::file_name(s, "x"); postcard::parse_html(s); });
    c!("lens", |s| {
        for cmd in ["ls -lh", "cat a.csv", "docker ps", "jq ."] {
            match lens::look(cmd, s) {
                Some(lens::View::Table(t)) => {
                    for col in 0..t.head.len() { lens::sort(&t, col, true); lens::sort(&t, col, false); }
                    for q in ["a", "size>5", "\u{b95}", s] { lens::filter(&t, q); }
                }
                Some(lens::View::Tree(n)) => { lens::flatten(&n, &|_| true, 5000); }
                None => {}
            }
        }
    });
    c!("lens::sort", |s| {
        // one column with everything in it, long enough for the check of Rust's sort
        let mut r = Rng(s.len() as u64 * 7919 + 1);
        let cells = ["512", "1.2M", "600K", "NaN", "-", "", "3G", "42%", "00:01:02", "1e999", "\u{b95}1", "2024-05-01", "7", "7 kB"];
        for kind in [lens::Col::Size, lens::Col::Number, lens::Col::Percent, lens::Col::Time, lens::Col::Text] {
            let rows = (0..60).map(|_| vec![r.pick(&cells).to_string()]).collect();
            let t = lens::Table { head: vec!["x".into()], kinds: vec![kind], rows, notes: Vec::new() };
            lens::sort(&t, 0, false); lens::sort(&t, 0, true);
        }
    });
    c!("fixit", move |s| {
        let (line, out) = s.split_once('\n').unwrap_or((s, s));
        for l in [line, "gti status", "cd nope", "ls nope", "npm run dev", "git push"] {
            for exit in [1, 2, 127] { flow::fix_for(l, exit, out, "/tmp", &["git".to_string(), "ls".to_string()]); }
        }
    });
    c!("keymap", |s| { keymap::parse_combo(s); keymap::pretty(s, true); keymap::pretty(s, false); keymap::caps(s, true); keymap::search(s, false, &|_| true); });
    c!("sysinfo", |s| {
        sysinfo::parse_proc_stat(s); sysinfo::parse_meminfo(s); sysinfo::parse_net_dev(s); sysinfo::parse_proc_pid_stat(s); sysinfo::parse_ps_time(s);
        sysinfo::parse_ps_output(s); sysinfo::parse_vm_stat(s); sysinfo::parse_netstat(s); sysinfo::parse_pmset(s); sysinfo::parse_boottime(s);
    });
    c!("session", |s| {
        session::from_json(s); session::trim_scrollback(s, 2, 20); session::redact_scrollback(s); session::strip_restored(s); session::banner_line(s);
    });
    c!("settings", |s| { settings::search(s); settings::default_of(s); });
    c!("importer", |s| {
        importer::parse_gsettings_font(s); importer::parse_ptyxis(s); importer::parse_gnome(s); importer::parse_alacritty(s); importer::parse_kitty(s); importer::parse_foot(s);
        importer::parse_ghostty(s); importer::parse_wezterm(s); importer::parse_konsolerc(s); importer::parse_konsole_profile(s); importer::parse_iterm2(s);
        importer::parse_font_with_size(s); importer::clean_defaults_value(s); importer::apply_patch(s, &serde_json::json!({"font": "x"}), false);
    });
    c!("userkeys", |s| {
        let _ = userkeys::parse_key(s);
        let _ = userkeys::parse_send(s);
        let _ = userkeys::clean_text(s);
        let v = serde_json::json!({"new-tab": s, "own": [{"key": s, "text": s}, {"key": "F5", "send": s}], s: s});
        let _ = userkeys::resolve(&keymap::rows(false), &v, s, s, false);
    });
    c!("importkeys", |s| {
        let _ = importkeys::kitty(s);
        let _ = importkeys::ghostty(s);
        let _ = importkeys::wezterm(s);
        let _ = importkeys::kitty(&format!("map {} send_text all {}", s, s));
        let _ = importkeys::ghostty(&format!("keybind = {}=text:{}", s, s));
        let _ = importkeys::wezterm(&format!("{{ key = '{}', action = act.SendString '{}' }}", s, s));
    });
    c!("gitinfo", |s| { gitinfo::parse_status(s.as_bytes()); gitinfo::parse_status(s.replace('\n', "\0").as_bytes()); });
    c!("projscan", |s| { projscan::scan(&["package.json", "Makefile", "Cargo.toml"], &[("package.json", s), ("Makefile", s), ("Cargo.toml", s)]); });
    c!("dropin", |s| { dropin::quote(s); dropin::clean_text(s); dropin::text_for(&[(s.to_string(), true)], Some(s)); });
    c!("omarchy", |s| { omarchy::parse_colors(s); });
    c!("fuzzy", |s| { for q in ["a", "gs", "\u{b95}", s] { fuzzy::score(q, s); fuzzy::score(s, q); omniview::build_markup(s, &fuzzy::highlight(q, s), "#fff"); fuzzy::rank(q, &[s, "x"], 5); } });
    c!("decide", move |s| {
        for r in [false, true] { decide::decide_run(s, cwd, home, r); decide::decide_paste(s, r); }
        let d = decide::decide_share(s); decide::redact(s, &d); decide::decide_output(s); decide::decide_close(&[s]); decide::decide_json(s);
    });
    c!("alertrules", |s| { alertrules::program(s); });
    c!("starmap", move |s| { let i = [(NOW, 5i64, 0, s, cwd), (NOW + 5, 9000, 1, s, home)]; starmap::layout(&i, 0.0, 0.0, NOW, 0, home); starmap::layout(&i, 900.0, 500.0, NOW, 0, home); starmap::matches(&i, s); });
    c!("shellint", |s| { shellint::parse_pre(s); shellint::parse_post(s); shellint::kind_of(s); });
    c!("gridtext", |s| {
        let _ = gridtext::tidy(s);
        let _ = gridtext::word_chars_for(s);
    });
    c!("scan", |s| {
        for (regex, case, word) in [(false, false, false), (true, false, false), (false, true, false), (false, false, true), (true, true, true)] {
            let opts = scan::Opts { regex, case, word };
            if let Ok(Some(re)) = scan::compile(s, opts) {
                let rows: Vec<(String, bool)> = LINES.iter().map(|l| (l.to_string(), false)).collect();
                scan::find(&rows, 0, &re);
            }
        }
        if let Ok(Some(re)) = scan::compile("a", scan::Opts { regex: false, case: false, word: false }) {
            let rows: Vec<(String, bool)> = s.lines().map(|l| (l.to_string(), false)).collect();
            scan::find(&rows, 0, &re);
        }
    });
    c!("ctlproto", |s| {
        ctlproto::one_line(s, 80);
        let _ = ctlproto::parse(s);
        let put = serde_json::json!({"cmd": "put", "text": s}).to_string();
        if let Ok(ctlproto::Cmd::Put { text, .. }) = ctlproto::parse(&put) {
            for ch in text.chars() {
                let c = ch as u32;
                assert!(
                    !(c < 0x20 || c == 0x7f || (0x80..=0x9f).contains(&c)),
                    "control char in put text"
                );
            }
        }
        let run = serde_json::json!({"cmd": "run", "line": s}).to_string();
        let _ = ctlproto::parse(&run);
        let _ = ctlproto::read_answer(s);
    });
    c!("ctllayout", |s| {
        let _ = ctllayout::parse(s, "/srv", "/home/me");
        let j = serde_json::json!({"tabs": [{"name": s, "cwd": s, "line": s}]}).to_string();
        let _ = ctllayout::parse(&j, "/srv", "/home/me");
    });
    c!("optable", |s| {
        let words: Vec<String> = s.split_whitespace().map(|w| w.to_string()).collect();
        let _ = optable::parse_ctl(&words);
    });
    c!("small", move |s| {
        hud::short_path(s, home, 12); hud::short_path(s, s, 3); tabview::hex_rgb(s); term::trim_link(s); sshpick::parse_line(s); sshpick::glob_match(s, "nova"); sshpick::glob_match("*a?", s);
        for n in 0..6 { tabview::ellipsize_middle(s, n); extras::cut_chars(s, n); extras::last_chars(s, n); }
        extras::completion_edit(s, "\u{b95}\u{bcb}"); extras::completion_edit("\u{b95}", s); extras::full_path(s, cwd, home);
        script_name(s);
    });
    v
}

#[test]
fn fuzz_no_text_ends_the_window() {
    let rounds: usize = std::env::var("VAANAM_FUZZ").ok().and_then(|v| v.parse().ok()).unwrap_or(3);
    let mut rng = Rng(0x5eed_0bad_cafe_f00d);
    let mut lines: Vec<String> = LINES.iter().chain(NASTY).map(|s| s.to_string()).collect();
    // every nasty piece right after a digit, a quote, a redirect and a two-letter command
    for n in NASTY { for p in ["5 ", "2024-", "3", "> ", "\"", "ls ", ""] { lines.push(format!("{}{}ls", p, n)); lines.push(format!("{} a", n.repeat(2))); } }
    for _ in 0..rounds * 100 { let l = rng.line(); lines.push(l); }
    let calls = calls();
    let mut bad: BTreeMap<String, String> = BTreeMap::new();
    let old = std::panic::take_hook();
    let said = std::sync::Arc::new(std::sync::Mutex::new(String::new()));
    let said_h = said.clone();
    let me = std::thread::current().id();
    std::panic::set_hook(Box::new(move |i| if std::thread::current().id() == me { *said_h.lock().unwrap() = i.to_string(); }));
    for l in &lines {
        for (name, f) in &calls {
            let t = std::time::Instant::now();
            let ok = catch_unwind(AssertUnwindSafe(|| f(l))).is_ok();
            let what = if !ok { said.lock().unwrap().lines().take(2).collect::<Vec<_>>().join(" ") }
                else if t.elapsed().as_millis() > 400 { "slow".to_string() } else { continue };
            let what = what.chars().take(170).collect::<String>();
            let place = what.split(": ").next().unwrap_or("").to_string();
            let e = bad.entry(format!("{} {}", name, place)).or_insert_with(|| format!("{:?} -> {}", l, what));
            if l.len() < 40 && e.len() > 260 { *e = format!("{:?} -> {}", l, what); }
        }
    }
    std::panic::set_hook(old);
    assert!(bad.is_empty(), "{} problems:\n{}", bad.len(), bad.iter().map(|(k, v)| format!("{} | {}", k, v)).collect::<Vec<_>>().join("\n"));
}

/// Long lines and long texts: no parser of the window thread may freeze it.
#[test]
fn fuzz_long_text_is_fast() {
    let mut slow = Vec::new();
    let texts: Vec<String> = ["a", "/", "\"", "(", "[", "\u{b95}", "1", "a ", "x=", "../", "1:", "<b>", "\\", "$(", "a,", "{\"a\":"].iter().map(|p| p.repeat(20_000 / p.len())).collect();
    for (name, f) in calls() {
        // these loop over many positions of one line on purpose, or run many commands per call
        if ["links::at", "peek", "shellmarks", "fixit"].contains(&name) { continue; }
        for t in &texts {
            let at = std::time::Instant::now();
            let ok = catch_unwind(AssertUnwindSafe(|| f(t))).is_ok();
            let ms = at.elapsed().as_millis();
            if !ok || ms > 700 { slow.push(format!("{} {:?}... {} ms ok={}", name, t.chars().take(6).collect::<String>(), ms, ok)); }
        }
    }
    assert!(slow.is_empty(), "{}", slow.join("\n"));
}
