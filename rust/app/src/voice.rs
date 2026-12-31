//! Voice engine: microphone capture, speech to text, speech output.
//! No GTK, no glib. Threads talk to the engine through an mpsc channel.

use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpStream, ToSocketAddrs};
use std::path::PathBuf;
use std::process::{Child, ChildStdout, Command, Stdio};
use std::sync::atomic::{AtomicBool, AtomicI32, AtomicU64, Ordering};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use serde_json::{json, Value};

use crate::os::is_mac;

// ---------------------------------------------------------------- config

#[derive(Debug, Clone, PartialEq)]
pub struct VoiceConfig {
    pub enabled: bool,
    pub stt_url: String,
    pub tts_url: String,
    pub speak: bool,
    pub language: String,
    pub max_seconds: u32,
    pub record_command: String,
    pub whisper_model: String,
}

impl VoiceConfig {
    pub fn defaults(mac: bool) -> Self {
        VoiceConfig {
            enabled: true,
            stt_url: if mac {
                "local://whisper".to_string()
            } else {
                "tcp://127.0.0.1:10300".to_string()
            },
            tts_url: if mac {
                "local://say".to_string()
            } else {
                "tcp://127.0.0.1:10200".to_string()
            },
            speak: true,
            language: "en".to_string(),
            max_seconds: 12,
            record_command: String::new(),
            whisper_model: String::new(),
        }
    }

    pub fn from_json(v: &Value, mac: bool) -> Self {
        let mut c = Self::defaults(mac);
        let obj = match v.as_object() {
            Some(o) => o,
            None => return c,
        };
        if let Some(b) = obj.get("enabled").and_then(|x| x.as_bool()) {
            c.enabled = b;
        }
        if let Some(s) = obj.get("stt_url").and_then(|x| x.as_str()) {
            c.stt_url = s.to_string();
        }
        if let Some(s) = obj.get("tts_url").and_then(|x| x.as_str()) {
            c.tts_url = s.to_string();
        }
        if let Some(b) = obj.get("speak").and_then(|x| x.as_bool()) {
            c.speak = b;
        }
        if let Some(s) = obj.get("language").and_then(|x| x.as_str()) {
            c.language = s.to_string();
        }
        if let Some(n) = obj.get("max_seconds").and_then(|x| x.as_u64()) {
            c.max_seconds = n.min(u32::MAX as u64) as u32;
        }
        if let Some(s) = obj.get("record_command").and_then(|x| x.as_str()) {
            c.record_command = s.to_string();
        }
        if let Some(s) = obj.get("whisper_model").and_then(|x| x.as_str()) {
            c.whisper_model = s.to_string();
        }
        c
    }
}

// ---------------------------------------------------------------- helpers

fn cut_at(s: &str, max_bytes: usize) -> &str {
    if s.len() <= max_bytes {
        return s;
    }
    let mut end = max_bytes;
    while end > 0 && !s.is_char_boundary(end) {
        end -= 1;
    }
    &s[..end]
}

fn tail_at(s: &str, max_bytes: usize) -> &str {
    if s.len() <= max_bytes {
        return s;
    }
    let mut start = s.len() - max_bytes;
    while start < s.len() && !s.is_char_boundary(start) {
        start += 1;
    }
    &s[start..]
}

fn short_err(e: &dyn std::fmt::Display) -> String {
    let s = e.to_string();
    let mut out = String::new();
    for w in s.split_whitespace() {
        if !out.is_empty() {
            out.push(' ');
        }
        out.push_str(w);
    }
    if out.len() > 140 {
        let end = cut_at(&out, 137).len();
        out.truncate(end);
        out.push_str("...");
    }
    out
}

fn err_msg(s: &str) -> String {
    let mut out = String::new();
    for w in s.split_whitespace() {
        if !out.is_empty() {
            out.push(' ');
        }
        out.push_str(w);
    }
    let mut up = out.to_uppercase();
    if up.len() > 160 {
        let end = cut_at(&up, 157).len();
        up.truncate(end);
        up.push_str("...");
    }
    up
}

fn has_program(name: &str) -> bool {
    if name.contains('/') {
        return is_executable(std::path::Path::new(name));
    }
    if let Some(path) = std::env::var_os("PATH") {
        for dir in std::env::split_paths(&path) {
            if is_executable(&dir.join(name)) {
                return true;
            }
        }
    }
    false
}

fn is_executable(p: &std::path::Path) -> bool {
    use std::os::unix::fs::PermissionsExt;
    match std::fs::metadata(p) {
        Ok(m) => m.is_file() && (m.permissions().mode() & 0o111) != 0,
        Err(_) => false,
    }
}

// ---------------------------------------------------------------- pure argv tables

#[allow(dead_code)]
pub fn recorder_argv(
    mac: bool,
    has: &dyn Fn(&str) -> bool,
    rate: u32,
    channels: u32,
    custom: &str,
) -> Option<Vec<String>> {
    let parts: Vec<String> = custom.split_whitespace().map(|s| s.to_string()).collect();
    if !parts.is_empty() {
        return Some(parts);
    }
    if mac {
        if has("sox") {
            return Some(vec![
                "sox".into(), "-q".into(), "-d".into(), "-t".into(), "raw".into(),
                "-r".into(), rate.to_string(), "-c".into(), channels.to_string(),
                "-e".into(), "signed".into(), "-b".into(), "16".into(), "-".into(),
            ]);
        }
        if has("ffmpeg") {
            return Some(vec![
                "ffmpeg".into(), "-loglevel".into(), "quiet".into(), "-f".into(),
                "avfoundation".into(), "-i".into(), ":0".into(), "-ar".into(),
                rate.to_string(), "-ac".into(), channels.to_string(), "-f".into(),
                "s16le".into(), "-".into(),
            ]);
        }
        return None;
    }
    if has("pw-record") {
        return Some(vec![
            "pw-record".into(), "--rate".into(), rate.to_string(), "--channels".into(),
            channels.to_string(), "--format".into(), "s16".into(), "-".into(),
        ]);
    }
    if has("parecord") {
        return Some(vec![
            "parecord".into(), format!("--rate={}", rate), format!("--channels={}", channels),
            "--format=s16le".into(), "--raw".into(),
        ]);
    }
    if has("arecord") {
        return Some(vec![
            "arecord".into(), "-q".into(), "-f".into(), "S16_LE".into(), "-r".into(),
            rate.to_string(), "-c".into(), channels.to_string(), "-t".into(), "raw".into(),
        ]);
    }
    None
}

#[allow(dead_code)]
pub fn player_argv(
    mac: bool,
    has: &dyn Fn(&str) -> bool,
    rate: u32,
    channels: u32,
) -> Option<Vec<String>> {
    if mac {
        if has("sox") {
            return Some(vec![
                "sox".into(), "-q".into(), "-t".into(), "raw".into(), "-r".into(),
                rate.to_string(), "-c".into(), channels.to_string(), "-e".into(),
                "signed".into(), "-b".into(), "16".into(), "-".into(), "-d".into(),
            ]);
        }
        if has("ffplay") {
            return Some(vec![
                "ffplay".into(), "-loglevel".into(), "quiet".into(), "-nodisp".into(),
                "-autoexit".into(), "-f".into(), "s16le".into(), "-ar".into(),
                rate.to_string(), "-ac".into(), channels.to_string(), "-i".into(),
                "-".into(),
            ]);
        }
        return None;
    }
    if has("pw-play") {
        return Some(vec![
            "pw-play".into(), "--rate".into(), rate.to_string(), "--channels".into(),
            channels.to_string(), "--format".into(), "s16".into(), "-".into(),
        ]);
    }
    if has("paplay") {
        return Some(vec![
            "paplay".into(), "--raw".into(), format!("--rate={}", rate),
            format!("--channels={}", channels), "--format=s16le".into(),
        ]);
    }
    if has("aplay") {
        return Some(vec![
            "aplay".into(), "-q".into(), "-f".into(), "S16_LE".into(), "-r".into(),
            rate.to_string(), "-c".into(), channels.to_string(), "-t".into(), "raw".into(),
        ]);
    }
    None
}

#[allow(dead_code)]
pub fn wav_bytes(pcm: &[u8], rate: u32, channels: u16) -> Vec<u8> {
    let data_len = pcm.len() as u32;
    let byte_rate = rate.wrapping_mul(channels as u32).wrapping_mul(2);
    let block_align = channels.wrapping_mul(2);
    let mut out = Vec::with_capacity(44 + pcm.len());
    out.extend_from_slice(b"RIFF");
    out.extend_from_slice(&(36u32.wrapping_add(data_len)).to_le_bytes());
    out.extend_from_slice(b"WAVE");
    out.extend_from_slice(b"fmt ");
    out.extend_from_slice(&16u32.to_le_bytes());
    out.extend_from_slice(&1u16.to_le_bytes());
    out.extend_from_slice(&channels.to_le_bytes());
    out.extend_from_slice(&rate.to_le_bytes());
    out.extend_from_slice(&byte_rate.to_le_bytes());
    out.extend_from_slice(&block_align.to_le_bytes());
    out.extend_from_slice(&16u16.to_le_bytes());
    out.extend_from_slice(b"data");
    out.extend_from_slice(&data_len.to_le_bytes());
    out.extend_from_slice(pcm);
    out
}

