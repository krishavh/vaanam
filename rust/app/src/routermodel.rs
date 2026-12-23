//! Client for the on-device router model helper (`vaanam-router --serve`).

use std::env;
use std::fs;
use std::io::{BufRead, BufReader, Write};
use std::os::unix::fs::PermissionsExt;
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, ChildStdout, Command, Stdio};
use std::sync::{mpsc, Arc, Condvar, Mutex, MutexGuard, OnceLock};
use std::thread;
use std::time::{Duration, Instant};

const MAX_TEXT: usize = 400;
const MAX_LINE: usize = 1024 * 1024;
const START_TIMEOUT: Duration = Duration::from_secs(20);
const CLOSE_GRACE: Duration = Duration::from_millis(300);

fn clean_text(text: &str) -> String {
    let mut out = String::new();
    let mut n = 0usize;
    for ch in text.chars() {
        if n >= MAX_TEXT {
            break;
        }
        let c = ch as u32;
        if c < 32 || c == 127 {
            out.push(' ');
        } else {
            out.push(ch);
        }
        n += 1;
    }
    out
}

fn is_executable(p: &Path) -> bool {
    match fs::metadata(p) {
        Ok(m) => m.is_file() && (m.permissions().mode() & 0o111 != 0),
        Err(_) => false,
    }
}

/// The source folder, for a run from the project. A package sets VAANAM_SRC_DIR to a fixed absolute folder (never a relative one: it would be looked up in the folder of the user), so that the
/// folder names of the build machine are not in the program.
pub const SRC_DIR: &str = match option_env!("VAANAM_SRC_DIR") {
    Some(d) => d,
    None => env!("CARGO_MANIFEST_DIR"),
};

fn repo_binary() -> PathBuf {
    PathBuf::from(SRC_DIR)
        .join("..")
        .join("router")
        .join("target")
        .join("release")
        .join("vaanam-router")
}

fn repo_model() -> PathBuf {
    PathBuf::from(SRC_DIR)
        .join("..")
        .join("..")
        .join("router")
        .join("out")
        .join("final")
}

/// (binary, model_dir) when both exist.
pub fn find() -> Option<(PathBuf, PathBuf)> {
    let env_fn = |k: &str| env::var(k).ok();
    let home = env::var("HOME")
        .ok()
        .filter(|s| !s.is_empty())
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("/"));
    let exe_dir = env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(|d| d.to_path_buf()));
    find_with(&env_fn, &home, exe_dir.as_deref())
}

/// Same search order as the Python `find()`, plus the app bundle next to the exe.
pub fn find_with(
    env: &dyn Fn(&str) -> Option<String>,
    home: &Path,
    exe_dir: Option<&Path>,
) -> Option<(PathBuf, PathBuf)> {
    let repo_bin = repo_binary();
    let repo_model = repo_model();
    find_in(env, home, exe_dir, Some(&repo_bin), Some(&repo_model))
}

/// Search order with an explicit repository fallback.
pub fn find_in(
    env: &dyn Fn(&str) -> Option<String>,
    home: &Path,
    exe_dir: Option<&Path>,
    repo_bin: Option<&Path>,
    repo_model: Option<&Path>,
) -> Option<(PathBuf, PathBuf)> {
    let data_home = env("XDG_DATA_HOME")
        .filter(|s| !s.is_empty())
        .map(PathBuf::from)
        .unwrap_or_else(|| home.join(".local").join("share"));
    let data = data_home.join("vaanam");

    let binary = match env("VAANAM_ROUTER_BIN").filter(|s| !s.is_empty()) {
        Some(v) => PathBuf::from(v),
        None => {
            let cand = data.join("bin").join("vaanam-router");
            if is_executable(&cand) {
                cand
            } else if let Some(d) = exe_dir {
                let c2 = d.join("vaanam-router");
                if is_executable(&c2) {
                    c2
                } else {
                    match repo_bin {
                        Some(p) => p.to_path_buf(),
                        None => return None,
                    }
                }
            } else {
                match repo_bin {
                    Some(p) => p.to_path_buf(),
                    None => return None,
                }
            }
        }
    };

    let model_dir = match env("VAANAM_ROUTER_MODEL").filter(|s| !s.is_empty()) {
        Some(v) => PathBuf::from(v),
        None => {
            let cand = data.join("models").join("router");
            if cand.is_dir() {
                cand
            } else if let Some(d) = exe_dir {
                let c2 = d
                    .join("..")
                    .join("share")
                    .join("vaanam")
                    .join("models")
                    .join("router");
                if c2.is_dir() {
                    c2
                } else {
                    match repo_model {
                        Some(p) => p.to_path_buf(),
                        None => return None,
                    }
                }
            } else {
                match repo_model {
                    Some(p) => p.to_path_buf(),
                    None => return None,
                }
            }
        }
    };

    if !is_executable(&binary) || !model_dir.is_dir() {
        return None;
    }
    Some((binary, model_dir))
}

