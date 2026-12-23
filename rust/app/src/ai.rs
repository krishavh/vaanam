//! Client for the big AI model over an OpenAI-compatible endpoint (curl transport).

use std::io::{BufRead, BufReader, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{SystemTime, UNIX_EPOCH};

#[derive(Clone, Default)]
pub struct AiSettings {
    pub enabled: bool,
    pub base_url: String,
    pub model: String,
    pub api_key: String,
}

/// Fill empty fields from the environment; trailing `/` cut.
pub fn resolve(settings: AiSettings, env: &dyn Fn(&str) -> Option<String>) -> AiSettings {
    let mut s = settings;
    let mut base = s.base_url.trim().to_string();
    if base.is_empty() {
        if let Some(v) = env("VAANAM_AI_URL") {
            base = v.trim().to_string();
        }
    }
    if base.is_empty() {
        if let Some(v) = env("OPENAI_BASE_URL") {
            base = v.trim().to_string();
        }
    }
    s.base_url = base.trim_end_matches('/').to_string();
    let mut key = s.api_key.trim().to_string();
    if key.is_empty() {
        if let Some(v) = env("VAANAM_AI_KEY") {
            key = v.trim().to_string();
        }
    }
    if key.is_empty() {
        if let Some(v) = env("OPENAI_API_KEY") {
            key = v.trim().to_string();
        }
    }
    s.api_key = key;
    s
}

#[derive(Clone, Default)]
pub struct AiContext {
    pub shell: String,
    pub cwd: String,
    pub recent: String,
    pub mac: bool,
}

pub struct AiRequest {
    cancelled: Arc<AtomicBool>,
    child: Arc<Mutex<Option<Child>>>,
}

impl AiRequest {
    fn new() -> AiRequest {
        AiRequest {
            cancelled: Arc::new(AtomicBool::new(false)),
            child: Arc::new(Mutex::new(None)),
        }
    }

    pub fn cancel(&self) {
        self.cancelled.store(true, Ordering::SeqCst);
        let mut guard = match self.child.lock() {
            Ok(g) => g,
            Err(p) => p.into_inner(),
        };
        if let Some(child) = guard.as_mut() {
            let _ = child.kill();
        }
    }

    pub fn cancelled(&self) -> bool {
        self.cancelled.load(Ordering::SeqCst)
    }

    fn set_child(&self, child: Child) -> bool {
        let mut guard = match self.child.lock() {
            Ok(g) => g,
            Err(p) => p.into_inner(),
        };
        if self.cancelled.load(Ordering::SeqCst) {
            let mut c = child;
            let _ = c.kill();
            let _ = c.wait();
            return false;
        }
        *guard = Some(child);
        true
    }

    fn take_child(&self) -> Option<Child> {
        let mut guard = match self.child.lock() {
            Ok(g) => g,
            Err(p) => p.into_inner(),
        };
        guard.take()
    }
}

pub struct AiClient {
    settings: AiSettings,
    program: String,
    model_cache: Arc<Mutex<String>>,
}

fn resolve_model(program: &str, settings: &AiSettings, cache: &Mutex<String>) -> String {
    let configured = settings.model.trim().to_string();
    if !configured.is_empty() {
        return configured;
    }
    {
        let guard = match cache.lock() {
            Ok(g) => g,
            Err(p) => p.into_inner(),
        };
        if !guard.is_empty() {
            return guard.clone();
        }
    }
    match fetch_model(program, &settings.base_url, &settings.api_key) {
        Some(m) => {
            let mut guard = match cache.lock() {
                Ok(g) => g,
                Err(p) => p.into_inner(),
            };
            if guard.is_empty() {
                *guard = m.clone();
            }
            guard.clone()
        }
        None => "default".to_string(),
    }
}

impl AiClient {
    pub fn new(settings: AiSettings) -> AiClient {
        AiClient {
            settings,
            program: "curl".to_string(),
            model_cache: Arc::new(Mutex::new(String::new())),
        }
    }

    #[cfg(test)]
    pub fn with_program(settings: AiSettings, program: &str) -> AiClient {
        AiClient {
            settings,
            program: program.to_string(),
            model_cache: Arc::new(Mutex::new(String::new())),
        }
    }

    pub fn enabled(&self) -> bool {
        self.settings.enabled && !self.settings.base_url.is_empty()
    }

    pub fn suggest_command(
        &self,
        query: &str,
        ctx: &AiContext,
        on_done: Box<dyn FnOnce(Result<String, String>) + Send>,
    ) -> AiRequest {
        let request = AiRequest::new();
        let program = self.program.clone();
        let settings = self.settings.clone();
        let query = query.to_string();
        let ctx = ctx.clone();
        let cache = self.model_cache.clone();
        let cancelled = request.cancelled.clone();
        let child = request.child.clone();
        let req = AiRequest {
            cancelled: cancelled.clone(),
            child: child.clone(),
        };
        let _ = &req;
        let request_handle = AiRequest {
            cancelled: request.cancelled.clone(),
            child: request.child.clone(),
        };
        let worker_request = AiRequest {
            cancelled: request.cancelled.clone(),
            child: request.child.clone(),
        };
        std::thread::spawn(move || {
            if !settings.enabled || settings.base_url.is_empty() {
                if !worker_request.cancelled() {
                    on_done(Err(
                        "AI is off: set ai.base_url in ~/.config/vaanam/config.json".to_string(),
                    ));
                }
                return;
            }
            let model = resolve_model(&program, &settings, &cache);
            let messages = suggest_messages(&query, &ctx);
            let payload = serde_json::json!({
                "model": model,
                "messages": messages,
                "stream": true,
                "max_tokens": 500,
                "temperature": 0.2,
                "reasoning_effort": "none",
            });
            let body = match serde_json::to_string(&payload) {
                Ok(b) => b,
                Err(e) => {
                    if !worker_request.cancelled() {
                        on_done(Err(friendly_error(&format!("cannot encode request: {}", e))));
                    }
                    return;
                }
            };
            let body_path = match write_body_file(&body) {
                Ok(p) => p,
                Err(e) => {
                    if !worker_request.cancelled() {
                        on_done(Err(friendly_error(&format!("cannot write request body: {}", e))));
                    }
                    return;
                }
            };
            let k_config = build_chat_k_config(&settings.base_url, &settings.api_key, &body_path);
            let key = settings.api_key.clone();
            let done = move |res: Result<String, String>| {
                let out = res.map(|full| clean_command(&full));
                on_done(out);
            };
            run_chat(worker_request, program, k_config, body_path, key, None, Box::new(done));
        });
        request_handle
    }

    pub fn explain(
        &self,
        text: &str,
        ctx: &AiContext,
        on_delta: Box<dyn Fn(&str) + Send>,
        on_done: Box<dyn FnOnce(Result<String, String>) + Send>,
    ) -> AiRequest {
        let request = AiRequest::new();
        let program = self.program.clone();
        let settings = self.settings.clone();
        let text = text.to_string();
        let ctx = ctx.clone();
        let cache = self.model_cache.clone();
        let worker_request = AiRequest {
            cancelled: request.cancelled.clone(),
            child: request.child.clone(),
        };
        let request_handle = AiRequest {
            cancelled: request.cancelled.clone(),
            child: request.child.clone(),
        };
        std::thread::spawn(move || {
            if !settings.enabled || settings.base_url.is_empty() {
                if !worker_request.cancelled() {
                    on_done(Err(
                        "AI is off: set ai.base_url in ~/.config/vaanam/config.json".to_string(),
                    ));
                }
                return;
            }
            let model = resolve_model(&program, &settings, &cache);
            let messages = explain_messages(&text, &ctx);
            let payload = serde_json::json!({
                "model": model,
                "messages": messages,
                "stream": true,
                "max_tokens": 500,
                "temperature": 0.2,
                "reasoning_effort": "none",
            });
            let body = match serde_json::to_string(&payload) {
                Ok(b) => b,
                Err(e) => {
                    if !worker_request.cancelled() {
                        on_done(Err(friendly_error(&format!("cannot encode request: {}", e))));
                    }
                    return;
                }
            };
            let body_path = match write_body_file(&body) {
                Ok(p) => p,
                Err(e) => {
                    if !worker_request.cancelled() {
                        on_done(Err(friendly_error(&format!("cannot write request body: {}", e))));
                    }
                    return;
                }
            };
            let k_config = build_chat_k_config(&settings.base_url, &settings.api_key, &body_path);
            let key = settings.api_key.clone();
            run_chat(
                worker_request,
                program,
                k_config,
                body_path,
                key,
                Some(on_delta),
                on_done,
            );
        });
        request_handle
    }
}

fn basename(path: &str) -> String {
    let trimmed = path.trim_end_matches('/');
    match trimmed.rsplit('/').next() {
        Some(s) if !s.is_empty() => s.to_string(),
        _ => trimmed.to_string(),
    }
}

fn tail_chars(text: &str, max_chars: usize) -> String {
    let count = text.chars().count();
    if count <= max_chars {
        return text.to_string();
    }
    let skip = count - max_chars;
    text.chars().skip(skip).collect()
}

fn shell_name(ctx: &AiContext) -> String {
    let shell = if ctx.shell.trim().is_empty() {
        "bash".to_string()
    } else {
        ctx.shell.clone()
    };
    let name = basename(&shell);
    if name.is_empty() {
        shell
    } else {
        name
    }
}

fn os_label(ctx: &AiContext) -> &'static str {
    if ctx.mac {
        "macOS"
    } else {
        "Linux"
    }
}