#[allow(dead_code)]
pub fn rms_level(pcm: &[u8]) -> f32 {
    let n = pcm.len() / 2;
    if n == 0 {
        return 0.0;
    }
    let mut total = 0.0f64;
    for i in 0..n {
        let lo = pcm[i * 2] as i16 as i32;
        let hi = (pcm[i * 2 + 1] as i16 as i32) << 8;
        let s = (lo | hi) as i16 as f64;
        total += s * s;
    }
    let rms = (total / n as f64).sqrt();
    let level = (rms / 32768.0) as f32;
    if level < 0.0 {
        0.0
    } else if level > 1.0 {
        1.0
    } else {
        level
    }
}

#[allow(dead_code)]
pub fn is_silence(pcm: &[u8], threshold: f32) -> bool {
    rms_level(pcm) < threshold
}

#[allow(dead_code)]
pub fn clean_transcript(text: &str) -> String {
    // Drop bracketed, parenthesized and asterisk noise marks.
    let mut stripped = String::with_capacity(text.len());
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        let close = match c {
            '[' => Some(']'),
            '(' => Some(')'),
            '*' => Some('*'),
            _ => None,
        };
        if let Some(end) = close {
            let mut inner = String::new();
            let mut closed = false;
            while let Some(d) = chars.next() {
                if d == end {
                    closed = true;
                    break;
                }
                inner.push(d);
            }
            if closed {
                stripped.push(' ');
                continue;
            }
            // Not closed: keep the original text.
            stripped.push(c);
            stripped.push_str(&inner);
            continue;
        }
        stripped.push(c);
    }
    let mut out = String::new();
    for w in stripped.split_whitespace() {
        if !out.is_empty() {
            out.push(' ');
        }
        out.push_str(w);
    }
    while out.ends_with('.') {
        out.pop();
    }
    let out = out.trim().to_string();
    if !out.chars().any(|c| c.is_alphanumeric()) {
        return String::new();
    }
    out
}

#[allow(dead_code)]
pub fn whisper_argv(bin: &str, model: &str, wav: &str, language: &str) -> Vec<String> {
    vec![
        bin.to_string(),
        "-m".to_string(),
        model.to_string(),
        "-l".to_string(),
        language.to_string(),
        "-nt".to_string(),
        "-np".to_string(),
        "-sns".to_string(),
        "-f".to_string(),
        wav.to_string(),
    ]
}

#[allow(dead_code)]
pub fn parse_tcp(url: &str) -> Option<(String, u16)> {
    let rest = url.strip_prefix("tcp://")?;
    let (host, port_s) = rest.rsplit_once(':')?;
    if host.is_empty() || host.chars().any(|c| c.is_whitespace() || c == '/') {
        return None;
    }
    let port: u16 = port_s.parse().ok()?;
    if port == 0 {
        return None;
    }
    Some((host.to_string(), port))
}

#[allow(dead_code)]
pub fn say_argv(mac: bool, has: &dyn Fn(&str) -> bool, text: &str) -> Option<Vec<String>> {
    let t: String = text.trim().chars().take(300).collect();
    if t.is_empty() {
        return None;
    }
    if mac {
        return Some(vec!["/usr/bin/say".to_string(), t]);
    }
    if has("spd-say") {
        return Some(vec!["spd-say".to_string(), t]);
    }
    if has("espeak-ng") {
        return Some(vec!["espeak-ng".to_string(), t]);
    }
    if has("espeak") {
        return Some(vec!["espeak".to_string(), t]);
    }
    None
}

// ---------------------------------------------------------------- Wyoming protocol

#[allow(dead_code)]
pub fn wy_event(etype: &str, data: Option<&Value>, payload: &[u8]) -> Vec<u8> {
    let mut h = serde_json::Map::new();
    h.insert("type".to_string(), Value::String(etype.to_string()));
    let data_bytes = match data {
        Some(d) => serde_json::to_vec(d).unwrap_or_else(|_| b"{}".to_vec()),
        None => Vec::new(),
    };
    if !data_bytes.is_empty() {
        h.insert("data_length".to_string(), json!(data_bytes.len()));
    }
    if !payload.is_empty() {
        h.insert("payload_length".to_string(), json!(payload.len()));
    }
    let mut out = serde_json::to_vec(&Value::Object(h)).unwrap_or_default();
    out.push(b'\n');
    out.extend_from_slice(&data_bytes);
    out.extend_from_slice(payload);
    out
}

#[allow(dead_code)]
pub fn wy_read(reader: &mut impl BufRead) -> std::io::Result<(String, Value, Vec<u8>)> {
    let mut line = Vec::new();
    let n = reader.read_until(b'\n', &mut line)?;
    if n == 0 {
        return Err(std::io::Error::new(
            std::io::ErrorKind::UnexpectedEof,
            "connection closed",
        ));
    }
    let text = std::str::from_utf8(&line).map_err(|e| {
        std::io::Error::new(std::io::ErrorKind::InvalidData, e.to_string())
    })?;
    let header: Value = serde_json::from_str(text.trim()).map_err(|e| {
        std::io::Error::new(std::io::ErrorKind::InvalidData, e.to_string())
    })?;
    let etype = header
        .get("type")
        .and_then(|v| v.as_str())
        .ok_or_else(|| std::io::Error::new(std::io::ErrorKind::InvalidData, "missing type"))?
        .to_string();
    let mut data = header.get("data").cloned().unwrap_or_else(|| json!({}));
    let dl = header.get("data_length").and_then(|v| v.as_u64()).unwrap_or(0) as usize;
    if dl > 0 {
        let mut buf = vec![0u8; dl];
        reader.read_exact(&mut buf)?;
        if let Ok(extra) = serde_json::from_slice::<Value>(&buf) {
            if let Value::Object(extra_obj) = extra {
                if let Value::Object(ref mut m) = data {
                    for (k, v) in extra_obj {
                        m.insert(k, v);
                    }
                } else {
                    data = Value::Object(extra_obj);
                }
            }
        }
    }
    let pl = header.get("payload_length").and_then(|v| v.as_u64()).unwrap_or(0) as usize;
    let mut payload = Vec::new();
    if pl > 0 {
        payload = vec![0u8; pl];
        reader.read_exact(&mut payload)?;
    }
    Ok((etype, data, payload))
}

// ---------------------------------------------------------------- engine

pub enum VoiceEvent {
    State(&'static str),
    Level(f32),
    Text(String),
    Error(String),
}

struct RecShared {
    audio: Mutex<Vec<u8>>,
    stop: AtomicBool,
    taken: AtomicBool,
    heard: AtomicBool,
    any: AtomicBool,
}

pub struct Voice {
    cfg: VoiceConfig,
    data_dir: PathBuf,
    state: &'static str,
    tx: Sender<(u64, VoiceEvent)>,
    rx: Receiver<(u64, VoiceEvent)>,
    pending: Vec<VoiceEvent>,
    seq: u64,
    seq_shared: Arc<AtomicU64>,
    rec_pid: Arc<AtomicI32>,
    play_pid: Arc<AtomicI32>,
    rec_shared: Option<Arc<RecShared>>,
    rec_thread: Option<JoinHandle<()>>,
    play_thread: Option<JoinHandle<()>>,
}

impl Voice {
    pub fn new(cfg: VoiceConfig, data_dir: PathBuf) -> Self {
        let (tx, rx) = mpsc::channel();
        Voice {
            cfg,
            data_dir,
            state: "idle",
            tx,
            rx,
            pending: Vec::new(),
            seq: 0,
            seq_shared: Arc::new(AtomicU64::new(0)),
            rec_pid: Arc::new(AtomicI32::new(0)),
            play_pid: Arc::new(AtomicI32::new(0)),
            rec_shared: None,
            rec_thread: None,
            play_thread: None,
        }
    }

    pub fn available(&self) -> Result<(), String> {
        if !self.cfg.enabled {
            return Err("VOICE IS OFF (VOICE.ENABLED)".to_string());
        }
        let has = |n: &str| has_program(n);
        if recorder_argv(is_mac(), &has, 16000, 1, &self.cfg.record_command).is_none() {
            if is_mac() {
                return Err("NO RECORDER FOUND (INSTALL SOX)".to_string());
            }
            return Err("NO RECORDER FOUND (INSTALL PIPEWIRE-BIN OR ALSA-UTILS)".to_string());
        }
        let stt = self.cfg.stt_url.trim();
        if stt.is_empty() {
            return Err("VOICE.STT_URL IS NOT SET".to_string());
        }
        if stt == "local://whisper" {
            let model = if self.cfg.whisper_model.trim().is_empty() {
                self.data_dir.join("models").join("ggml-base.en.bin")
            } else {
                PathBuf::from(self.cfg.whisper_model.trim())
            };
            if !model.is_file() {
                return Err("WHISPER MODEL NOT FOUND".to_string());
            }
            if !has_program("whisper-cli") {
                return Err("WHISPER-CLI NOT FOUND".to_string());
            }
        }
        Ok(())
    }

    pub fn state(&self) -> &'static str {
        self.state
    }

    fn bump_seq(&mut self) -> u64 {
        self.seq += 1;
        self.seq_shared.store(self.seq, Ordering::SeqCst);
        self.seq
    }