struct IdleState {
    generation: u64,
    closed: bool,
}

struct Inner {
    binary: PathBuf,
    model_dir: PathBuf,
    idle_seconds: f64,
    child: Option<Child>,
    stdin: Option<ChildStdin>,
    rx: Option<mpsc::Receiver<String>>,
    last_ask: Instant,
    asks: u64,
    answers: u64,
    starts: u64,
    timeouts: u64,
    last_ms: Option<f64>,
    load_ms: Option<f64>,
    restarts: u64,
    started_once: bool,
    closed: bool,
}

pub struct ModelRouter {
    inner: Arc<Mutex<Inner>>,
    idle: Arc<(Mutex<IdleState>, Condvar)>,
    watcher: Mutex<Option<thread::JoinHandle<()>>>,
    ask_lock: Mutex<()>,
}

fn lock_inner(m: &Mutex<Inner>) -> MutexGuard<'_, Inner> {
    match m.lock() {
        Ok(g) => g,
        Err(p) => p.into_inner(),
    }
}

fn lock_idle(m: &Mutex<IdleState>) -> MutexGuard<'_, IdleState> {
    match m.lock() {
        Ok(g) => g,
        Err(p) => p.into_inner(),
    }
}

fn lock_watcher(
    m: &Mutex<Option<thread::JoinHandle<()>>>,
) -> MutexGuard<'_, Option<thread::JoinHandle<()>>> {
    match m.lock() {
        Ok(g) => g,
        Err(p) => p.into_inner(),
    }
}

fn spawn_reader(stdout: ChildStdout) -> mpsc::Receiver<String> {
    let (tx, rx) = mpsc::channel();
    let _ = thread::Builder::new()
        .name("vaanam-router-reader".into())
        .spawn(move || {
            let mut reader = BufReader::new(stdout);
            let mut buf: Vec<u8> = Vec::new();
            loop {
                buf.clear();
                match reader.read_until(b'\n', &mut buf) {
                    Ok(0) => break,
                    Ok(_) => {
                        if buf.len() > MAX_LINE {
                            break;
                        }
                        let line = String::from_utf8_lossy(&buf)
                            .trim_end_matches(['\r', '\n'])
                            .to_string();
                        if tx.send(line).is_err() {
                            break;
                        }
                    }
                    Err(_) => break,
                }
            }
        });
    rx
}

fn is_running(inner: &mut Inner) -> bool {
    match inner.child.as_mut() {
        Some(c) => match c.try_wait() {
            Ok(Some(_)) => false,
            Ok(None) => true,
            Err(_) => false,
        },
        None => false,
    }
}

fn kill_child(inner: &mut Inner, grace: Duration) {
    if let Some(mut stdin) = inner.stdin.take() {
        let _ = stdin.flush();
        drop(stdin);
    }
    inner.rx = None;
    let mut child = match inner.child.take() {
        Some(c) => c,
        None => return,
    };
    if !grace.is_zero() {
        let deadline = Instant::now() + grace;
        loop {
            match child.try_wait() {
                Ok(Some(_)) => return,
                Ok(None) => {
                    if Instant::now() >= deadline {
                        break;
                    }
                    thread::sleep(Duration::from_millis(10));
                }
                Err(_) => break,
            }
        }
    }
    let _ = child.kill();
    let _ = child.wait();
}

fn spawn_retry(cmd: &mut std::process::Command) -> std::io::Result<std::process::Child> {
    let mut attempt = 0;
    loop {
        match cmd.spawn() {
            Ok(c) => return Ok(c),
            Err(e) => {
                if e.raw_os_error() != Some(26) || attempt >= 4 {
                    return Err(e);
                }
                attempt += 1;
                thread::sleep(Duration::from_millis(30));
            }
        }
    }
}

fn start_locked(inner: &mut Inner) -> bool {
    if is_running(inner) {
        return true;
    }
    kill_child(inner, Duration::ZERO);
    inner.rx = None;
    inner.stdin = None;

    let mut cmd = Command::new(&inner.binary);
    cmd.arg("--serve")
        .arg("--model")
        .arg(&inner.model_dir)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
    cmd.process_group(0);

    let mut child = match spawn_retry(&mut cmd) {
        Ok(c) => c,
        Err(e) => {
            eprintln!("vaanam: router model start failed: {}", e);
            return false;
        }
    };
    let stdin = child.stdin.take();
    let stdout = child.stdout.take();
    inner.child = Some(child);
    inner.stdin = stdin;
    inner.rx = stdout.map(spawn_reader);
    if inner.started_once {
        inner.restarts += 1;
    }
    inner.started_once = true;
    inner.starts += 1;

    let deadline = Instant::now() + START_TIMEOUT;
    let line = match inner.rx.as_ref() {
        Some(rx) => {
            let remaining = deadline.saturating_duration_since(Instant::now());
            match rx.recv_timeout(remaining) {
                Ok(l) => Some(l),
                Err(_) => None,
            }
        }
        None => None,
    };
    let line = match line {
        Some(l) => l,
        None => {
            kill_child(inner, Duration::ZERO);
            return false;
        }
    };
    let data: serde_json::Value = match serde_json::from_str(&line) {
        Ok(v) => v,
        Err(_) => {
            kill_child(inner, Duration::ZERO);
            return false;
        }
    };
    let ready = data
        .get("ready")
        .and_then(|v| v.as_bool())
        .unwrap_or(false);
    if !ready {
        kill_child(inner, Duration::ZERO);
        return false;
    }
    if let Some(ms) = data.get("load_ms").and_then(|v| v.as_f64()) {
        inner.load_ms = Some(ms);
    }
    inner.last_ask = Instant::now();
    true
}