fn suggest_messages(query: &str, ctx: &AiContext) -> Vec<serde_json::Value> {
    let shell = shell_name(ctx);
    let cwd = if ctx.cwd.trim().is_empty() {
        "(unknown)".to_string()
    } else {
        ctx.cwd.clone()
    };
    let recent = tail_chars(&ctx.recent, 3000);
    let system = format!(
        "You are a shell expert inside a terminal emulator on {}. \
         The user's shell is {}. \
         Answer with EXACTLY ONE command line that does what the user asks. \
         No explanation, no markdown, no backticks, no leading '$'. \
         Prefer safe, standard tools. Chain with && when needed. \
         If the request is unclear or dangerous to guess, answer with a single line that starts with '#' and says what is missing.",
        os_label(ctx),
        shell
    );
    let user = format!(
        "Working directory: {}\n\nLast terminal lines:\n{}\n\nRequest: {}",
        cwd, recent, query
    );
    vec![
        serde_json::json!({"role": "system", "content": system}),
        serde_json::json!({"role": "user", "content": user}),
    ]
}

fn explain_messages(text: &str, ctx: &AiContext) -> Vec<serde_json::Value> {
    let shell = shell_name(ctx);
    let cwd = if ctx.cwd.trim().is_empty() {
        "(unknown)".to_string()
    } else {
        ctx.cwd.clone()
    };
    let cut = tail_chars(text, 6000);
    let system = "You explain terminal output or an error to a developer. \
                  Say what it means, the likely cause, and the fix, in at most 8 short lines. \
                  Use plain text. Put commands on their own lines prefixed with two spaces."
        .to_string();
    let user = format!(
        "Working directory: {}\nShell: {}\n\nTerminal output:\n{}",
        cwd, shell, cut
    );
    vec![
        serde_json::json!({"role": "system", "content": system}),
        serde_json::json!({"role": "user", "content": user}),
    ]
}