    pub fn start(&mut self) -> Result<(), String> {
        self.available()?;
        if self.state != "idle" {
            return Err("VOICE IS BUSY".to_string());
        }
        let has = |n: &str| has_program(n);
        let argv = recorder_argv(is_mac(), &has, 16000, 1, &self.cfg.record_command)
            .ok_or_else(|| "NO RECORDER FOUND".to_string())?;
        let mut cmd = Command::new(&argv[0]);
        cmd.args(&argv[1..])
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::null());
        let mut child = cmd
            .spawn()
            .map_err(|e| err_msg(&format!("cannot start recorder: {}", short_err(&e))))?;
        let pid = child.id() as i32;
        let stdout = match child.stdout.take() {
            Some(s) => s,
            None => {
                let _ = child.kill();
                let _ = child.wait();
                return Err("CANNOT READ RECORDER OUTPUT".to_string());
            }
        };
        let seq = self.bump_seq();
        let shared = Arc::new(RecShared {
            audio: Mutex::new(Vec::new()),
            stop: AtomicBool::new(false),
            taken: AtomicBool::new(false),
            heard: AtomicBool::new(false),
            any: AtomicBool::new(false),
        });
        self.rec_shared = Some(shared.clone());
        self.rec_pid.store(pid, Ordering::SeqCst);
        let tx = self.tx.clone();
        let max_s = self.cfg.max_seconds;
        let cfg = self.cfg.clone();
        let data_dir = self.data_dir.clone();
        let rec_pid = self.rec_pid.clone();
        let shared2 = shared.clone();
        let handle = thread::spawn(move || {
            reader_thread(child, stdout, shared2, tx, seq, max_s, rec_pid, cfg, data_dir);
        });
        self.rec_thread = Some(handle);
        let tx_w = self.tx.clone();
        let rec_pid_w = self.rec_pid.clone();
        let shared_w = shared.clone();
        thread::spawn(move || {
            watchdog_thread(shared_w, rec_pid_w, tx_w, seq);
        });
        self.state = "listening";
        self.pending.push(VoiceEvent::State("listening"));
        Ok(())
    }

    pub fn stop(&mut self) {
        if self.state != "listening" {
            return;
        }
        let seq = self.bump_seq();
        let audio = match &self.rec_shared {
            Some(shared) => {
                shared.taken.store(true, Ordering::SeqCst);
                shared.stop.store(true, Ordering::SeqCst);
                let mut a = shared.audio.lock().unwrap_or_else(|e| e.into_inner());
                std::mem::take(&mut *a)
            }
            None => Vec::new(),
        };
        let pid = self.rec_pid.swap(0, Ordering::SeqCst);
        if pid > 0 {
            kill_pid(pid);
        }
        self.state = "thinking";
        self.pending.push(VoiceEvent::State("thinking"));
        let cfg = self.cfg.clone();
        let data_dir = self.data_dir.clone();
        let tx = self.tx.clone();
        spawn_transcribe(cfg, data_dir, audio, tx, seq);
    }

    pub fn cancel(&mut self) {
        self.bump_seq();
        if let Some(shared) = &self.rec_shared {
            shared.stop.store(true, Ordering::SeqCst);
            shared.taken.store(true, Ordering::SeqCst);
            let mut a = shared.audio.lock().unwrap_or_else(|e| e.into_inner());
            a.clear();
        }
        let rp = self.rec_pid.swap(0, Ordering::SeqCst);
        if rp > 0 {
            kill_pid(rp);
        }
        let pp = self.play_pid.swap(0, Ordering::SeqCst);
        if pp > 0 {
            kill_pid(pp);
        }
        self.state = "idle";
        self.pending.push(VoiceEvent::State("idle"));
    }

    pub fn toggle(&mut self) -> Result<(), String> {
        match self.state {
            "idle" => self.start(),
            "listening" => {
                self.stop();
                Ok(())
            }
            _ => {
                self.cancel();
                Ok(())
            }
        }
    }

    pub fn poll(&mut self) -> Vec<VoiceEvent> {
        let mut out = std::mem::take(&mut self.pending);
        while let Ok((seq, ev)) = self.rx.try_recv() {
            if seq != self.seq {
                continue;
            }
            if let VoiceEvent::State(s) = &ev {
                self.state = s;
            }
            out.push(ev);
        }
        out
    }

    pub fn speak(&mut self, text: &str) {
        if !self.cfg.speak {
            return;
        }
        if self.state == "listening" {
            return;
        }
        let url = self.cfg.tts_url.trim().to_string();
        if url.is_empty() {
            return;
        }
        let t = text.trim().to_string();
        if t.is_empty() {
            return;
        }
        let old = self.play_pid.swap(0, Ordering::SeqCst);
        if old > 0 {
            kill_pid(old);
        }
        let seq = self.bump_seq();
        self.state = "speaking";
        self.pending.push(VoiceEvent::State("speaking"));
        let tx = self.tx.clone();
        let play_pid = self.play_pid.clone();
        let seq_shared = self.seq_shared.clone();
        let handle = thread::spawn(move || {
            speak_thread(url, t, tx, seq, play_pid, seq_shared);
        });
        self.play_thread = Some(handle);
    }
}

impl Drop for Voice {
    fn drop(&mut self) {
        self.bump_seq();
        if let Some(shared) = &self.rec_shared {
            shared.stop.store(true, Ordering::SeqCst);
            shared.taken.store(true, Ordering::SeqCst);
        }
        let rp = self.rec_pid.swap(0, Ordering::SeqCst);
        if rp > 0 {
            kill_pid(rp);
        }
        let pp = self.play_pid.swap(0, Ordering::SeqCst);
        if pp > 0 {
            kill_pid(pp);
        }
    }
}

fn kill_pid(pid: i32) {
    if pid <= 0 {
        return;
    }
    // SAFETY: kill(2) with a pid we spawned; no memory is touched.
    unsafe {
        libc::kill(pid, libc::SIGTERM);
    }
}

fn kill_and_reap(child: &mut Child) {
    if let Ok(Some(_)) = child.try_wait() {
        return;
    }
    let pid = child.id() as i32;
    kill_pid(pid);
    let start = Instant::now();
    loop {
        match child.try_wait() {
            Ok(Some(_)) => return,
            Ok(None) => {
                if start.elapsed() >= Duration::from_secs(1) {
                    let _ = child.kill();
                    let _ = child.wait();
                    return;
                }
                thread::sleep(Duration::from_millis(20));
            }
            Err(_) => {
                let _ = child.kill();
                let _ = child.wait();
                return;
            }
        }
    }
}

fn reader_thread(
    mut child: Child,
    mut out: ChildStdout,
    shared: Arc<RecShared>,
    tx: Sender<(u64, VoiceEvent)>,
    seq: u64,
    max_s: u32,
    rec_pid: Arc<AtomicI32>,
    cfg: VoiceConfig,
    data_dir: PathBuf,
) {
    let block = 3200usize;
    let mut speech_blocks = 0u32;
    let mut heard = false;
    let mut silence = 0.0f32;
    let start = Instant::now();
    let mut buf = vec![0u8; block];
    loop {
        if shared.stop.load(Ordering::SeqCst) {
            break;
        }
        let mut n_total = 0usize;
        while n_total < block {
            match out.read(&mut buf[n_total..]) {
                Ok(0) => break,
                Ok(n) => {
                    n_total += n;
                    shared.any.store(true, Ordering::SeqCst);
                }
                Err(ref e) if e.kind() == std::io::ErrorKind::Interrupted => continue,
                Err(_) => break,
            }
        }
        if n_total == 0 {
            if !shared.stop.load(Ordering::SeqCst) && !shared.taken.load(Ordering::SeqCst) {
                let short = {
                    let a = shared.audio.lock().unwrap_or_else(|e| e.into_inner());
                    a.len() < 3200
                };
                if short {
                    shared.taken.store(true, Ordering::SeqCst);
                    kill_and_reap(&mut child);
                    rec_pid.store(0, Ordering::SeqCst);
                    let _ = tx.send((seq, VoiceEvent::Error("NO MICROPHONE FOUND".to_string())));
                    let _ = tx.send((seq, VoiceEvent::State("idle")));
                    return;
                }
            }
            break;
        }
        let data = &buf[..n_total];
        {
            let mut a = shared.audio.lock().unwrap_or_else(|e| e.into_inner());
            a.extend_from_slice(data);
        }
        let level = rms_level(data);
        let _ = tx.send((seq, VoiceEvent::Level(level)));
        if level > 0.08 {
            speech_blocks += 1;
            if speech_blocks >= 3 {
                heard = true;
                shared.heard.store(true, Ordering::SeqCst);
            }
        }
        if heard {
            if level < 0.04 {
                silence += 0.1;
            } else {
                silence = 0.0;
            }
        }
        let elapsed = start.elapsed().as_secs_f32();
        if heard && silence >= 1.1 {
            break;
        }
        if elapsed >= max_s as f32 {
            break;
        }
        if !heard && elapsed >= 6.0 {
            shared.taken.store(true, Ordering::SeqCst);
            kill_and_reap(&mut child);
            rec_pid.store(0, Ordering::SeqCst);
            let msg = {
                let a = shared.audio.lock().unwrap_or_else(|e| e.into_inner());
                if a.len() < 3200 || crate::voiceplan::only_zeros(&a) {
                    "THE MICROPHONE GIVES NO SOUND \u{b7} IS IT PLUGGED IN AND ON?"
                } else {
                    "I HEARD NOTHING"
                }
            };
            let _ = tx.send((seq, VoiceEvent::Error(msg.to_string())));
            let _ = tx.send((seq, VoiceEvent::State("idle")));
            return;
        }
    }
    kill_and_reap(&mut child);
    rec_pid.store(0, Ordering::SeqCst);
    if shared.taken.load(Ordering::SeqCst) {
        return;
    }
    shared.taken.store(true, Ordering::SeqCst);
    let audio = {
        let mut a = shared.audio.lock().unwrap_or_else(|e| e.into_inner());
        std::mem::take(&mut *a)
    };
    spawn_transcribe(cfg, data_dir, audio, tx, seq);
}