fn watcher_loop(inner: Arc<Mutex<Inner>>, idle: Arc<(Mutex<IdleState>, Condvar)>) {
    let (lock, cv) = &*idle;
    loop {
        {
            let st = lock_idle(lock);
            if st.closed {
                return;
            }
        }
        let timeout = {
            let g = lock_inner(&inner);
            if g.child.is_none() {
                Duration::from_secs(60)
            } else {
                let idle_dur = Duration::from_secs_f64(g.idle_seconds.max(0.0));
                if idle_dur.is_zero() {
                    Duration::from_secs(60)
                } else {
                    let elapsed = g.last_ask.elapsed();
                    if elapsed >= idle_dur {
                        Duration::ZERO
                    } else {
                        idle_dur - elapsed
                    }
                }
            }
        };
        if timeout.is_zero() {
            let mut g = lock_inner(&inner);
            if g.child.is_some() {
                let idle_dur = Duration::from_secs_f64(g.idle_seconds.max(0.0));
                if !idle_dur.is_zero() && g.last_ask.elapsed() >= idle_dur {
                    kill_child(&mut g, Duration::from_secs(1));
                }
            }
            continue;
        }
        let st = lock_idle(lock);
        if st.closed {
            return;
        }
        let _ = cv.wait_timeout(st, timeout);
    }
}

impl ModelRouter {
    pub fn new(binary: PathBuf, model_dir: PathBuf, idle_seconds: f64) -> ModelRouter {
        let idle_secs = if idle_seconds.is_finite() && idle_seconds > 0.0 {
            idle_seconds
        } else {
            0.0
        };
        let inner = Arc::new(Mutex::new(Inner {
            binary,
            model_dir,
            idle_seconds: idle_secs,
            child: None,
            stdin: None,
            rx: None,
            last_ask: Instant::now(),
            asks: 0,
            answers: 0,
            starts: 0,
            timeouts: 0,
            last_ms: None,
            load_ms: None,
            restarts: 0,
            started_once: false,
            closed: false,
        }));
        let idle = Arc::new((
            Mutex::new(IdleState {
                generation: 0,
                closed: false,
            }),
            Condvar::new(),
        ));
        let router = ModelRouter {
            inner: Arc::clone(&inner),
            idle: Arc::clone(&idle),
            watcher: Mutex::new(None),
            ask_lock: Mutex::new(()),
        };
        let inner_w = Arc::clone(&inner);
        let idle_w = Arc::clone(&idle);
        let handle = thread::Builder::new()
            .name("vaanam-router-idle".into())
            .spawn(move || watcher_loop(inner_w, idle_w));
        if let Ok(h) = handle {
            let mut g = lock_watcher(&router.watcher);
            *g = Some(h);
        }
        router
    }

    pub fn available(&self) -> bool {
        let g = lock_inner(&self.inner);
        if !is_executable(&g.binary) {
            return false;
        }
        if !g.model_dir.is_dir() {
            return false;
        }
        for name in ["config.json", "tokenizer.json", "model.safetensors"] {
            if !g.model_dir.join(name).is_file() {
                return false;
            }
        }
        true
    }