/// Escape a value for a curl `-K` config file (double-quoted form).
fn k_quote(value: &str) -> String {
    let mut out = String::with_capacity(value.len() + 2);
    out.push('"');
    for ch in value.chars() {
        match ch {
            '\\' => out.push_str("\\\\"),
            '"' => out.push_str("\\\""),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            _ => out.push(ch),
        }
    }
    out.push('"');
    out
}

fn build_chat_k_config(base_url: &str, key: &str, body_path: &Path) -> String {
    let mut k = String::new();
    k.push_str(&format!(
        "url = {}\n",
        k_quote(&format!("{}/chat/completions", base_url))
    ));
    k.push_str("request = \"POST\"\n");
    k.push_str(&format!(
        "header = {}\n",
        k_quote("Content-Type: application/json")
    ));
    k.push_str(&format!(
        "header = {}\n",
        k_quote("Accept: text/event-stream")
    ));
    if !key.is_empty() {
        k.push_str(&format!(
            "header = {}\n",
            k_quote(&format!("Authorization: Bearer {}", key))
        ));
    }
    let data = format!("@{}", body_path.to_string_lossy());
    k.push_str(&format!("data-binary = {}\n", k_quote(&data)));
    k
}

fn build_models_k_config(base_url: &str, key: &str) -> String {
    let mut k = String::new();
    k.push_str(&format!(
        "url = {}\n",
        k_quote(&format!("{}/models", base_url))
    ));
    k.push_str("request = \"GET\"\n");
    k.push_str(&format!(
        "header = {}\n",
        k_quote("Accept: application/json")
    ));
    if !key.is_empty() {
        k.push_str(&format!(
            "header = {}\n",
            k_quote(&format!("Authorization: Bearer {}", key))
        ));
    }
    k
}

static TMP_COUNTER: AtomicU64 = AtomicU64::new(0);

fn write_body_file(body: &str) -> std::io::Result<PathBuf> {
    use std::os::unix::fs::OpenOptionsExt;
    let n = TMP_COUNTER.fetch_add(1, Ordering::SeqCst);
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    let path = std::env::temp_dir().join(format!(
        "vaanam-ai-{}-{}-{}.json",
        std::process::id(),
        nanos,
        n
    ));
    let mut f = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(&path)?;
    f.write_all(body.as_bytes())?;
    f.flush()?;
    Ok(path)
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
                std::thread::sleep(std::time::Duration::from_millis(30));
            }
        }
    }
}

fn spawn_curl(program: &str, k_config: &str, max_time: u64) -> std::io::Result<Child> {
    let mut cmd = Command::new(program);
    cmd.arg("-sS")
        .arg("-N")
        .arg("--max-time")
        .arg(max_time.to_string())
        .arg("--connect-timeout")
        .arg("5")
        .arg("-K")
        .arg("-")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let mut child = spawn_retry(&mut cmd)?;
    if let Some(mut stdin) = child.stdin.take() {
        let _ = stdin.write_all(k_config.as_bytes());
        let _ = stdin.flush();
    }
    Ok(child)
}

const OTHER_CAP: usize = 64 * 1024;

fn push_capped(buf: &mut String, line: &str, cap: usize) {
    if buf.len() >= cap {
        return;
    }
    let remaining = cap - buf.len();
    if line.len() + 1 <= remaining {
        buf.push_str(line);
        buf.push('\n');
    } else {
        let mut cut = remaining.saturating_sub(1);
        while cut > 0 && !line.is_char_boundary(cut) {
            cut -= 1;
        }
        buf.push_str(&line[..cut]);
        buf.push('\n');
    }
}

fn scrub(text: &str, key: &str) -> String {
    if key.is_empty() {
        return text.to_string();
    }
    text.replace(key, "***")
}

fn extract_delta(obj: &serde_json::Value) -> Option<String> {
    let choices = obj.get("choices")?.as_array()?;
    let first = choices.first()?;
    let delta = first.get("delta")?;
    let content = delta.get("content")?;
    content.as_str().map(|s| s.to_string())
}

fn extract_message(obj: &serde_json::Value) -> Option<String> {
    let choices = obj.get("choices")?.as_array()?;
    let first = choices.first()?;
    let msg = first.get("message")?;
    msg.get("content")?.as_str().map(|s| s.to_string())
}

fn fetch_model(program: &str, base_url: &str, key: &str) -> Option<String> {
    let k_config = build_models_k_config(base_url, key);
    let mut child = spawn_curl(program, &k_config, 5).ok()?;
    let stdout = child.stdout.take();
    let stderr = child.stderr.take();
    let err_handle = std::thread::spawn(move || {
        let mut s = String::new();
        if let Some(mut e) = stderr {
            let _ = e.read_to_string(&mut s);
        }
        s
    });
    let mut out = String::new();
    if let Some(mut o) = stdout {
        let _ = o.read_to_string(&mut out);
    }
    let status = child.wait().ok();
    let _ = err_handle.join();
    if !status.map(|s| s.success()).unwrap_or(false) {
        return None;
    }
    let obj: serde_json::Value = serde_json::from_str(&out).ok()?;
    let items = obj.get("data")?.as_array()?;
    for item in items {
        if let Some(id) = item.get("id").and_then(|v| v.as_str()) {
            let id = id.trim();
            if !id.is_empty() {
                return Some(id.to_string());
            }
        }
    }
    None
}