fn watchdog_thread(
    shared: Arc<RecShared>,
    rec_pid: Arc<AtomicI32>,
    tx: Sender<(u64, VoiceEvent)>,
    seq: u64,
) {
    let start = Instant::now();
    loop {
        if shared.stop.load(Ordering::SeqCst)
            || shared.taken.load(Ordering::SeqCst)
            || shared.any.load(Ordering::SeqCst)
        {
            return;
        }
        if start.elapsed() >= Duration::from_secs(4) {
            break;
        }
        thread::sleep(Duration::from_millis(200));
    }
    if shared.stop.load(Ordering::SeqCst)
        || shared.taken.load(Ordering::SeqCst)
        || shared.any.load(Ordering::SeqCst)
    {
        return;
    }
    shared.taken.store(true, Ordering::SeqCst);
    let pid = rec_pid.swap(0, Ordering::SeqCst);
    if pid > 0 {
        kill_pid(pid);
    }
    let _ = tx.send((seq, VoiceEvent::Error("NO MICROPHONE FOUND".to_string())));
    let _ = tx.send((seq, VoiceEvent::State("idle")));
}

fn spawn_transcribe(
    cfg: VoiceConfig,
    data_dir: PathBuf,
    audio: Vec<u8>,
    tx: Sender<(u64, VoiceEvent)>,
    seq: u64,
) {
    thread::spawn(move || {
        let res = transcribe(&cfg, &data_dir, &audio);
        match res {
            Ok(text) => {
                let _ = tx.send((seq, VoiceEvent::Text(text)));
            }
            Err(msg) => {
                let _ = tx.send((seq, VoiceEvent::Error(msg)));
            }
        }
        let _ = tx.send((seq, VoiceEvent::State("idle")));
    });
}

fn transcribe(cfg: &VoiceConfig, data_dir: &std::path::Path, audio: &[u8]) -> Result<String, String> {
    if !audio.is_empty() && crate::voiceplan::only_zeros(audio) {
        return Err("THE MICROPHONE GIVES NO SOUND \u{b7} IS IT PLUGGED IN AND ON?".to_string());
    }
    if audio.len() < 9600 || is_silence(audio, 0.01) {
        return Err("I HEARD NOTHING".to_string());
    }
    let url = cfg.stt_url.trim();
    if url == "local://whisper" {
        return transcribe_whisper(cfg, data_dir, audio);
    }
    if url.starts_with("tcp://") {
        return transcribe_wyoming(cfg, audio);
    }
    if url.starts_with("http://") || url.starts_with("https://") {
        return Err("HTTP SPEECH SERVERS ARE NOT SUPPORTED YET".to_string());
    }
    Err("BAD VOICE.STT_URL".to_string())
}

fn transcribe_whisper(
    cfg: &VoiceConfig,
    data_dir: &std::path::Path,
    audio: &[u8],
) -> Result<String, String> {
    let model = if cfg.whisper_model.trim().is_empty() {
        data_dir.join("models").join("ggml-base.en.bin")
    } else {
        PathBuf::from(cfg.whisper_model.trim())
    };
    if !model.is_file() {
        return Err("WHISPER MODEL NOT FOUND".to_string());
    }
    if !has_program("whisper-cli") {
        return Err("WHISPER-CLI NOT FOUND".to_string());
    }
    let _ = std::fs::create_dir_all(data_dir);
    let wav_path = data_dir.join(format!("voice-{}.wav", std::process::id()));
    let wav = wav_bytes(audio, 16000, 1);
    if std::fs::write(&wav_path, &wav).is_err() {
        return Err("CANNOT WRITE AUDIO FILE".to_string());
    }
    let wav_s = wav_path.to_string_lossy().to_string();
    let model_s = model.to_string_lossy().to_string();
    let lang = if cfg.language.trim().is_empty() {
        "en"
    } else {
        cfg.language.trim()
    };
    let argv = whisper_argv("whisper-cli", &model_s, &wav_s, lang);
    let mut cmd = Command::new(&argv[0]);
    cmd.args(&argv[1..])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let mut child = match cmd.spawn() {
        Ok(c) => c,
        Err(e) => {
            let _ = std::fs::remove_file(&wav_path);
            return Err(err_msg(&format!("cannot start whisper: {}", short_err(&e))));
        }
    };
    let mut out_pipe = child.stdout.take();
    let mut err_pipe = child.stderr.take();
    let start = Instant::now();
    let status = loop {
        match child.try_wait() {
            Ok(Some(s)) => break Some(s),
            Ok(None) => {
                if start.elapsed() >= Duration::from_secs(30) {
                    let _ = child.kill();
                    let _ = child.wait();
                    break None;
                }
                thread::sleep(Duration::from_millis(50));
            }
            Err(_) => break None,
        }
    };
    let mut out_s = String::new();
    if let Some(p) = out_pipe.as_mut() {
        let mut b = Vec::new();
        let _ = p.read_to_end(&mut b);
        out_s = String::from_utf8_lossy(&b).to_string();
    }
    let mut err_s = String::new();
    if let Some(p) = err_pipe.as_mut() {
        let mut b = Vec::new();
        let _ = p.read_to_end(&mut b);
        err_s = String::from_utf8_lossy(&b).to_string();
    }
    let _ = std::fs::remove_file(&wav_path);
    let status = match status {
        Some(s) => s,
        None => return Err("WHISPER TIMED OUT".to_string()),
    };
    if !status.success() {
        let tail = tail_at(err_s.trim(), 120);
        return Err(err_msg(&format!("whisper failed: {}", tail)));
    }
    let text = clean_transcript(&out_s);
    if text.is_empty() {
        return Err("I HEARD NOTHING".to_string());
    }
    Ok(text)
}

fn connect_any(host: &str, port: u16, timeout: Duration) -> Result<TcpStream, String> {
    let addrs: Vec<std::net::SocketAddr> = (host, port)
        .to_socket_addrs()
        .map_err(|e| err_msg(&format!("speech server not reachable: {}", short_err(&e))))?
        .collect();
    if addrs.is_empty() {
        return Err("SPEECH SERVER NOT REACHABLE".to_string());
    }
    let mut last: Option<std::io::Error> = None;
    for addr in addrs {
        match TcpStream::connect_timeout(&addr, timeout) {
            Ok(s) => return Ok(s),
            Err(e) => last = Some(e),
        }
    }
    let e = match last {
        Some(e) => e,
        None => {
            return Err("SPEECH SERVER NOT REACHABLE".to_string());
        }
    };
    Err(err_msg(&format!("speech server not reachable: {}", short_err(&e))))
}

fn transcribe_wyoming(cfg: &VoiceConfig, audio: &[u8]) -> Result<String, String> {
    let (host, port) = parse_tcp(cfg.stt_url.trim()).ok_or_else(|| "BAD VOICE.STT_URL".to_string())?;
    let mut stream = connect_any(&host, port, Duration::from_secs(20))?;
    let _ = stream.set_read_timeout(Some(Duration::from_secs(20)));
    let _ = stream.set_write_timeout(Some(Duration::from_secs(20)));
    let lang = if cfg.language.trim().is_empty() {
        "en"
    } else {
        cfg.language.trim()
    };
    let adata = json!({"rate": 16000, "width": 2, "channels": 1});
    let mut send = |ev: Vec<u8>| -> std::io::Result<()> { stream.write_all(&ev) };
    send(wy_event("transcribe", Some(&json!({"language": lang})), &[]))
        .map_err(|e| err_msg(&format!("speech server not reachable: {}", short_err(&e))))?;
    send(wy_event("audio-start", Some(&adata), &[]))
        .map_err(|e| err_msg(&format!("speech server not reachable: {}", short_err(&e))))?;
    for chunk in audio.chunks(4096) {
        send(wy_event("audio-chunk", Some(&adata), chunk))
            .map_err(|e| err_msg(&format!("speech server not reachable: {}", short_err(&e))))?;
    }
    send(wy_event("audio-stop", Some(&json!({})), &[]))
        .map_err(|e| err_msg(&format!("speech server not reachable: {}", short_err(&e))))?;
    let mut reader = BufReader::new(stream);
    loop {
        let (etype, data, _payload) = wy_read(&mut reader)
            .map_err(|e| err_msg(&format!("speech server not reachable: {}", short_err(&e))))?;
        if etype == "transcript" {
            let raw = data.get("text").and_then(|v| v.as_str()).unwrap_or("");
            let text = clean_transcript(raw);
            if text.is_empty() {
                return Err("I HEARD NOTHING".to_string());
            }
            return Ok(text);
        }
        if etype == "error" {
            let msg = data
                .get("text")
                .and_then(|v| v.as_str())
                .or_else(|| data.get("message").and_then(|v| v.as_str()))
                .unwrap_or("speech error");
            return Err(err_msg(&format!("speech error: {}", msg)));
        }
    }
}

fn speak_thread(
    url: String,
    text: String,
    tx: Sender<(u64, VoiceEvent)>,
    seq: u64,
    play_pid: Arc<AtomicI32>,
    seq_shared: Arc<AtomicU64>,
) {
    let res = speak_inner(&url, &text, &play_pid, seq, &seq_shared);
    if let Err(msg) = res {
        let _ = tx.send((seq, VoiceEvent::Error(msg)));
    }
    let _ = tx.send((seq, VoiceEvent::State("idle")));
}