    pub fn ask(&self, text: &str, timeout: Duration) -> Option<(String, serde_json::Value)> {
        let cleaned = clean_text(text);
        if cleaned.trim().is_empty() {
            return None;
        }
        // One ask at a time: the helper has one stdin/stdout pair, so a second ask
        // would read the first answer. A mutex is simpler than refusing.
        let _ask_guard = match self.ask_lock.lock() {
            Ok(g) => g,
            Err(p) => p.into_inner(),
        };
        {
            let (lock, cv) = &*self.idle;
            let mut st = lock_idle(lock);
            st.generation = st.generation.wrapping_add(1);
            cv.notify_all();
        }
        let mut inner = lock_inner(&self.inner);
        if inner.closed {
            return None;
        }
        inner.asks += 1;
        if !is_running(&mut inner) {
            if !start_locked(&mut inner) {
                return None;
            }
        }
        inner.last_ask = Instant::now();
        let payload = format!("{}\n", cleaned);
        let write_ok = match inner.stdin.as_mut() {
            Some(stdin) => stdin
                .write_all(payload.as_bytes())
                .and_then(|_| stdin.flush())
                .is_ok(),
            None => false,
        };
        if !write_ok {
            kill_child(&mut inner, Duration::ZERO);
            return None;
        }
        let rx = inner.rx.take();
        drop(inner);
        let deadline = Instant::now() + timeout;
        let line = match rx.as_ref() {
            Some(rx) => {
                let remaining = deadline.saturating_duration_since(Instant::now());
                match rx.recv_timeout(remaining) {
                    Ok(l) => Some(l),
                    Err(_) => None,
                }
            }
            None => None,
        };
        let mut inner = lock_inner(&self.inner);
        if inner.closed {
            return None;
        }
        if let Some(rx) = rx {
            if inner.child.is_some() {
                inner.rx = Some(rx);
            }
        }
        let line = match line {
            Some(l) => l,
            None => {
                inner.timeouts += 1;
                kill_child(&mut inner, Duration::ZERO);
                return None;
            }
        };
        let obj: serde_json::Value = match serde_json::from_str(&line) {
            Ok(v) => v,
            Err(_) => {
                kill_child(&mut inner, Duration::ZERO);
                return None;
            }
        };
        if !obj.is_object() {
            kill_child(&mut inner, Duration::ZERO);
            return None;
        }
        if obj.get("error").is_some() {
            return None;
        }
        inner.answers += 1;
        if let Some(ms) = obj.get("ms").and_then(|v| v.as_f64()) {
            inner.last_ms = Some(ms);
        }
        let name = obj.get("name").and_then(|v| v.as_str());
        let args = obj.get("args");
        match (name, args) {
            (Some(n), Some(a)) if a.is_object() => Some((n.to_string(), a.clone())),
            _ => None,
        }
    }

    pub fn close(&self) {
        {
            let (lock, cv) = &*self.idle;
            let mut st = lock_idle(lock);
            st.closed = true;
            cv.notify_all();
        }
        {
            let mut g = lock_inner(&self.inner);
            g.closed = true;
            kill_child(&mut g, CLOSE_GRACE);
        }
        let handle = {
            let mut g = lock_watcher(&self.watcher);
            g.take()
        };
        if let Some(h) = handle {
            let _ = h.join();
        }
    }

    pub fn stats_line(&self) -> String {
        let mut g = lock_inner(&self.inner);
        let running = match g.child.as_mut() {
            Some(c) => match c.try_wait() {
                Ok(Some(_)) => false,
                Ok(None) => true,
                Err(_) => false,
            },
            None => false,
        };
        let last = match g.last_ms {
            Some(v) => format!("{}", v),
            None => "none".to_string(),
        };
        format!(
            "asks={} answers={} starts={} timeouts={} running={} last_ms={}",
            g.asks, g.answers, g.starts, g.timeouts, running, last
        )
    }
}

impl Drop for ModelRouter {
    fn drop(&mut self) {
        self.close();
    }
}

static SHARED: OnceLock<Option<&'static ModelRouter>> = OnceLock::new();

/// The one shared router of the process; `None` when the helper or the model is missing,
/// or when `mode` is "off". First call decides; later calls return the same answer.
pub fn shared(mode: &str, idle_minutes: f64) -> Option<&'static ModelRouter> {
    let slot = SHARED.get_or_init(|| {
        if mode == "off" {
            return None;
        }
        let (binary, model_dir) = find()?;
        let idle_seconds = if idle_minutes.is_finite() && idle_minutes > 0.0 {
            idle_minutes * 60.0
        } else {
            600.0
        };
        let router = Box::leak(Box::new(ModelRouter::new(binary, model_dir, idle_seconds)));
        if !router.available() {
            router.close();
            return None;
        }
        Some(&*router)
    });
    *slot
}