fn run_chat(
    request: AiRequest,
    program: String,
    k_config: String,
    body_path: PathBuf,
    api_key: String,
    on_delta: Option<Box<dyn Fn(&str) + Send>>,
    on_done: Box<dyn FnOnce(Result<String, String>) + Send>,
) {
    let mut child = match spawn_curl(&program, &k_config, 60) {
        Ok(c) => c,
        Err(e) => {
            let _ = std::fs::remove_file(&body_path);
            if !request.cancelled() {
                on_done(Err(friendly_error(&format!("cannot start curl: {}", e))));
            }
            return;
        }
    };
    let stdout = child.stdout.take();
    let stderr = child.stderr.take();
    if !request.set_child(child) {
        let _ = std::fs::remove_file(&body_path);
        return;
    }
    let stderr_handle = std::thread::spawn(move || {
        let mut s = String::new();
        if let Some(mut e) = stderr {
            let _ = e.read_to_string(&mut s);
        }
        s
    });
    let mut full = String::new();
    let mut got_any = false;
    let mut other = String::new();
    if let Some(out) = stdout {
        let reader = BufReader::new(out);
        for line in reader.lines() {
            if request.cancelled() {
                break;
            }
            let line = match line {
                Ok(l) => l,
                Err(_) => break,
            };
            let trimmed = line.trim();
            if trimmed.is_empty() {
                continue;
            }
            if let Some(data) = trimmed.strip_prefix("data:") {
                let data = data.trim();
                if data == "[DONE]" {
                    break;
                }
                if let Ok(obj) = serde_json::from_str::<serde_json::Value>(data) {
                    if let Some(piece) = extract_delta(&obj) {
                        if !piece.is_empty() {
                            got_any = true;
                            full.push_str(&piece);
                            if let Some(cb) = on_delta.as_ref() {
                                if !request.cancelled() {
                                    cb(&piece);
                                }
                            }
                        }
                    }
                }
            } else if !trimmed.starts_with(':')
                && !trimmed.starts_with("event:")
                && !trimmed.starts_with("id:")
            {
                push_capped(&mut other, &line, OTHER_CAP);
            }
        }
    }
    let status = match request.take_child() {
        Some(mut c) => c.wait().ok(),
        None => None,
    };
    let stderr_text = stderr_handle.join().unwrap_or_default();
    let _ = std::fs::remove_file(&body_path);
    if request.cancelled() {
        return;
    }
    let code = status.and_then(|s| s.code());
    if code != Some(0) {
        let raw = if stderr_text.trim().is_empty() {
            match code {
                Some(c) => format!("curl exited with status {}", c),
                None => "curl was terminated".to_string(),
            }
        } else {
            stderr_text
        };
        let msg = friendly_error(&scrub(&raw, &api_key));
        on_done(Err(msg));
        return;
    }
    if !got_any && !other.trim().is_empty() {
        if let Ok(obj) = serde_json::from_str::<serde_json::Value>(other.trim()) {
            if let Some(piece) = extract_message(&obj) {
                if !piece.is_empty() {
                    got_any = true;
                    full.push_str(&piece);
                    if let Some(cb) = on_delta.as_ref() {
                        if !request.cancelled() {
                            cb(&piece);
                        }
                    }
                }
            } else if let Some(err) = obj.get("error") {
                let msg = err
                    .get("message")
                    .and_then(|v| v.as_str())
                    .unwrap_or("error");
                on_done(Err(friendly_error(&scrub(msg, &api_key))));
                return;
            }
        }
    }
    if got_any {
        on_done(Ok(full));
    } else {
        on_done(Err("The AI cluster sent an invalid response".to_string()));
    }
}

/// Port of `_clean_command`: reduce model output to one command line.
pub fn clean_command(text: &str) -> String {
    if text.is_empty() {
        return String::new();
    }
    let normalized = text.replace("\r\n", "\n").replace('\r', "\n");
    let mut cleaned: Vec<String> = Vec::new();
    for line in normalized.split('\n') {
        let mut s = line.trim().to_string();
        if s.is_empty() {
            continue;
        }
        if s.starts_with("```") {
            continue;
        }
        if let Some(rest) = s.strip_prefix("$ ") {
            s = rest.trim().to_string();
        } else if let Some(rest) = s.strip_prefix('$') {
            s = rest.trim().to_string();
        }
        if s.len() >= 2 && s.starts_with('`') && s.ends_with('`') {
            s = s[1..s.len() - 1].trim().to_string();
        }
        if !s.is_empty() {
            cleaned.push(s);
        }
    }
    if cleaned.is_empty() {
        return String::new();
    }
    let mut logical: Vec<String> = Vec::new();
    let mut buf = String::new();
    for s in cleaned {
        if !buf.is_empty() {
            buf.push(' ');
            buf.push_str(&s);
        } else {
            buf = s;
        }
        if buf.ends_with('\\') {
            buf.pop();
            buf = buf.trim_end().to_string();
            continue;
        }
        logical.push(buf.trim().to_string());
        buf = String::new();
    }
    if !buf.trim().is_empty() {
        logical.push(buf.trim().to_string());
    }
    logical.into_iter().next().unwrap_or_default()
}