fn store_pid(
    play_pid: &Arc<AtomicI32>,
    pid: i32,
    seq: u64,
    seq_shared: &Arc<AtomicU64>,
) -> bool {
    if seq_shared.load(Ordering::SeqCst) != seq {
        return false;
    }
    play_pid.store(pid, Ordering::SeqCst);
    if seq_shared.load(Ordering::SeqCst) != seq {
        let _ = play_pid.compare_exchange(pid, 0, Ordering::SeqCst, Ordering::SeqCst);
        return false;
    }
    true
}

fn clear_pid(play_pid: &Arc<AtomicI32>, pid: i32) {
    let _ = play_pid.compare_exchange(pid, 0, Ordering::SeqCst, Ordering::SeqCst);
}

fn speak_inner(
    url: &str,
    text: &str,
    play_pid: &Arc<AtomicI32>,
    seq: u64,
    seq_shared: &Arc<AtomicU64>,
) -> Result<(), String> {
    if url == "local://say" {
        let has = |n: &str| has_program(n);
        let argv = say_argv(is_mac(), &has, text)
            .ok_or_else(|| "NO SPEECH PROGRAM FOUND (INSTALL ESPEAK-NG)".to_string())?;
        let mut cmd = Command::new(&argv[0]);
        cmd.args(&argv[1..])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null());
        let mut child = cmd
            .spawn()
            .map_err(|e| err_msg(&format!("cannot start speech: {}", short_err(&e))))?;
        let pid = child.id() as i32;
        if !store_pid(play_pid, pid, seq, seq_shared) {
            kill_and_reap(&mut child);
            return Ok(());
        }
        let status = child
            .wait()
            .map_err(|e| err_msg(&format!("speech failed: {}", short_err(&e))))?;
        clear_pid(play_pid, pid);
        if !status.success() {
            return Err("SPEECH FAILED".to_string());
        }
        return Ok(());
    }
    if url.starts_with("tcp://") {
        let (host, port) = parse_tcp(url).ok_or_else(|| "BAD VOICE.TTS_URL".to_string())?;
        let (pcm, rate, width, channels) = wyoming_synthesize(&host, port, text, 20)?;
        if width != 2 {
            return Err("SPEECH AUDIO FORMAT NOT SUPPORTED".to_string());
        }
        if pcm.is_empty() {
            return Err("NO SPEECH AUDIO".to_string());
        }
        let has = |n: &str| has_program(n);
        let argv = player_argv(is_mac(), &has, rate, channels as u32)
            .ok_or_else(|| "NO PLAYER FOUND (INSTALL PIPEWIRE-BIN OR ALSA-UTILS)".to_string())?;
        let mut cmd = Command::new(&argv[0]);
        cmd.args(&argv[1..])
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::null());
        let mut child = cmd
            .spawn()
            .map_err(|e| err_msg(&format!("cannot start player: {}", short_err(&e))))?;
        let pid = child.id() as i32;
        if !store_pid(play_pid, pid, seq, seq_shared) {
            kill_and_reap(&mut child);
            return Ok(());
        }
        if let Some(mut stdin) = child.stdin.take() {
            let _ = stdin.write_all(&pcm);
        }
        let status = child
            .wait()
            .map_err(|e| err_msg(&format!("playback failed: {}", short_err(&e))))?;
        clear_pid(play_pid, pid);
        if !status.success() {
            return Err("PLAYBACK FAILED".to_string());
        }
        return Ok(());
    }
    Err("BAD VOICE.TTS_URL".to_string())
}

fn wyoming_synthesize(
    host: &str,
    port: u16,
    text: &str,
    timeout_s: u64,
) -> Result<(Vec<u8>, u32, u16, u16), String> {
    let stream = connect_any(host, port, Duration::from_secs(timeout_s))?;
    let _ = stream.set_read_timeout(Some(Duration::from_secs(timeout_s)));
    let _ = stream.set_write_timeout(Some(Duration::from_secs(timeout_s)));
    let mut writer = stream
        .try_clone()
        .map_err(|e| err_msg(&format!("speech server not reachable: {}", short_err(&e))))?;
    writer
        .write_all(&wy_event("synthesize", Some(&json!({"text": text})), &[]))
        .map_err(|e| err_msg(&format!("speech server not reachable: {}", short_err(&e))))?;
    let mut reader = BufReader::new(stream);
    let mut rate: u32 = 22050;
    let mut width: u16 = 2;
    let mut channels: u16 = 1;
    let mut chunks: Vec<u8> = Vec::new();
    loop {
        let (etype, data, payload) = wy_read(&mut reader)
            .map_err(|e| err_msg(&format!("speech server not reachable: {}", short_err(&e))))?;
        if etype == "audio-start" {
            if let Some(r) = data.get("rate").and_then(|v| v.as_u64()) {
                rate = r as u32;
            }
            if let Some(w) = data.get("width").and_then(|v| v.as_u64()) {
                width = w as u16;
            }
            if let Some(c) = data.get("channels").and_then(|v| v.as_u64()) {
                channels = c as u16;
            }
        } else if etype == "audio-chunk" {
            if let Some(r) = data.get("rate").and_then(|v| v.as_u64()) {
                rate = r as u32;
            }
            if let Some(w) = data.get("width").and_then(|v| v.as_u64()) {
                width = w as u16;
            }
            if let Some(c) = data.get("channels").and_then(|v| v.as_u64()) {
                channels = c as u16;
            }
            chunks.extend_from_slice(&payload);
        } else if etype == "audio-stop" {
            break;
        } else if etype == "error" {
            let msg = data
                .get("text")
                .and_then(|v| v.as_str())
                .or_else(|| data.get("message").and_then(|v| v.as_str()))
                .unwrap_or("tts error");
            return Err(err_msg(&format!("speech error: {}", msg)));
        }
    }
    Ok((chunks, rate, width, channels))
}

// ---------------------------------------------------------------- tests

#[cfg(test)]
mod tests {
    use super::*;

    fn has_none(_: &str) -> bool {
        false
    }

    fn has_all(_: &str) -> bool {
        true
    }

    #[test]
    fn test_recorder_argv_mac() {
        let a = recorder_argv(true, &has_all, 16000, 1, "").unwrap();
        assert_eq!(a[0], "sox");
        assert_eq!(a[1], "-q");
        assert_eq!(a[2], "-d");
        assert_eq!(a[3], "-t");
        assert_eq!(a[4], "raw");
        assert_eq!(a[5], "-r");
        assert_eq!(a[6], "16000");
        assert_eq!(a[7], "-c");
        assert_eq!(a[8], "1");
        assert_eq!(a[9], "-e");
        assert_eq!(a[10], "signed");
        assert_eq!(a[11], "-b");
        assert_eq!(a[12], "16");
        assert_eq!(a[13], "-");

        let b = recorder_argv(true, &|n| n == "ffmpeg", 16000, 1, "").unwrap();
        assert_eq!(b[0], "ffmpeg");
        assert_eq!(b[1], "-loglevel");
        assert_eq!(b[2], "quiet");
        assert_eq!(b[3], "-f");
        assert_eq!(b[4], "avfoundation");
        assert_eq!(b[5], "-i");
        assert_eq!(b[6], ":0");
        assert_eq!(b[7], "-ar");
        assert_eq!(b[8], "16000");
        assert_eq!(b[9], "-ac");
        assert_eq!(b[10], "1");
        assert_eq!(b[11], "-f");
        assert_eq!(b[12], "s16le");
        assert_eq!(b[13], "-");

        assert!(recorder_argv(true, &has_none, 16000, 1, "").is_none());
    }

    #[test]
    fn test_recorder_argv_linux() {
        let a = recorder_argv(false, &has_all, 16000, 1, "").unwrap();
        assert_eq!(a[0], "pw-record");
        assert_eq!(a[1], "--rate");
        assert_eq!(a[2], "16000");
        assert_eq!(a[3], "--channels");
        assert_eq!(a[4], "1");
        assert_eq!(a[5], "--format");
        assert_eq!(a[6], "s16");
        assert_eq!(a[7], "-");

        let b = recorder_argv(false, &|n| n == "parecord", 16000, 1, "").unwrap();
        assert_eq!(b[0], "parecord");
        assert_eq!(b[1], "--rate=16000");
        assert_eq!(b[2], "--channels=1");
        assert_eq!(b[3], "--format=s16le");
        assert_eq!(b[4], "--raw");

        let c = recorder_argv(false, &|n| n == "arecord", 16000, 1, "").unwrap();
        assert_eq!(c[0], "arecord");
        assert_eq!(c[1], "-q");
        assert_eq!(c[2], "-f");
        assert_eq!(c[3], "S16_LE");
        assert_eq!(c[4], "-r");
        assert_eq!(c[5], "16000");
        assert_eq!(c[6], "-c");
        assert_eq!(c[7], "1");
        assert_eq!(c[8], "-t");
        assert_eq!(c[9], "raw");

        assert!(recorder_argv(false, &has_none, 16000, 1, "").is_none());
    }

    #[test]
    fn test_recorder_argv_custom() {
        let a = recorder_argv(false, &has_none, 16000, 1, "my-rec --fast -").unwrap();
        assert_eq!(a, vec!["my-rec", "--fast", "-"]);
        let b = recorder_argv(true, &has_all, 16000, 1, "   ").unwrap();
        assert_eq!(b[0], "sox");
    }