/// Close the shared router if one was made. Safe to call more than once.
pub fn shutdown() {
    if let Some(slot) = SHARED.get() {
        if let Some(router) = *slot {
            router.close();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::PermissionsExt;

    fn temp_dir(tag: &str) -> PathBuf {
        let mut p = env::temp_dir();
        let pid = std::process::id();
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        p.push(format!("vaanam-router-test-{}-{}-{}", tag, pid, nanos));
        let _ = fs::create_dir_all(&p);
        p
    }

    fn write_script(dir: &Path, name: &str, body: &str) -> PathBuf {
        let path = dir.join(name);
        if let Ok(mut f) = fs::File::create(&path) {
            let _ = f.write_all(body.as_bytes());
            let _ = f.sync_all();
        }
        if let Ok(m) = fs::metadata(&path) {
            let mut perms = m.permissions();
            perms.set_mode(0o755);
            let _ = fs::set_permissions(&path, perms);
        }
        path
    }

    #[test]
    fn repo_paths() {
        let manifest = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
        let bin = repo_binary();
        assert_eq!(
            bin,
            manifest
                .join("..")
                .join("router")
                .join("target")
                .join("release")
                .join("vaanam-router")
        );
        let model = repo_model();
        assert_eq!(
            model,
            manifest
                .join("..")
                .join("..")
                .join("router")
                .join("out")
                .join("final")
        );
    }

    #[test]
    fn find_env_wins() {
        let dir = temp_dir("env");
        let bin = write_script(&dir, "vaanam-router", "#!/bin/sh\nexit 0\n");
        let model = dir.join("model");
        let _ = fs::create_dir_all(&model);
        let _ = fs::write(model.join("config.json"), "{}");
        let env_fn = |k: &str| match k {
            "VAANAM_ROUTER_BIN" => Some(bin.to_string_lossy().to_string()),
            "VAANAM_ROUTER_MODEL" => Some(model.to_string_lossy().to_string()),
            _ => None,
        };
        let got = find_with(&env_fn, &dir, None);
        assert!(got.is_some());
        let (b, m) = got.unwrap();
        assert_eq!(b, bin);
        assert_eq!(m, model);
    }

    #[test]
    fn find_data_folder() {
        let dir = temp_dir("data");
        let data = dir.join("vaanam");
        let bin_dir = data.join("bin");
        let model_dir = data.join("models").join("router");
        let _ = fs::create_dir_all(&bin_dir);
        let _ = fs::create_dir_all(&model_dir);
        let bin = write_script(&bin_dir, "vaanam-router", "#!/bin/sh\nexit 0\n");
        let _ = fs::write(model_dir.join("config.json"), "{}");
        let env_fn = |k: &str| match k {
            "XDG_DATA_HOME" => Some(dir.to_string_lossy().to_string()),
            _ => None,
        };
        let got = find_with(&env_fn, &dir, None);
        assert!(got.is_some());
        let (b, m) = got.unwrap();
        assert_eq!(b, bin);
        assert_eq!(m, model_dir);
    }

    #[test]
    fn find_nothing() {
        let dir = temp_dir("none");
        let env_fn = |k: &str| match k {
            "XDG_DATA_HOME" => Some(dir.to_string_lossy().to_string()),
            _ => None,
        };
        let got = find_in(&env_fn, &dir, None, None, None);
        assert!(got.is_none());
    }

    #[test]
    fn find_not_executable() {
        let dir = temp_dir("noexec");
        let data = dir.join("vaanam");
        let bin_dir = data.join("bin");
        let model_dir = data.join("models").join("router");
        let _ = fs::create_dir_all(&bin_dir);
        let _ = fs::create_dir_all(&model_dir);
        let bin = bin_dir.join("vaanam-router");
        let _ = fs::write(&bin, "#!/bin/sh\nexit 0\n");
        if let Ok(m) = fs::metadata(&bin) {
            let mut perms = m.permissions();
            perms.set_mode(0o644);
            let _ = fs::set_permissions(&bin, perms);
        }
        let _ = fs::write(model_dir.join("config.json"), "{}");
        let env_fn = |k: &str| match k {
            "XDG_DATA_HOME" => Some(dir.to_string_lossy().to_string()),
            _ => None,
        };
        let got = find_in(&env_fn, &dir, None, None, None);
        assert!(got.is_none());
    }

    #[test]
    fn find_repo_fallback() {
        let dir = temp_dir("repofallback");
        let bin = write_script(&dir, "vaanam-router", "#!/bin/sh\nexit 0\n");
        let model = dir.join("model");
        let _ = fs::create_dir_all(&model);
        let empty = dir.join("empty");
        let env_fn = |k: &str| match k {
            "XDG_DATA_HOME" => Some(empty.to_string_lossy().to_string()),
            _ => None,
        };
        let got = find_in(&env_fn, &dir, None, Some(&bin), Some(&model));
        assert_eq!(got, Some((bin, model)));
    }

    #[test]
    fn ask_fake_helper() {
        let dir = temp_dir("fake");
        let script = "#!/bin/sh\n\
printf '{\"ready\":true,\"load_ms\":12.5}\\n'\n\
while IFS= read -r line; do\n\
  printf '{\"name\":\"ping\",\"args\":{\"target\":\"all\"},\"ms\":1.5}\\n'\n\
done\n";
        let bin = write_script(&dir, "fake-router", script);
        let model = dir.join("model");
        let _ = fs::create_dir_all(&model);
        let router = ModelRouter::new(bin, model, 600.0);
        let ans = router.ask("ping everything", Duration::from_secs(4));
        assert!(ans.is_some());
        let (name, args) = ans.unwrap();
        assert_eq!(name, "ping");
        assert_eq!(args.get("target").and_then(|v| v.as_str()), Some("all"));
        let line = router.stats_line();
        assert!(line.contains("asks=1"), "{}", line);
        assert!(line.contains("answers=1"), "{}", line);
        assert!(line.contains("starts=1"), "{}", line);
        router.close();
    }

    #[test]
    fn ask_timeout() {
        let dir = temp_dir("slow");
        let script = "#!/bin/sh\n\
printf '{\"ready\":true}\\n'\n\
exec sleep 30\n";
        let bin = write_script(&dir, "slow-router", script);
        let model = dir.join("model");
        let _ = fs::create_dir_all(&model);
        let router = ModelRouter::new(bin, model, 600.0);
        let ans = router.ask("hello", Duration::from_millis(300));
        assert!(ans.is_none());
        let line = router.stats_line();
        assert!(line.contains("timeouts=1"), "{}", line);
        assert!(line.contains("running=false"), "{}", line);
        router.close();
    }

    #[test]
    fn close_twice() {
        let dir = temp_dir("close");
        let script = "#!/bin/sh\n\
printf '{\"ready\":true}\\n'\n\
while IFS= read -r line; do\n\
  printf '{\"name\":\"noop\",\"args\":{}}\\n'\n\
done\n";
        let bin = write_script(&dir, "close-router", script);
        let model = dir.join("model");
        let _ = fs::create_dir_all(&model);
        let router = ModelRouter::new(bin, model, 600.0);
        router.close();
        router.close();
    }

    #[test]
    fn clean_text_empty() {
        assert_eq!(clean_text(""), "");
    }

    #[test]
    fn clean_text_controls_become_spaces() {
        assert_eq!(clean_text("a\tb\nc\rd\u{7f}e"), "a b c d e");
        assert_eq!(clean_text("\u{1}\u{2}\u{1f}"), "   ");
    }

    #[test]
    fn clean_text_keeps_non_ascii() {
        let tamil = "\u{0ba4}\u{0bae}\u{0bbf}\u{0bb4}\u{0bcd}";
        assert_eq!(clean_text(tamil), tamil);
        let emoji = "hi \u{1f600} there";
        assert_eq!(clean_text(emoji), emoji);
        let combining = "e\u{0301}a\u{0308}";
        assert_eq!(clean_text(combining), combining);
    }

    #[test]
    fn clean_text_truncates_by_chars_not_bytes() {
        let tamil = "\u{0ba4}";
        let long: String = std::iter::repeat(tamil).take(MAX_TEXT + 50).collect();
        let out = clean_text(&long);
        assert_eq!(out.chars().count(), MAX_TEXT);
        assert_eq!(out, std::iter::repeat(tamil).take(MAX_TEXT).collect::<String>());
    }

    #[test]
    fn clean_text_boundary_multibyte() {
        let mut s: String = std::iter::repeat('a').take(MAX_TEXT - 1).collect();
        s.push('\u{1f600}');
        s.push('z');
        let out = clean_text(&s);
        assert_eq!(out.chars().count(), MAX_TEXT);
        assert!(out.ends_with('\u{1f600}'));
    }

    #[test]
    fn is_executable_missing_and_dir() {
        let dir = temp_dir("exec");
        assert!(!is_executable(&dir.join("nope")));
        assert!(!is_executable(&dir));
        let f = dir.join("plain");
        let _ = fs::write(&f, "x");
        assert!(!is_executable(&f));
        let x = write_script(&dir, "run", "#!/bin/sh\nexit 0\n");
        assert!(is_executable(&x));
    }

    #[test]
    fn find_in_empty_env_falls_back() {
        let dir = temp_dir("emptyenv");
        let data = dir.join("vaanam");
        let bin_dir = data.join("bin");
        let model_dir = data.join("models").join("router");
        let _ = fs::create_dir_all(&bin_dir);
        let _ = fs::create_dir_all(&model_dir);
        let bin = write_script(&bin_dir, "vaanam-router", "#!/bin/sh\nexit 0\n");
        let env_fn = |k: &str| match k {
            "XDG_DATA_HOME" => Some(dir.to_string_lossy().to_string()),
            "VAANAM_ROUTER_BIN" => Some(String::new()),
            "VAANAM_ROUTER_MODEL" => Some(String::new()),
            _ => None,
        };
        let got = find_in(&env_fn, &dir, None, None, None);
        assert_eq!(got, Some((bin, model_dir)));
    }

    #[test]
    fn find_in_env_missing_path_fails() {
        let dir = temp_dir("missingenv");
        let env_fn = |k: &str| match k {
            "VAANAM_ROUTER_BIN" => Some(dir.join("nope").to_string_lossy().to_string()),
            "VAANAM_ROUTER_MODEL" => Some(dir.to_string_lossy().to_string()),
            _ => None,
        };
        assert!(find_in(&env_fn, &dir, None, None, None).is_none());
    }

    #[test]
    fn find_in_model_is_file_fails() {
        let dir = temp_dir("modelfile");
        let bin = write_script(&dir, "vaanam-router", "#!/bin/sh\nexit 0\n");
        let model = dir.join("model");
        let _ = fs::write(&model, "not a dir");
        let env_fn = |k: &str| match k {
            "VAANAM_ROUTER_BIN" => Some(bin.to_string_lossy().to_string()),
            "VAANAM_ROUTER_MODEL" => Some(model.to_string_lossy().to_string()),
            _ => None,
        };
        assert!(find_in(&env_fn, &dir, None, None, None).is_none());
    }

    #[test]
    fn available_requires_model_files() {
        let dir = temp_dir("avail");
        let bin = write_script(&dir, "vaanam-router", "#!/bin/sh\nexit 0\n");
        let model = dir.join("model");
        let _ = fs::create_dir_all(&model);
        let router = ModelRouter::new(bin, model.clone(), 600.0);
        assert!(!router.available());
        for name in ["config.json", "tokenizer.json", "model.safetensors"] {
            let _ = fs::write(model.join(name), "{}");
        }
        assert!(router.available());
        router.close();
    }

    #[test]
    fn stats_line_initial() {
        let dir = temp_dir("stats");
        let bin = write_script(&dir, "vaanam-router", "#!/bin/sh\nexit 0\n");
        let model = dir.join("model");
        let _ = fs::create_dir_all(&model);
        let router = ModelRouter::new(bin, model, 600.0);
        assert_eq!(
            router.stats_line(),
            "asks=0 answers=0 starts=0 timeouts=0 running=false last_ms=none"
        );
        router.close();
    }

    #[test]
    fn ask_empty_and_whitespace_do_nothing() {
        let dir = temp_dir("emptyask");
        let script = "#!/bin/sh\n\
printf '{\"ready\":true}\\n'\n\
while IFS= read -r line; do\n\
  printf '{\"name\":\"noop\",\"args\":{}}\\n'\n\
done\n";
        let bin = write_script(&dir, "empty-router", script);
        let model = dir.join("model");
        let _ = fs::create_dir_all(&model);
        let router = ModelRouter::new(bin, model, 600.0);
        assert!(router.ask("", Duration::from_secs(2)).is_none());
        assert!(router.ask("   \t\n", Duration::from_secs(2)).is_none());
        assert!(router.ask("\u{1}\u{2}", Duration::from_secs(2)).is_none());
        let line = router.stats_line();
        assert!(line.contains("asks=0"), "{}", line);
        assert!(line.contains("starts=0"), "{}", line);
        router.close();
    }

    #[test]
    fn ask_non_ascii_text() {
        let dir = temp_dir("utf8ask");
        let script = "#!/bin/sh\n\
printf '{\"ready\":true}\\n'\n\
while IFS= read -r line; do\n\
  printf '{\"name\":\"echo\",\"args\":{\"ok\":true}}\\n'\n\
done\n";
        let bin = write_script(&dir, "utf8-router", script);
        let model = dir.join("model");
        let _ = fs::create_dir_all(&model);
        let router = ModelRouter::new(bin, model, 600.0);
        let ans = router.ask("\u{0ba4}\u{0bae}\u{0bbf}\u{0bb4}\u{0bcd} \u{1f600}", Duration::from_secs(4));
        assert!(ans.is_some());
        let (name, _) = ans.unwrap();
        assert_eq!(name, "echo");
        router.close();
    }

    #[test]
    fn ask_wrong_json_types() {
        let dir = temp_dir("badjson");
        let script = "#!/bin/sh\n\
printf '{\"ready\":true}\\n'\n\
while IFS= read -r line; do\n\
  printf '{\"name\":123,\"args\":{}}\\n'\n\
done\n";
        let bin = write_script(&dir, "bad-router", script);
        let model = dir.join("model");
        let _ = fs::create_dir_all(&model);
        let router = ModelRouter::new(bin, model, 600.0);
        assert!(router.ask("hi", Duration::from_secs(4)).is_none());
        router.close();
    }

    #[test]
    fn ask_args_not_object() {
        let dir = temp_dir("badargs");
        let script = "#!/bin/sh\n\
printf '{\"ready\":true}\\n'\n\
while IFS= read -r line; do\n\
  printf '{\"name\":\"x\",\"args\":\"nope\"}\\n'\n\
done\n";
        let bin = write_script(&dir, "badargs-router", script);
        let model = dir.join("model");
        let _ = fs::create_dir_all(&model);
        let router = ModelRouter::new(bin, model, 600.0);
        assert!(router.ask("hi", Duration::from_secs(4)).is_none());
        router.close();
    }

    #[test]
    fn ask_error_field_returns_none() {
        let dir = temp_dir("errfield");
        let script = "#!/bin/sh\n\
printf '{\"ready\":true}\\n'\n\
while IFS= read -r line; do\n\
  printf '{\"error\":\"boom\"}\\n'\n\
done\n";
        let bin = write_script(&dir, "err-router", script);
        let model = dir.join("model");
        let _ = fs::create_dir_all(&model);
        let router = ModelRouter::new(bin, model, 600.0);
        assert!(router.ask("hi", Duration::from_secs(4)).is_none());
        let line = router.stats_line();
        assert!(line.contains("answers=0"), "{}", line);
        router.close();
    }

    #[test]
    fn ask_invalid_json_kills_child() {
        let dir = temp_dir("invalidjson");
        let script = "#!/bin/sh\n\
printf '{\"ready\":true}\\n'\n\
while IFS= read -r line; do\n\
  printf 'not json\\n'\n\
done\n";
        let bin = write_script(&dir, "invalid-router", script);
        let model = dir.join("model");
        let _ = fs::create_dir_all(&model);
        let router = ModelRouter::new(bin, model, 600.0);
        assert!(router.ask("hi", Duration::from_secs(4)).is_none());
        let line = router.stats_line();
        assert!(line.contains("running=false"), "{}", line);
        router.close();
    }

    #[test]
    fn ask_ms_zero_and_large() {
        let dir = temp_dir("msvals");
        let script = "#!/bin/sh\n\
printf '{\"ready\":true}\\n'\n\
while IFS= read -r line; do\n\
  printf '{\"name\":\"x\",\"args\":{},\"ms\":0}\\n'\n\
done\n";
        let bin = write_script(&dir, "ms-router", script);
        let model = dir.join("model");
        let _ = fs::create_dir_all(&model);
        let router = ModelRouter::new(bin, model, 600.0);
        assert!(router.ask("hi", Duration::from_secs(4)).is_some());
        let line = router.stats_line();
        assert!(line.contains("last_ms=0"), "{}", line);
        router.close();
    }

    #[test]
    fn ask_repeated_calls() {
        let dir = temp_dir("repeat");
        let script = "#!/bin/sh\n\
printf '{\"ready\":true}\\n'\n\
while IFS= read -r line; do\n\
  printf '{\"name\":\"ping\",\"args\":{\"target\":\"all\"}}\\n'\n\
done\n";
        let bin = write_script(&dir, "repeat-router", script);
        let model = dir.join("model");
        let _ = fs::create_dir_all(&model);
        let router = ModelRouter::new(bin, model, 600.0);
        for _ in 0..3 {
            assert!(router.ask("ping", Duration::from_secs(4)).is_some());
        }
        let line = router.stats_line();
        assert!(line.contains("asks=3"), "{}", line);
        assert!(line.contains("answers=3"), "{}", line);
        assert!(line.contains("starts=1"), "{}", line);
        router.close();
    }

    #[test]
    fn stats_line_does_not_wait_for_ask() {
        let dir = temp_dir("statsduringask");
        let script = "#!/bin/sh\n\
printf '{\"ready\":true}\\n'\n\
exec sleep 30\n";
        let bin = write_script(&dir, "slow-router", script);
        let model = dir.join("model");
        let _ = fs::create_dir_all(&model);
        let router = Arc::new(ModelRouter::new(bin, model, 600.0));
        let r2 = Arc::clone(&router);
        let handle = std::thread::spawn(move || r2.ask("hello", Duration::from_secs(5)));
        std::thread::sleep(Duration::from_millis(100));
        let start = Instant::now();
        let line = router.stats_line();
        let elapsed = start.elapsed();
        assert!(
            elapsed < Duration::from_millis(200),
            "stats_line took {:?}",
            elapsed
        );
        assert!(line.contains("asks=1"), "{}", line);
        router.close();
        let ans = handle.join().unwrap_or(None);
        assert!(ans.is_none());
    }

    #[test]
    fn close_ends_waiting_ask() {
        let dir = temp_dir("closewait");
        let script = "#!/bin/sh\n\
printf '{\"ready\":true}\\n'\n\
exec sleep 30\n";
        let bin = write_script(&dir, "slow-router", script);
        let model = dir.join("model");
        let _ = fs::create_dir_all(&model);
        let router = Arc::new(ModelRouter::new(bin, model, 600.0));
        let (tx, rx) = std::sync::mpsc::channel();
        let r2 = Arc::clone(&router);
        let handle = std::thread::spawn(move || {
            let ans = r2.ask("hello", Duration::from_secs(10));
            let _ = tx.send(ans.is_none());
        });
        std::thread::sleep(Duration::from_millis(100));
        router.close();
        let got = rx.recv_timeout(Duration::from_secs(2));
        assert_eq!(got, Ok(true));
        let _ = handle.join();
    }
}