/// Port of `_friendly_error`: short plain words, never the key.
pub fn friendly_error(raw: &str) -> String {
    let text = raw.trim();
    if text.is_empty() {
        return "AI request failed".to_string();
    }
    let lower = text.to_lowercase();
    if lower.contains("failed to connect")
        || lower.contains("connection refused")
        || lower.contains("refused")
    {
        return "The AI cluster did not answer (connection refused)".to_string();
    }
    if lower.contains("timed out")
        || lower.contains("timeout")
        || lower.contains("operation too slow")
    {
        return "The AI cluster did not answer (timeout)".to_string();
    }
    if lower.contains("could not resolve")
        || lower.contains("name or service")
        || lower.contains("nodename")
        || lower.contains("resolve host")
    {
        return "The AI cluster address could not be resolved".to_string();
    }
    if lower.contains("curl: (22)") || lower.contains("http error") || lower.contains("returned error")
    {
        return "The AI cluster answered with an error".to_string();
    }
    let first = text.lines().next().unwrap_or("").trim();
    if first.is_empty() {
        "AI request failed".to_string()
    } else {
        format!("AI request failed: {}", first)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::mpsc;
    use std::time::Duration;

    fn temp_dir(tag: &str) -> PathBuf {
        let n = TMP_COUNTER.fetch_add(1, Ordering::SeqCst);
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        let dir = std::env::temp_dir().join(format!(
            "vaanam-ai-test-{}-{}-{}-{}",
            tag,
            std::process::id(),
            nanos,
            n
        ));
        let _ = std::fs::create_dir_all(&dir);
        dir
    }

    fn write_script(dir: &Path, name: &str, body: &str) -> String {
        use std::os::unix::fs::PermissionsExt;
        let path = dir.join(name);
        if let Ok(mut f) = std::fs::File::create(&path) {
            let _ = f.write_all(body.as_bytes());
            let _ = f.sync_all();
        }
        if let Ok(meta) = std::fs::metadata(&path) {
            let mut perms = meta.permissions();
            perms.set_mode(0o755);
            let _ = std::fs::set_permissions(&path, perms);
        }
        path.to_string_lossy().to_string()
    }

    fn settings(base: &str) -> AiSettings {
        AiSettings {
            enabled: true,
            base_url: base.to_string(),
            model: "test-model".to_string(),
            api_key: "sk-secret-key-123".to_string(),
        }
    }

    fn ctx() -> AiContext {
        AiContext {
            shell: "/bin/bash".to_string(),
            cwd: "/tmp".to_string(),
            recent: "ls\n".to_string(),
            mac: false,
        }
    }

    #[test]
    fn k_quote_escapes() {
        assert_eq!(k_quote("plain"), "\"plain\"");
        assert_eq!(k_quote("a\"b"), "\"a\\\"b\"");
        assert_eq!(k_quote("a\\b"), "\"a\\\\b\"");
        assert_eq!(k_quote("a\nb"), "\"a\\nb\"");
        assert_eq!(k_quote("a\tb"), "\"a\\tb\"");
    }

    #[test]
    fn clean_command_cases() {
        assert_eq!(clean_command("```bash\n$ ls -la\n```"), "ls -la");
        assert_eq!(clean_command("`echo hi`"), "echo hi");
        assert_eq!(clean_command("$ echo one\necho two"), "echo one");
        assert_eq!(clean_command("echo a \\\n  b"), "echo a b");
        assert_eq!(clean_command(""), "");
        assert_eq!(clean_command("```\n```"), "");
        assert_eq!(clean_command("  ls   -l  "), "ls   -l");
    }

    #[test]
    fn resolve_prefers_settings_and_env_order() {
        let env = |k: &str| -> Option<String> {
            match k {
                "VAANAM_AI_URL" => Some("http://vaanam:1/v1/".to_string()),
                "OPENAI_BASE_URL" => Some("http://openai:2/v1".to_string()),
                "VAANAM_AI_KEY" => Some("k1".to_string()),
                "OPENAI_API_KEY" => Some("k2".to_string()),
                _ => None,
            }
        };
        let s = resolve(
            AiSettings {
                enabled: true,
                base_url: "http://mine:3/v1/".to_string(),
                model: "m".to_string(),
                api_key: "mine".to_string(),
            },
            &env,
        );
        assert_eq!(s.base_url, "http://mine:3/v1");
        assert_eq!(s.api_key, "mine");

        let s2 = resolve(AiSettings::default(), &env);
        assert_eq!(s2.base_url, "http://vaanam:1/v1");
        assert_eq!(s2.api_key, "k1");

        let env2 = |k: &str| -> Option<String> {
            match k {
                "OPENAI_BASE_URL" => Some("http://openai:2/v1".to_string()),
                "OPENAI_API_KEY" => Some("k2".to_string()),
                _ => None,
            }
        };
        let s3 = resolve(AiSettings::default(), &env2);
        assert_eq!(s3.base_url, "http://openai:2/v1");
        assert_eq!(s3.api_key, "k2");
    }

    #[test]
    fn explain_streams_pieces() {
        let dir = temp_dir("explain");
        let script = write_script(
            &dir,
            "fake.sh",
            "#!/bin/sh\ncat > /dev/null\nprintf 'data: {\"choices\":[{\"delta\":{\"content\":\"one \"}}]}\\n'\nprintf 'data: {\"choices\":[{\"delta\":{\"content\":\"two \"}}]}\\n'\nprintf 'data: {\"choices\":[{\"delta\":{\"content\":\"three\"}}]}\\n'\nprintf 'data: [DONE]\\n'\n",
        );
        let client = AiClient::with_program(settings("http://127.0.0.1:9/v1"), &script);
        let (tx, rx) = mpsc::channel::<String>();
        let tx2 = tx.clone();
        let (dtx, drx) = mpsc::channel::<Result<String, String>>();
        let _req = client.explain(
            "boom",
            &ctx(),
            Box::new(move |piece| {
                let _ = tx2.send(piece.to_string());
            }),
            Box::new(move |res| {
                let _ = dtx.send(res);
            }),
        );
        let mut pieces = Vec::new();
        for _ in 0..3 {
            match rx.recv_timeout(Duration::from_secs(2)) {
                Ok(p) => pieces.push(p),
                Err(_) => break,
            }
        }
        assert_eq!(pieces, vec!["one ", "two ", "three"]);
        let done = drx.recv_timeout(Duration::from_secs(2)).expect("done");
        assert_eq!(done, Ok("one two three".to_string()));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn suggest_cleans_command() {
        let dir = temp_dir("suggest");
        let script = write_script(
            &dir,
            "fake.sh",
            "#!/bin/sh\ncat > /dev/null\nprintf 'data: {\"choices\":[{\"delta\":{\"content\":\"```bash\\\\n$ ls -la\\\\n```\"}}]}\\n'\nprintf 'data: [DONE]\\n'\n",
        );
        let client = AiClient::with_program(settings("http://127.0.0.1:9/v1"), &script);
        let (tx, rx) = mpsc::channel::<Result<String, String>>();
        let _req = client.suggest_command(
            "list files",
            &ctx(),
            Box::new(move |res| {
                let _ = tx.send(res);
            }),
        );
        let done = rx.recv_timeout(Duration::from_secs(2)).expect("done");
        assert_eq!(done, Ok("ls -la".to_string()));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn error_does_not_leak_key() {
        let dir = temp_dir("error");
        let script = write_script(
            &dir,
            "fake.sh",
            "#!/bin/sh\ncat > /dev/null\necho 'curl: (7) Failed to connect' >&2\nexit 7\n",
        );
        let client = AiClient::with_program(settings("http://127.0.0.1:9/v1"), &script);
        let (tx, rx) = mpsc::channel::<Result<String, String>>();
        let _req = client.suggest_command(
            "list files",
            &ctx(),
            Box::new(move |res| {
                let _ = tx.send(res);
            }),
        );
        let done = rx.recv_timeout(Duration::from_secs(2)).expect("done");
        let err = done.err().expect("error");
        assert!(err.contains("did not answer"), "err: {}", err);
        assert!(!err.contains("sk-secret-key-123"), "err: {}", err);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn cancel_stops_callbacks() {
        let dir = temp_dir("cancel");
        let script = write_script(
            &dir,
            "fake.sh",
            "#!/bin/sh\ncat > /dev/null\nexec sleep 30\nprintf 'data: [DONE]\\n'\n",
        );
        let client = AiClient::with_program(settings("http://127.0.0.1:9/v1"), &script);
        let (tx, rx) = mpsc::channel::<Result<String, String>>();
        let req = client.suggest_command(
            "list files",
            &ctx(),
            Box::new(move |res| {
                let _ = tx.send(res);
            }),
        );
        std::thread::sleep(Duration::from_millis(100));
        req.cancel();
        assert!(req.cancelled());
        match rx.recv_timeout(Duration::from_millis(500)) {
            Ok(v) => panic!("unexpected callback: {:?}", v),
            Err(_) => {}
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn k_quote_empty_and_unicode() {
        assert_eq!(k_quote(""), "\"\"");
        assert_eq!(k_quote("தமிழ்"), "\"தமிழ்\"");
        assert_eq!(k_quote("😀"), "\"😀\"");
        assert_eq!(k_quote("e\u{0301}"), "\"e\u{0301}\"");
        assert_eq!(k_quote("a\rb"), "\"a\\rb\"");
        assert_eq!(k_quote("a\\\"b"), "\"a\\\\\\\"b\"");
    }

    #[test]
    fn clean_command_unicode_and_long_input() {
        assert_eq!(clean_command("`தமிழ்`"), "தமிழ்");
        assert_eq!(clean_command("`😀`"), "😀");
        assert_eq!(clean_command("`e\u{0301}`"), "e\u{0301}");
        assert_eq!(clean_command("echo தமிழ்"), "echo தமிழ்");
        assert_eq!(clean_command("echo 😀"), "echo 😀");
        assert_eq!(clean_command("echo e\u{0301}"), "echo e\u{0301}");
        let long = "a".repeat(10000);
        assert_eq!(clean_command(&long), long);
        assert_eq!(clean_command("echo \\"), "echo");
        assert_eq!(clean_command("echo \\\n"), "echo");
        assert_eq!(clean_command("echo \\\n\\\n"), "echo");
    }

    #[test]
    fn tail_chars_edges() {
        assert_eq!(tail_chars("", 0), "");
        assert_eq!(tail_chars("abc", 0), "");
        assert_eq!(tail_chars("abc", 3), "abc");
        assert_eq!(tail_chars("abc", 2), "bc");
        assert_eq!(tail_chars("😀😀😀", 2), "😀😀");
        assert_eq!(tail_chars("தமிழ்", 2), "ழ்");
        assert_eq!(tail_chars("e\u{0301}x", 2), "\u{0301}x");
        let long = "z".repeat(5000);
        assert_eq!(tail_chars(&long, 3000), "z".repeat(3000));
    }

    #[test]
    fn basename_and_shell_name_edges() {
        assert_eq!(basename(""), "");
        assert_eq!(basename("/bin/bash"), "bash");
        assert_eq!(basename("a/b/"), "b");
        assert_eq!(basename("/tmp/தமிழ்"), "தமிழ்");
        assert_eq!(basename("/tmp/😀"), "😀");
        let mut c = ctx();
        c.shell = "   ".to_string();
        assert_eq!(shell_name(&c), "bash");
        c.shell = "/usr/bin/zsh".to_string();
        assert_eq!(shell_name(&c), "zsh");
        c.shell = "/bin/தமிழ்".to_string();
        assert_eq!(shell_name(&c), "தமிழ்");
    }

    #[test]
    fn os_label_both() {
        let mut c = ctx();
        c.mac = false;
        assert_eq!(os_label(&c), "Linux");
        c.mac = true;
        assert_eq!(os_label(&c), "macOS");
    }

    #[test]
    fn resolve_empty_and_whitespace() {
        let none = |_k: &str| -> Option<String> { None };
        let s = resolve(AiSettings::default(), &none);
        assert_eq!(s.base_url, "");
        assert_eq!(s.api_key, "");

        let s2 = resolve(
            AiSettings {
                enabled: true,
                base_url: "   ".to_string(),
                model: "m".to_string(),
                api_key: "   ".to_string(),
            },
            &none,
        );
        assert_eq!(s2.base_url, "");
        assert_eq!(s2.api_key, "");

        let env = |k: &str| -> Option<String> {
            match k {
                "VAANAM_AI_URL" => Some("   ".to_string()),
                "OPENAI_BASE_URL" => Some("http://openai:2/v1///".to_string()),
                "VAANAM_AI_KEY" => Some("   ".to_string()),
                "OPENAI_API_KEY" => Some("k2".to_string()),
                _ => None,
            }
        };
        let s3 = resolve(AiSettings::default(), &env);
        assert_eq!(s3.base_url, "http://openai:2/v1");
        assert_eq!(s3.api_key, "k2");
    }

    #[test]
    fn friendly_error_cases() {
        assert_eq!(friendly_error(""), "AI request failed");
        assert_eq!(friendly_error("   "), "AI request failed");
        assert_eq!(
            friendly_error("curl: (7) Failed to connect"),
            "The AI cluster did not answer (connection refused)"
        );
        assert_eq!(
            friendly_error("curl: (28) Operation timed out"),
            "The AI cluster did not answer (timeout)"
        );
        assert_eq!(
            friendly_error("curl: (6) Could not resolve host"),
            "The AI cluster address could not be resolved"
        );
        assert_eq!(
            friendly_error("curl: (22) The requested URL returned error: 401"),
            "The AI cluster answered with an error"
        );
        assert_eq!(
            friendly_error("HTTP error 500"),
            "The AI cluster answered with an error"
        );
        assert_eq!(
            friendly_error("boom\nsecond line"),
            "AI request failed: boom"
        );
        assert_eq!(
            friendly_error("தமிழ்"),
            "AI request failed: தமிழ்"
        );
    }

    #[test]
    fn extract_delta_and_message_wrong_types() {
        let good = serde_json::json!({"choices":[{"delta":{"content":"hi"}}]});
        assert_eq!(extract_delta(&good), Some("hi".to_string()));
        let good_msg = serde_json::json!({"choices":[{"message":{"content":"hello"}}]});
        assert_eq!(extract_message(&good_msg), Some("hello".to_string()));

        let cases = vec![
            serde_json::json!({}),
            serde_json::json!({"choices": null}),
            serde_json::json!({"choices": "nope"}),
            serde_json::json!({"choices": []}),
            serde_json::json!({"choices": [null]}),
            serde_json::json!({"choices": [{"delta": null}]}),
            serde_json::json!({"choices": [{"delta": {"content": null}}]}),
            serde_json::json!({"choices": [{"delta": {"content": 42}}]}),
            serde_json::json!({"choices": [{"delta": {"content": ["x"]}}]}),
        ];
        for c in cases {
            assert_eq!(extract_delta(&c), None, "delta case: {}", c);
        }
        let msg_cases = vec![
            serde_json::json!({}),
            serde_json::json!({"choices": null}),
            serde_json::json!({"choices": "nope"}),
            serde_json::json!({"choices": []}),
            serde_json::json!({"choices": [null]}),
            serde_json::json!({"choices": [{"message": null}]}),
            serde_json::json!({"choices": [{"message": {"content": null}}]}),
            serde_json::json!({"choices": [{"message": {"content": 42}}]}),
            serde_json::json!({"choices": [{"message": {"content": ["x"]}}]}),
        ];
        for c in msg_cases {
            assert_eq!(extract_message(&c), None, "message case: {}", c);
        }
    }

    #[test]
    fn scrub_cases() {
        assert_eq!(scrub("hello", ""), "hello");
        assert_eq!(scrub("hello", "x"), "hello");
        assert_eq!(scrub("sk-secret-key-123", "sk-secret-key-123"), "***");
        assert_eq!(scrub("a sk b sk", "sk"), "a *** b ***");
        assert_eq!(scrub("தமிழ்", "தமிழ்"), "***");
        assert_eq!(scrub("", "k"), "");
    }

    #[test]
    fn build_k_configs_auth_and_paths() {
        let path = Path::new("/tmp/vaanam body.json");
        let no_key = build_chat_k_config("http://x/v1", "", path);
        assert!(no_key.contains("url = \"http://x/v1/chat/completions\""));
        assert!(no_key.contains("request = \"POST\""));
        assert!(no_key.contains("header = \"Content-Type: application/json\""));
        assert!(no_key.contains("header = \"Accept: text/event-stream\""));
        assert!(!no_key.contains("Authorization"));
        assert!(no_key.contains("data-binary = \"@/tmp/vaanam body.json\""));

        let with_key = build_chat_k_config("http://x/v1", "sk-1", path);
        assert!(with_key.contains("header = \"Authorization: Bearer sk-1\""));

        let models_no_key = build_models_k_config("http://x/v1", "");
        assert!(models_no_key.contains("url = \"http://x/v1/models\""));
        assert!(models_no_key.contains("request = \"GET\""));
        assert!(models_no_key.contains("header = \"Accept: application/json\""));
        assert!(!models_no_key.contains("Authorization"));

        let models_key = build_models_k_config("http://x/v1", "sk-2");
        assert!(models_key.contains("header = \"Authorization: Bearer sk-2\""));
    }

    #[test]
    fn write_body_file_creates_private_distinct_files() {
        use std::os::unix::fs::PermissionsExt;
        let body = "{\"x\":\"தமிழ் 😀\"}";
        let p1 = write_body_file(body).expect("first file");
        let p2 = write_body_file(body).expect("second file");
        assert_ne!(p1, p2);
        assert_eq!(std::fs::read_to_string(&p1).expect("read p1"), body);
        assert_eq!(std::fs::read_to_string(&p2).expect("read p2"), body);
        let mode1 = std::fs::metadata(&p1).expect("meta p1").permissions().mode() & 0o777;
        let mode2 = std::fs::metadata(&p2).expect("meta p2").permissions().mode() & 0o777;
        assert_eq!(mode1, 0o600);
        assert_eq!(mode2, 0o600);
        let _ = std::fs::remove_file(&p1);
        let _ = std::fs::remove_file(&p2);
    }

    #[test]
    fn fetch_model_missing_program_returns_none() {
        let missing = "/nonexistent/vaanam-no-such-curl";
        assert_eq!(fetch_model(missing, "http://127.0.0.1:9/v1", "k"), None);
    }

    #[test]
    fn client_enabled_and_request_cancel() {
        let off = AiClient::new(AiSettings {
            enabled: false,
            base_url: "http://x/v1".to_string(),
            model: "m".to_string(),
            api_key: "k".to_string(),
        });
        assert!(!off.enabled());
        let no_url = AiClient::new(AiSettings {
            enabled: true,
            base_url: "".to_string(),
            model: "m".to_string(),
            api_key: "k".to_string(),
        });
        assert!(!no_url.enabled());
        let on = AiClient::new(settings("http://x/v1"));
        assert!(on.enabled());

        let req = AiRequest::new();
        assert!(!req.cancelled());
        req.cancel();
        assert!(req.cancelled());
        req.cancel();
        assert!(req.cancelled());
    }

    #[test]
    fn suggest_messages_structure_and_truncation() {
        let mut c = ctx();
        c.cwd = "".to_string();
        c.recent = "a".repeat(4000);
        let msgs = suggest_messages("list files", &c);
        assert_eq!(msgs.len(), 2);
        assert_eq!(msgs[0]["role"], "system");
        assert_eq!(msgs[1]["role"], "user");
        let sys = msgs[0]["content"].as_str().expect("system content");
        assert!(sys.contains("Linux"));
        assert!(sys.contains("bash"));
        let user = msgs[1]["content"].as_str().expect("user content");
        assert!(user.contains("Working directory: (unknown)"));
        assert!(user.contains("Request: list files"));
        assert!(user.contains(&"a".repeat(3000)));
        assert!(!user.contains(&"a".repeat(3001)));
    }

    #[test]
    fn suggest_returns_before_model_lookup() {
        let dir = temp_dir("slowmodel");
        let script = write_script(
            &dir,
            "fake.sh",
            "#!/bin/sh\ncfg=$(cat)\ncase \"$cfg\" in\n  *\"/models\"*) sleep 2; printf '{\"data\":[{\"id\":\"m1\"}]}' ;;\n  *) printf 'data: {\"choices\":[{\"delta\":{\"content\":\"ls\"}}]}\\n'; printf 'data: [DONE]\\n' ;;\nesac\n",
        );
        let mut s = settings("http://127.0.0.1:9/v1");
        s.model = String::new();
        let client = AiClient::with_program(s, &script);
        let (tx, rx) = mpsc::channel::<Result<String, String>>();
        let start = std::time::Instant::now();
        let _req = client.suggest_command(
            "list files",
            &ctx(),
            Box::new(move |res| {
                let _ = tx.send(res);
            }),
        );
        let elapsed = start.elapsed();
        assert!(
            elapsed < Duration::from_millis(200),
            "call blocked for {:?}",
            elapsed
        );
        let done = rx.recv_timeout(Duration::from_secs(6)).expect("done");
        assert_eq!(done, Ok("ls".to_string()));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn other_buffer_capped() {
        let mut buf = String::new();
        let big = "x".repeat(100_000);
        push_capped(&mut buf, &big, OTHER_CAP);
        assert!(buf.len() <= OTHER_CAP);
        assert!(buf.len() >= OTHER_CAP - 2);
        push_capped(&mut buf, "more", OTHER_CAP);
        assert!(buf.len() <= OTHER_CAP);
        let mut buf2 = String::new();
        push_capped(&mut buf2, "short", OTHER_CAP);
        assert_eq!(buf2, "short\n");
    }

    // review-fix: resolve_model runs in worker thread, not caller
    #[test]
    fn explain_returns_before_model_lookup() {
        let dir = temp_dir("slowmodel-explain");
        let script = write_script(
            &dir,
            "fake.sh",
            "#!/bin/sh\ncfg=$(cat)\ncase \"$cfg\" in\n  *\"/models\"*) sleep 2; printf '{\"data\":[{\"id\":\"m1\"}]}' ;;\n  *) printf 'data: {\"choices\":[{\"delta\":{\"content\":\"ok\"}}]}\\n'; printf 'data: [DONE]\\n' ;;\nesac\n",
        );
        let mut s = settings("http://127.0.0.1:9/v1");
        s.model = String::new();
        let client = AiClient::with_program(s, &script);
        let (tx, rx) = mpsc::channel::<Result<String, String>>();
        let start = std::time::Instant::now();
        let _req = client.explain(
            "boom",
            &ctx(),
            Box::new(|_piece| {}),
            Box::new(move |res| {
                let _ = tx.send(res);
            }),
        );
        let elapsed = start.elapsed();
        assert!(
            elapsed < Duration::from_millis(200),
            "explain blocked for {:?}",
            elapsed
        );
        let done = rx.recv_timeout(Duration::from_secs(6)).expect("done");
        assert_eq!(done, Ok("ok".to_string()));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn explain_messages_structure_and_truncation() {
        let mut c = ctx();
        c.cwd = "".to_string();
        let text = "b".repeat(7000);
        let msgs = explain_messages(&text, &c);
        assert_eq!(msgs.len(), 2);
        assert_eq!(msgs[0]["role"], "system");
        assert_eq!(msgs[1]["role"], "user");
        let user = msgs[1]["content"].as_str().expect("user content");
        assert!(user.contains("Working directory: (unknown)"));
        assert!(user.contains("Shell: bash"));
        assert!(user.contains(&"b".repeat(6000)));
        assert!(!user.contains(&"b".repeat(6001)));
    }
}