    #[test]
    fn test_player_argv() {
        let a = player_argv(true, &has_all, 22050, 1).unwrap();
        assert_eq!(a[0], "sox");
        assert_eq!(a[1], "-q");
        assert_eq!(a[2], "-t");
        assert_eq!(a[3], "raw");
        assert_eq!(a[4], "-r");
        assert_eq!(a[5], "22050");
        assert_eq!(a[6], "-c");
        assert_eq!(a[7], "1");
        assert_eq!(a[8], "-e");
        assert_eq!(a[9], "signed");
        assert_eq!(a[10], "-b");
        assert_eq!(a[11], "16");
        assert_eq!(a[12], "-");
        assert_eq!(a[13], "-d");

        let b = player_argv(true, &|n| n == "ffplay", 22050, 1).unwrap();
        assert_eq!(b[0], "ffplay");
        assert_eq!(b[1], "-loglevel");
        assert_eq!(b[2], "quiet");
        assert_eq!(b[3], "-nodisp");
        assert_eq!(b[4], "-autoexit");
        assert_eq!(b[5], "-f");
        assert_eq!(b[6], "s16le");
        assert_eq!(b[7], "-ar");
        assert_eq!(b[8], "22050");
        assert_eq!(b[9], "-ac");
        assert_eq!(b[10], "1");
        assert_eq!(b[11], "-i");
        assert_eq!(b[12], "-");

        let c = player_argv(false, &has_all, 22050, 1).unwrap();
        assert_eq!(c[0], "pw-play");
        assert_eq!(c[1], "--rate");
        assert_eq!(c[2], "22050");
        assert_eq!(c[3], "--channels");
        assert_eq!(c[4], "1");
        assert_eq!(c[5], "--format");
        assert_eq!(c[6], "s16");
        assert_eq!(c[7], "-");

        let d = player_argv(false, &|n| n == "paplay", 22050, 1).unwrap();
        assert_eq!(d[0], "paplay");
        assert_eq!(d[1], "--raw");
        assert_eq!(d[2], "--rate=22050");
        assert_eq!(d[3], "--channels=1");
        assert_eq!(d[4], "--format=s16le");

        let e = player_argv(false, &|n| n == "aplay", 22050, 1).unwrap();
        assert_eq!(e[0], "aplay");
        assert_eq!(e[1], "-q");
        assert_eq!(e[2], "-f");
        assert_eq!(e[3], "S16_LE");
        assert_eq!(e[4], "-r");
        assert_eq!(e[5], "22050");
        assert_eq!(e[6], "-c");
        assert_eq!(e[7], "1");
        assert_eq!(e[8], "-t");
        assert_eq!(e[9], "raw");

        assert!(player_argv(false, &has_none, 22050, 1).is_none());
    }

    #[test]
    fn test_wav_header() {
        let pcm = vec![1u8, 2, 3, 4];
        let w = wav_bytes(&pcm, 16000, 1);
        assert_eq!(w.len(), 48);
        assert_eq!(&w[0..4], b"RIFF");
        assert_eq!(u32::from_le_bytes([w[4], w[5], w[6], w[7]]), 40);
        assert_eq!(&w[8..12], b"WAVE");
        assert_eq!(&w[12..16], b"fmt ");
        assert_eq!(u32::from_le_bytes([w[16], w[17], w[18], w[19]]), 16);
        assert_eq!(u16::from_le_bytes([w[20], w[21]]), 1);
        assert_eq!(u16::from_le_bytes([w[22], w[23]]), 1);
        assert_eq!(u32::from_le_bytes([w[24], w[25], w[26], w[27]]), 16000);
        assert_eq!(u32::from_le_bytes([w[28], w[29], w[30], w[31]]), 32000);
        assert_eq!(u16::from_le_bytes([w[32], w[33]]), 2);
        assert_eq!(u16::from_le_bytes([w[34], w[35]]), 16);
        assert_eq!(&w[36..40], b"data");
        assert_eq!(u32::from_le_bytes([w[40], w[41], w[42], w[43]]), 4);
        assert_eq!(&w[44..48], &pcm[..]);
    }

    #[test]
    fn test_rms() {
        assert_eq!(rms_level(&[]), 0.0);
        assert_eq!(rms_level(&[0, 0, 0, 0]), 0.0);
        let full = vec![0xffu8, 0x7f, 0xff, 0x7f];
        let l = rms_level(&full);
        assert!(l > 0.99 && l <= 1.0, "level {}", l);
        let half = vec![0x00u8, 0x40, 0x00, 0x40];
        let l2 = rms_level(&half);
        assert!(l2 > 0.49 && l2 < 0.51, "level {}", l2);
        assert!(is_silence(&[0, 0, 0, 0], 0.01));
        assert!(!is_silence(&full, 0.01));
    }

    #[test]
    fn test_clean_transcript() {
        assert_eq!(clean_transcript("[BLANK_AUDIO]"), "");
        assert_eq!(clean_transcript("(silence)"), "");
        assert_eq!(clean_transcript("[MUSIC]"), "");
        assert_eq!(clean_transcript("*sigh*"), "");
        assert_eq!(clean_transcript(" Split right. "), "Split right");
        assert_eq!(clean_transcript("Hello   [MUSIC]   world."), "Hello world");
        assert_eq!(clean_transcript("..."), "");
        assert_eq!(clean_transcript(""), "");
        assert_eq!(clean_transcript("open the pod bay door"), "open the pod bay door");
        assert_eq!(clean_transcript("a (b) c"), "a c");
    }

    #[test]
    fn test_whisper_argv() {
        let a = whisper_argv("whisper-cli", "/m.bin", "/tmp/a.wav", "en");
        assert_eq!(a, vec![
            "whisper-cli", "-m", "/m.bin", "-l", "en", "-nt", "-np", "-sns", "-f", "/tmp/a.wav"
        ]);
    }

    #[test]
    fn test_parse_tcp() {
        assert_eq!(parse_tcp("tcp://127.0.0.1:10300"), Some(("127.0.0.1".to_string(), 10300)));
        assert_eq!(parse_tcp("tcp://host:1"), Some(("host".to_string(), 1)));
        assert_eq!(parse_tcp("http://host:1"), None);
        assert_eq!(parse_tcp("tcp://host"), None);
        assert_eq!(parse_tcp("tcp://:123"), None);
        assert_eq!(parse_tcp("tcp://host:abc"), None);
        assert_eq!(parse_tcp("tcp://host:0"), None);
        assert_eq!(parse_tcp("tcp://host:70000"), None);
    }

    #[test]
    fn test_say_argv() {
        let a = say_argv(true, &has_none, "hello").unwrap();
        assert_eq!(a, vec!["/usr/bin/say", "hello"]);
        let long = "x".repeat(500);
        let b = say_argv(true, &has_none, &long).unwrap();
        assert_eq!(b.len(), 2);
        assert_eq!(b[1].chars().count(), 300);
        let c = say_argv(false, &|n| n == "espeak-ng", "hi").unwrap();
        assert_eq!(c, vec!["espeak-ng", "hi"]);
        let d = say_argv(false, &|n| n == "espeak", "hi").unwrap();
        assert_eq!(d, vec!["espeak", "hi"]);
        let e = say_argv(false, &|n| n == "spd-say", "hi").unwrap();
        assert_eq!(e, vec!["spd-say", "hi"]);
        assert!(say_argv(false, &has_none, "hi").is_none());
        assert!(say_argv(true, &has_none, "   ").is_none());
    }

    #[test]
    fn test_wyoming_roundtrip() {
        let mut buf: Vec<u8> = Vec::new();
        buf.extend_from_slice(&wy_event("transcribe", Some(&json!({"language": "en"})), &[]));
        buf.extend_from_slice(&wy_event("audio-chunk", Some(&json!({"rate": 16000})), b"abcd"));
        buf.extend_from_slice(&wy_event("audio-stop", Some(&json!({})), &[]));
        let mut cur = std::io::Cursor::new(buf);
        let (t1, d1, p1) = wy_read(&mut cur).unwrap();
        assert_eq!(t1, "transcribe");
        assert_eq!(d1["language"], "en");
        assert!(p1.is_empty());
        let (t2, d2, p2) = wy_read(&mut cur).unwrap();
        assert_eq!(t2, "audio-chunk");
        assert_eq!(d2["rate"], 16000);
        assert_eq!(p2, b"abcd");
        let (t3, _d3, p3) = wy_read(&mut cur).unwrap();
        assert_eq!(t3, "audio-stop");
        assert!(p3.is_empty());
        assert!(wy_read(&mut cur).is_err());
    }

    #[test]
    fn test_config_from_json() {
        let mac = VoiceConfig::from_json(&json!({}), true);
        assert_eq!(mac, VoiceConfig::defaults(true));
        assert_eq!(mac.stt_url, "local://whisper");
        assert_eq!(mac.tts_url, "local://say");
        let lin = VoiceConfig::from_json(&json!({}), false);
        assert_eq!(lin, VoiceConfig::defaults(false));
        assert_eq!(lin.stt_url, "tcp://127.0.0.1:10300");
        assert_eq!(lin.tts_url, "tcp://127.0.0.1:10200");
        let v = json!({"enabled": false, "language": "de", "max_seconds": 5, "speak": false});
        let c = VoiceConfig::from_json(&v, false);
        assert!(!c.enabled);
        assert_eq!(c.language, "de");
        assert_eq!(c.max_seconds, 5);
        assert!(!c.speak);
        assert_eq!(c.stt_url, "tcp://127.0.0.1:10300");
    }

    #[test]
    fn test_engine_fake_recorder() {
        let mut cfg = VoiceConfig::defaults(false);
        cfg.record_command = "printf abc".to_string();
        cfg.stt_url = "tcp://127.0.0.1:1".to_string();
        let mut v = Voice::new(cfg, std::env::temp_dir());
        assert_eq!(v.state(), "idle");
        v.start().unwrap();
        assert_eq!(v.state(), "listening");
        let start = Instant::now();
        let mut saw_end = false;
        while start.elapsed() < Duration::from_secs(2) {
            for ev in v.poll() {
                match ev {
                    VoiceEvent::Error(_) | VoiceEvent::Text(_) => saw_end = true,
                    _ => {}
                }
            }
            if saw_end && v.state() == "idle" {
                break;
            }
            thread::sleep(Duration::from_millis(20));
        }
        assert!(saw_end, "no error or text event");
        assert_eq!(v.state(), "idle");
    }

    fn temp_dir(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "vaanam-voice-test-{}-{}",
            std::process::id(),
            tag
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn test_short_err_ascii_and_whitespace() {
        assert_eq!(short_err(&"  a\t b\n c  "), "a b c");
        let s = short_err(&"a".repeat(200));
        assert_eq!(s.len(), 140);
        assert!(s.ends_with("..."));
        assert_eq!(short_err(&""), "");
    }

    #[test]
    fn test_err_msg_ascii_and_whitespace() {
        assert_eq!(err_msg(&"  hello\tworld  "), "HELLO WORLD");
        let s = err_msg(&"a".repeat(200));
        assert_eq!(s.len(), 160);
        assert!(s.ends_with("..."));
        assert_eq!(err_msg(&""), "");
    }

    #[test]
    fn test_short_err_multibyte_truncation() {
        let s = short_err(&"é".repeat(100));
        assert!(s.len() <= 140);
        assert!(s.ends_with("..."));
    }

    #[test]
    fn test_err_msg_multibyte_truncation() {
        let s = err_msg(&"é".repeat(100));
        assert!(s.len() <= 160);
        assert!(s.ends_with("..."));
    }

    #[test]
    fn test_cut_at_boundaries() {
        assert_eq!(cut_at("abc", 5), "abc");
        assert_eq!(cut_at("abcdef", 3), "abc");
        let two = "é".repeat(10);
        let c = cut_at(&two, 5);
        assert_eq!(c, "éé");
        assert!(two.starts_with(c));
        let four = "😀".repeat(10);
        let d = cut_at(&four, 5);
        assert_eq!(d, "😀");
        assert!(four.starts_with(d));
        assert_eq!(cut_at("", 0), "");
    }

    #[test]
    fn test_tail_at_boundaries() {
        assert_eq!(tail_at("abc", 5), "abc");
        assert_eq!(tail_at("abcdef", 3), "def");
        let two = "é".repeat(10);
        let c = tail_at(&two, 5);
        assert_eq!(c, "éé");
        assert!(two.ends_with(c));
        let four = "😀".repeat(10);
        let d = tail_at(&four, 5);
        assert_eq!(d, "😀");
        assert!(four.ends_with(d));
        assert_eq!(tail_at("", 0), "");
    }

    #[test]
    fn test_is_executable_and_has_program_path() {
        use std::os::unix::fs::PermissionsExt;
        let dir = temp_dir("exec");
        let file = dir.join("tool");
        std::fs::write(&file, b"#!/bin/sh\n").unwrap();
        std::fs::set_permissions(&file, std::fs::Permissions::from_mode(0o644)).unwrap();
        assert!(!is_executable(&file));
        assert!(!has_program(file.to_str().unwrap()));
        std::fs::set_permissions(&file, std::fs::Permissions::from_mode(0o755)).unwrap();
        assert!(is_executable(&file));
        assert!(has_program(file.to_str().unwrap()));
        assert!(!is_executable(&dir.join("missing")));
        assert!(!has_program(dir.join("missing").to_str().unwrap()));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn test_wav_bytes_empty_and_stereo() {
        let w = wav_bytes(&[], 16000, 1);
        assert_eq!(w.len(), 44);
        assert_eq!(u32::from_le_bytes([w[4], w[5], w[6], w[7]]), 36);
        assert_eq!(u32::from_le_bytes([w[40], w[41], w[42], w[43]]), 0);
        let s = wav_bytes(&[1, 2, 3, 4], 44100, 2);
        assert_eq!(u32::from_le_bytes([s[24], s[25], s[26], s[27]]), 44100);
        assert_eq!(u32::from_le_bytes([s[28], s[29], s[30], s[31]]), 176400);
        assert_eq!(u16::from_le_bytes([s[32], s[33]]), 4);
    }

    #[test]
    fn test_rms_odd_length_and_extremes() {
        assert_eq!(rms_level(&[0x00]), 0.0);
        let l = rms_level(&[0xff, 0x7f, 0x00]);
        assert!(l > 0.99 && l <= 1.0, "level {}", l);
        let m = rms_level(&[0x00, 0x80]);
        assert!((m - 1.0).abs() < 0.0001, "level {}", m);
        assert!(!is_silence(&[0, 0, 0, 0], 0.0));
        assert!(is_silence(&[0, 0, 0, 0], 0.001));
        assert!(!is_silence(&[0xff, 0x7f], 0.0));
        assert!(is_silence(&[0xff, 0x7f], 1.0));
    }

    #[test]
    fn test_clean_transcript_edges_and_unicode() {
        assert_eq!(clean_transcript("hello [world"), "hello [world");
        assert_eq!(clean_transcript("hello (world"), "hello (world");
        assert_eq!(clean_transcript("hello *world"), "hello *world");
        assert_eq!(clean_transcript("hello..."), "hello");
        assert_eq!(clean_transcript("வணக்கம்"), "வணக்கம்");
        assert_eq!(clean_transcript("hi 😀"), "hi 😀");
        assert_eq!(clean_transcript("😀"), "");
        assert_eq!(clean_transcript("e\u{0301}"), "e\u{0301}");
        let long = "a".repeat(10000);
        assert_eq!(clean_transcript(&long), long);
        assert_eq!(clean_transcript("a [b] c"), "a c");
        assert_eq!(clean_transcript("a [b] c"), "a c");
    }

    #[test]
    fn test_parse_tcp_edges() {
        assert_eq!(parse_tcp(""), None);
        assert_eq!(parse_tcp("tcp://"), None);
        assert_eq!(parse_tcp("tcp://host:"), None);
        assert_eq!(parse_tcp("tcp://host:65535"), Some(("host".to_string(), 65535)));
        assert_eq!(parse_tcp("tcp://host:65536"), None);
        assert_eq!(parse_tcp("tcp://host:1/2"), None);
        assert_eq!(parse_tcp("tcp://host: 1"), None);
        assert_eq!(parse_tcp("tcp://host:1\n"), None);
    }

    #[test]
    fn test_say_argv_unicode_and_limits() {
        let a = say_argv(true, &has_none, "  hi  ").unwrap();
        assert_eq!(a, vec!["/usr/bin/say", "hi"]);
        let t = "é".repeat(300);
        let b = say_argv(true, &has_none, &t).unwrap();
        assert_eq!(b[1], t);
        assert_eq!(b[1].chars().count(), 300);
        let t2 = "é".repeat(301);
        let c = say_argv(true, &has_none, &t2).unwrap();
        assert_eq!(c[1].chars().count(), 300);
        assert_eq!(c[1], "é".repeat(300));
        assert!(say_argv(true, &has_none, "").is_none());
        assert!(say_argv(false, &has_all, "hi").is_some());
    }

    #[test]
    fn test_whisper_argv_empty_and_repeat() {
        let a = whisper_argv("", "", "", "");
        assert_eq!(a, vec!["", "-m", "", "-l", "", "-nt", "-np", "-sns", "-f", ""]);
        let b = whisper_argv("bin", "m", "w", "ta");
        let c = whisper_argv("bin", "m", "w", "ta");
        assert_eq!(b, c);
    }

    #[test]
    fn test_wyoming_malformed_and_combined() {
        let mut cur = std::io::Cursor::new(b"not json\n".to_vec());
        assert!(wy_read(&mut cur).is_err());
        let mut cur = std::io::Cursor::new(b"{}\n".to_vec());
        assert!(wy_read(&mut cur).is_err());
        let mut cur = std::io::Cursor::new(b"{\"type\":\"x\",\"data_length\":5}\nabc".to_vec());
        assert!(wy_read(&mut cur).is_err());
        let mut cur = std::io::Cursor::new(b"{\"type\":\"x\",\"payload_length\":5}\nabc".to_vec());
        assert!(wy_read(&mut cur).is_err());
        let mut cur = std::io::Cursor::new(vec![0xff, b'\n']);
        assert!(wy_read(&mut cur).is_err());
        let mut buf = Vec::new();
        buf.extend_from_slice(&wy_event("x", Some(&json!({"a": 1})), b"hi"));
        let mut cur = std::io::Cursor::new(buf);
        let (t, d, p) = wy_read(&mut cur).unwrap();
        assert_eq!(t, "x");
        assert_eq!(d["a"], 1);
        assert_eq!(p, b"hi");
        let mut buf = Vec::new();
        buf.extend_from_slice(&wy_event("x", None, &[]));
        let mut cur = std::io::Cursor::new(buf);
        let (t, d, p) = wy_read(&mut cur).unwrap();
        assert_eq!(t, "x");
        assert_eq!(d, json!({}));
        assert!(p.is_empty());
    }

    #[test]
    fn test_config_from_json_wrong_types_and_limits() {
        let d = VoiceConfig::defaults(false);
        assert_eq!(VoiceConfig::from_json(&json!(null), false), d);
        assert_eq!(VoiceConfig::from_json(&json!([]), false), d);
        assert_eq!(VoiceConfig::from_json(&json!("x"), false), d);
        let v = json!({
            "enabled": "yes",
            "max_seconds": "10",
            "language": 5,
            "stt_url": null,
            "speak": 1
        });
        assert_eq!(VoiceConfig::from_json(&v, false), d);
        let v = json!({"max_seconds": u64::MAX});
        assert_eq!(VoiceConfig::from_json(&v, false).max_seconds, u32::MAX);
        let v = json!({"max_seconds": 0});
        assert_eq!(VoiceConfig::from_json(&v, false).max_seconds, 0);
        let v = json!({"max_seconds": -1});
        assert_eq!(VoiceConfig::from_json(&v, false).max_seconds, 12);
        let v = json!({"max_seconds": 5.5});
        assert_eq!(VoiceConfig::from_json(&v, false).max_seconds, 12);
        let v = json!({"language": "தமிழ்"});
        assert_eq!(VoiceConfig::from_json(&v, false).language, "தமிழ்");
    }

    #[test]
    fn test_voice_available_without_machine_deps() {
        let mut cfg = VoiceConfig::defaults(false);
        cfg.enabled = false;
        let v = Voice::new(cfg, std::env::temp_dir());
        assert_eq!(v.available(), Err("VOICE IS OFF (VOICE.ENABLED)".to_string()));
        let mut cfg = VoiceConfig::defaults(false);
        cfg.record_command = "true".to_string();
        cfg.stt_url = String::new();
        let v = Voice::new(cfg, std::env::temp_dir());
        assert_eq!(v.available(), Err("VOICE.STT_URL IS NOT SET".to_string()));
        let mut cfg = VoiceConfig::defaults(false);
        cfg.record_command = "true".to_string();
        cfg.stt_url = "tcp://127.0.0.1:1".to_string();
        let v = Voice::new(cfg, std::env::temp_dir());
        assert_eq!(v.available(), Ok(()));
    }

    #[test]
    fn test_voice_available_local_whisper_checks_model() {
        let dir = temp_dir("avail-whisper");
        let mut cfg = VoiceConfig::defaults(true);
        cfg.record_command = "true".to_string();
        cfg.stt_url = "local://whisper".to_string();
        cfg.whisper_model = String::new();
        let v = Voice::new(cfg.clone(), dir.clone());
        assert_eq!(v.available(), Err("WHISPER MODEL NOT FOUND".to_string()));
        let models = dir.join("models");
        std::fs::create_dir_all(&models).unwrap();
        std::fs::write(models.join("ggml-base.en.bin"), b"x").unwrap();
        let v = Voice::new(cfg.clone(), dir.clone());
        let res = v.available();
        if res.is_err() {
            assert_eq!(res, Err("WHISPER-CLI NOT FOUND".to_string()));
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn test_connect_any_tries_each_address() {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let s = connect_any("127.0.0.1", port, Duration::from_secs(2));
        assert!(s.is_ok());
        let s2 = connect_any("localhost", port, Duration::from_secs(2));
        assert!(s2.is_ok());
        let bad = connect_any("127.0.0.1", 1, Duration::from_millis(200));
        assert!(bad.is_err());
    }

    #[test]
    fn test_voice_cancel_and_speak_noops() {
        let mut cfg = VoiceConfig::defaults(false);
        cfg.speak = false;
        let mut v = Voice::new(cfg, std::env::temp_dir());
        v.speak("hello");
        assert_eq!(v.state(), "idle");
        assert!(v.poll().is_empty());
        v.cancel();
        assert_eq!(v.state(), "idle");
        let evs = v.poll();
        assert_eq!(evs.len(), 1);
        assert!(matches!(evs[0], VoiceEvent::State("idle")));
        assert!(v.poll().is_empty());
        v.cancel();
        assert_eq!(v.state(), "idle");
        let mut cfg = VoiceConfig::defaults(false);
        cfg.speak = true;
        cfg.tts_url = String::new();
        let mut v = Voice::new(cfg, std::env::temp_dir());
        v.speak("hello");
        assert_eq!(v.state(), "idle");
        assert!(v.poll().is_empty());
        let mut cfg = VoiceConfig::defaults(false);
        cfg.speak = true;
        cfg.tts_url = "tcp://127.0.0.1:1".to_string();
        let mut v = Voice::new(cfg, std::env::temp_dir());
        v.speak("   ");
        assert_eq!(v.state(), "idle");
        assert!(v.poll().is_empty());
    }

    fn wait_for_error(v: &mut Voice, deadline: Duration) -> Option<String> {
        let start = Instant::now();
        while start.elapsed() < deadline {
            for ev in v.poll() {
                if let VoiceEvent::Error(msg) = ev {
                    return Some(msg);
                }
            }
            thread::sleep(Duration::from_millis(20));
        }
        None
    }

    #[test]
    fn test_fake_recorder_zeros_gives_mic_error() {
        let mut cfg = VoiceConfig::defaults(false);
        cfg.record_command = "head -c 256000 /dev/zero".to_string();
        cfg.tts_url = String::new();
        cfg.stt_url = "tcp://127.0.0.1:1".to_string();
        let mut v = Voice::new(cfg, std::env::temp_dir());
        v.start().unwrap();
        let msg = wait_for_error(&mut v, Duration::from_secs(8));
        assert_eq!(
            msg.as_deref(),
            Some("THE MICROPHONE GIVES NO SOUND \u{b7} IS IT PLUGGED IN AND ON?")
        );
    }

    #[test]
    fn test_fake_recorder_true_gives_no_mic() {
        let mut cfg = VoiceConfig::defaults(false);
        cfg.record_command = "true".to_string();
        cfg.tts_url = String::new();
        cfg.stt_url = "tcp://127.0.0.1:1".to_string();
        let mut v = Voice::new(cfg, std::env::temp_dir());
        v.start().unwrap();
        let msg = wait_for_error(&mut v, Duration::from_secs(8));
        assert_eq!(msg.as_deref(), Some("NO MICROPHONE FOUND"));
    }

    #[test]
    fn test_fake_recorder_sleep_gives_no_mic_and_idle() {
        let mut cfg = VoiceConfig::defaults(false);
        cfg.record_command = "sleep 30".to_string();
        cfg.tts_url = String::new();
        cfg.stt_url = "tcp://127.0.0.1:1".to_string();
        let mut v = Voice::new(cfg, std::env::temp_dir());
        v.start().unwrap();
        let msg = wait_for_error(&mut v, Duration::from_secs(6));
        assert_eq!(msg.as_deref(), Some("NO MICROPHONE FOUND"));
        let start = Instant::now();
        while start.elapsed() < Duration::from_secs(2) && v.state() != "idle" {
            v.poll();
            thread::sleep(Duration::from_millis(20));
        }
        assert_eq!(v.state(), "idle");
    }

    #[test]
    fn test_fake_recorder_sound_then_end_no_mic_error() {
        let mut cfg = VoiceConfig::defaults(false);
        cfg.record_command = "head -c 118400 /dev/urandom".to_string();
        cfg.tts_url = String::new();
        cfg.stt_url = "tcp://127.0.0.1:1".to_string();
        let mut v = Voice::new(cfg, std::env::temp_dir());
        v.start().unwrap();
        let start = Instant::now();
        while start.elapsed() < Duration::from_secs(6) {
            for ev in v.poll() {
                if let VoiceEvent::Error(msg) = ev {
                    assert_ne!(msg, "NO MICROPHONE FOUND");
                }
            }
            thread::sleep(Duration::from_millis(20));
        }
    }

    #[test]
    fn test_fake_recorder_sleep_cancel_no_error() {
        let mut cfg = VoiceConfig::defaults(false);
        cfg.record_command = "sleep 30".to_string();
        cfg.tts_url = String::new();
        cfg.stt_url = "tcp://127.0.0.1:1".to_string();
        let mut v = Voice::new(cfg, std::env::temp_dir());
        v.start().unwrap();
        thread::sleep(Duration::from_millis(300));
        v.cancel();
        let start = Instant::now();
        while start.elapsed() < Duration::from_secs(5) {
            for ev in v.poll() {
                if let VoiceEvent::Error(msg) = ev {
                    panic!("unexpected error: {}", msg);
                }
            }
            thread::sleep(Duration::from_millis(20));
        }
    }

    #[test]
    fn test_transcribe_short_silent_and_bad_urls() {
        let cfg = VoiceConfig::defaults(false);
        let dir = temp_dir("transcribe");
        assert_eq!(transcribe(&cfg, &dir, &[]), Err("I HEARD NOTHING".to_string()));
        let silent = vec![0u8; 9600];
        assert_eq!(
            transcribe(&cfg, &dir, &silent),
            Err("THE MICROPHONE GIVES NO SOUND \u{b7} IS IT PLUGGED IN AND ON?".to_string())
        );
        let empty: Vec<u8> = Vec::new();
        assert_eq!(transcribe(&cfg, &dir, &empty), Err("I HEARD NOTHING".to_string()));
        let loud: Vec<u8> = (0..4800).flat_map(|_| [0xffu8, 0x7f]).collect();
        let mut c = cfg.clone();
        c.stt_url = "ftp://x".to_string();
        assert_eq!(transcribe(&c, &dir, &loud), Err("BAD VOICE.STT_URL".to_string()));
        c.stt_url = "http://x".to_string();
        assert_eq!(
            transcribe(&c, &dir, &loud),
            Err("HTTP SPEECH SERVERS ARE NOT SUPPORTED YET".to_string())
        );
        c.stt_url = "local://whisper".to_string();
        assert_eq!(transcribe(&c, &dir, &loud), Err("WHISPER MODEL NOT FOUND".to_string()));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
