//! Keeper wire protocol, output ring and session table.
//! Pure code: no process, no socket, no GTK. The keeper process and the
//! window side are built on top of this module.

use serde_json::{json, Map, Value};
use std::collections::VecDeque;

// The keeper module is not wired into the window yet (the wiring job comes
// next). Until then every item here is unreachable from the crate root, so
// each one carries its own allow with this reason instead of a file-level
// `#![allow(dead_code)]`.

/// Largest payload a single frame may carry (1 MiB).
#[allow(dead_code)] // keeper module not wired into the window yet
pub const MAX_PAYLOAD: usize = 1024 * 1024;
/// Protocol version spoken by this build.
#[allow(dead_code)] // keeper module not wired into the window yet
pub const VERSION: u32 = 1;

#[allow(dead_code)] // keeper module not wired into the window yet
const K_HELLO: u8 = 1;
#[allow(dead_code)] // keeper module not wired into the window yet
const K_LIST: u8 = 2;
#[allow(dead_code)] // keeper module not wired into the window yet
const K_SPAWN: u8 = 3;
#[allow(dead_code)] // keeper module not wired into the window yet
const K_ATTACH: u8 = 4;
#[allow(dead_code)] // keeper module not wired into the window yet
const K_DETACH: u8 = 5;
#[allow(dead_code)] // keeper module not wired into the window yet
const K_INPUT: u8 = 6;
#[allow(dead_code)] // keeper module not wired into the window yet
const K_RESIZE: u8 = 7;
#[allow(dead_code)] // keeper module not wired into the window yet
const K_KILL: u8 = 8;
#[allow(dead_code)] // keeper module not wired into the window yet
const K_WELCOME: u8 = 9;
#[allow(dead_code)] // keeper module not wired into the window yet
const K_SESSIONS: u8 = 10;
#[allow(dead_code)] // keeper module not wired into the window yet
const K_REPLAY: u8 = 11;
#[allow(dead_code)] // keeper module not wired into the window yet
const K_OUTPUT: u8 = 12;
#[allow(dead_code)] // keeper module not wired into the window yet
const K_EXITED: u8 = 13;
#[allow(dead_code)] // keeper module not wired into the window yet
const K_ERROR: u8 = 14;

#[allow(dead_code)] // keeper module not wired into the window yet
#[derive(Debug, Clone, PartialEq)]
pub enum Msg {
    // window -> keeper
    Hello { version: u32 },
    List,
    Spawn {
        id: String,
        shell: String,
        args: Vec<String>,
        cwd: Option<String>,
        cols: u16,
        rows: u16,
        env: Vec<(String, String)>,
    },
    Attach { id: String, cols: u16, rows: u16 },
    Detach { id: String },
    Input { id: String, bytes: Vec<u8> },
    Resize { id: String, cols: u16, rows: u16 },
    Kill { id: String },
    // keeper -> window
    Welcome { version: u32, pid: u32 },
    Sessions { items: Vec<SessionInfo> },
    Replay { id: String, bytes: Vec<u8> },
    Output { id: String, bytes: Vec<u8> },
    Exited { id: String, status: i32 },
    Error { text: String },
}

#[allow(dead_code)] // keeper module not wired into the window yet
#[derive(Debug, Clone, PartialEq)]
pub struct SessionInfo {
    pub id: String,
    pub pid: u32,
    pub cwd: Option<String>,
    pub title: String,
    pub cols: u16,
    pub rows: u16,
    pub attached: bool,
    pub started_at: i64,
    pub last_output_at: i64,
    pub alive: bool,
}

// ---------------------------------------------------------------------------
// Wire format
// ---------------------------------------------------------------------------

#[allow(dead_code)] // keeper module not wired into the window yet
fn raw_payload(id: &str, bytes: &[u8]) -> Vec<u8> {
    let idb = id.as_bytes();
    let idlen = idb.len().min(u16::MAX as usize);
    let mut p = Vec::with_capacity(2 + idlen + bytes.len());
    p.extend_from_slice(&(idlen as u16).to_be_bytes());
    p.extend_from_slice(&idb[..idlen]);
    p.extend_from_slice(bytes);
    p
}

#[allow(dead_code)] // keeper module not wired into the window yet
fn session_to_json(s: &SessionInfo) -> Value {
    json!({
        "id": s.id,
        "pid": s.pid,
        "cwd": s.cwd,
        "title": s.title,
        "cols": s.cols,
        "rows": s.rows,
        "attached": s.attached,
        "started_at": s.started_at,
        "last_output_at": s.last_output_at,
        "alive": s.alive
    })
}

#[allow(dead_code)] // keeper module not wired into the window yet
fn as_obj(v: &Value) -> Result<&Map<String, Value>, String> {
    v.as_object()
        .ok_or_else(|| "payload is not a JSON object".to_string())
}

#[allow(dead_code)] // keeper module not wired into the window yet
fn field<'a>(o: &'a Map<String, Value>, k: &str) -> Result<&'a Value, String> {
    o.get(k).ok_or_else(|| format!("missing field {k}"))
}

#[allow(dead_code)] // keeper module not wired into the window yet
fn get_str<'a>(o: &'a Map<String, Value>, k: &str) -> Result<&'a str, String> {
    field(o, k)?
        .as_str()
        .ok_or_else(|| format!("field {k} is not a string"))
}

#[allow(dead_code)] // keeper module not wired into the window yet
fn get_u64(o: &Map<String, Value>, k: &str) -> Result<u64, String> {
    field(o, k)?
        .as_u64()
        .ok_or_else(|| format!("field {k} is not an unsigned integer"))
}

#[allow(dead_code)] // keeper module not wired into the window yet
fn get_i64(o: &Map<String, Value>, k: &str) -> Result<i64, String> {
    field(o, k)?
        .as_i64()
        .ok_or_else(|| format!("field {k} is not an integer"))
}

#[allow(dead_code)] // keeper module not wired into the window yet
fn get_u32(o: &Map<String, Value>, k: &str) -> Result<u32, String> {
    let v = get_u64(o, k)?;
    u32::try_from(v).map_err(|_| format!("field {k} out of range"))
}

#[allow(dead_code)] // keeper module not wired into the window yet
fn get_u16(o: &Map<String, Value>, k: &str) -> Result<u16, String> {
    let v = get_u64(o, k)?;
    u16::try_from(v).map_err(|_| format!("field {k} out of range"))
}

#[allow(dead_code)] // keeper module not wired into the window yet
fn get_i32(o: &Map<String, Value>, k: &str) -> Result<i32, String> {
    let v = get_i64(o, k)?;
    i32::try_from(v).map_err(|_| format!("field {k} out of range"))
}

#[allow(dead_code)] // keeper module not wired into the window yet
fn get_bool(o: &Map<String, Value>, k: &str) -> Result<bool, String> {
    field(o, k)?
        .as_bool()
        .ok_or_else(|| format!("field {k} is not a bool"))
}

#[allow(dead_code)] // keeper module not wired into the window yet
fn get_opt_str(o: &Map<String, Value>, k: &str) -> Result<Option<String>, String> {
    match o.get(k) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::String(s)) => Ok(Some(s.clone())),
        Some(_) => Err(format!("field {k} is not a string or null")),
    }
}

#[allow(dead_code)] // keeper module not wired into the window yet
fn get_str_vec(o: &Map<String, Value>, k: &str) -> Result<Vec<String>, String> {
    let arr = field(o, k)?
        .as_array()
        .ok_or_else(|| format!("field {k} is not an array"))?;
    let mut out = Vec::with_capacity(arr.len());
    for v in arr {
        out.push(
            v.as_str()
                .ok_or_else(|| format!("field {k} has a non-string item"))?
                .to_string(),
        );
    }
    Ok(out)
}

#[allow(dead_code)] // keeper module not wired into the window yet
fn get_env(o: &Map<String, Value>, k: &str) -> Result<Vec<(String, String)>, String> {
    let arr = field(o, k)?
        .as_array()
        .ok_or_else(|| format!("field {k} is not an array"))?;
    let mut out = Vec::with_capacity(arr.len());
    for v in arr {
        let pair = v
            .as_array()
            .ok_or_else(|| format!("field {k} has a non-array item"))?;
        if pair.len() != 2 {
            return Err(format!("field {k} item is not a pair"));
        }
        let a = pair[0]
            .as_str()
            .ok_or_else(|| format!("field {k} item is not a string pair"))?;
        let b = pair[1]
            .as_str()
            .ok_or_else(|| format!("field {k} item is not a string pair"))?;
        out.push((a.to_string(), b.to_string()));
    }
    Ok(out)
}

#[allow(dead_code)] // keeper module not wired into the window yet
fn session_from_json(v: &Value) -> Result<SessionInfo, String> {
    let o = as_obj(v)?;
    Ok(SessionInfo {
        id: get_str(o, "id")?.to_string(),
        pid: get_u32(o, "pid")?,
        cwd: get_opt_str(o, "cwd")?,
        title: get_str(o, "title")?.to_string(),
        cols: get_u16(o, "cols")?,
        rows: get_u16(o, "rows")?,
        attached: get_bool(o, "attached")?,
        started_at: get_i64(o, "started_at")?,
        last_output_at: get_i64(o, "last_output_at")?,
        alive: get_bool(o, "alive")?,
    })
}

#[allow(dead_code)] // keeper module not wired into the window yet
fn parse_json(payload: &[u8]) -> Result<Value, String> {
    let text = std::str::from_utf8(payload).map_err(|_| "payload is not UTF-8".to_string())?;
    serde_json::from_str(text).map_err(|e| format!("bad JSON: {e}"))
}

#[allow(dead_code)] // keeper module not wired into the window yet
fn decode_raw(kind: u8, payload: &[u8]) -> Result<Msg, String> {
    if payload.len() < 2 {
        return Err("raw frame too short".to_string());
    }
    let idlen = u16::from_be_bytes([payload[0], payload[1]]) as usize;
    if payload.len() < 2 + idlen {
        return Err("raw frame id truncated".to_string());
    }
    let id = std::str::from_utf8(&payload[2..2 + idlen])
        .map_err(|_| "raw frame id is not UTF-8".to_string())?
        .to_string();
    let bytes = payload[2 + idlen..].to_vec();
    Ok(match kind {
        K_INPUT => Msg::Input { id, bytes },
        K_REPLAY => Msg::Replay { id, bytes },
        _ => Msg::Output { id, bytes },
    })
}

#[allow(dead_code)] // keeper module not wired into the window yet
fn decode_one(kind: u8, payload: &[u8]) -> Result<Msg, String> {
    match kind {
        K_INPUT | K_REPLAY | K_OUTPUT => decode_raw(kind, payload),
        K_HELLO | K_LIST | K_SPAWN | K_ATTACH | K_DETACH | K_RESIZE | K_KILL | K_WELCOME
        | K_SESSIONS | K_EXITED | K_ERROR => {
            let v = parse_json(payload)?;
            let o = as_obj(&v)?;
            match kind {
                K_HELLO => Ok(Msg::Hello {
                    version: get_u32(o, "version")?,
                }),
                K_LIST => Ok(Msg::List),
                K_SPAWN => Ok(Msg::Spawn {
                    id: get_str(o, "id")?.to_string(),
                    shell: get_str(o, "shell")?.to_string(),
                    args: get_str_vec(o, "args")?,
                    cwd: get_opt_str(o, "cwd")?,
                    cols: get_u16(o, "cols")?,
                    rows: get_u16(o, "rows")?,
                    env: get_env(o, "env")?,
                }),
                K_ATTACH => Ok(Msg::Attach {
                    id: get_str(o, "id")?.to_string(),
                    cols: get_u16(o, "cols")?,
                    rows: get_u16(o, "rows")?,
                }),
                K_DETACH => Ok(Msg::Detach {
                    id: get_str(o, "id")?.to_string(),
                }),
                K_RESIZE => Ok(Msg::Resize {
                    id: get_str(o, "id")?.to_string(),
                    cols: get_u16(o, "cols")?,
                    rows: get_u16(o, "rows")?,
                }),
                K_KILL => Ok(Msg::Kill {
                    id: get_str(o, "id")?.to_string(),
                }),
                K_WELCOME => Ok(Msg::Welcome {
                    version: get_u32(o, "version")?,
                    pid: get_u32(o, "pid")?,
                }),
                K_SESSIONS => {
                    let arr = field(o, "items")?
                        .as_array()
                        .ok_or_else(|| "field items is not an array".to_string())?;
                    let mut items = Vec::with_capacity(arr.len());
                    for v in arr {
                        items.push(session_from_json(v)?);
                    }
                    Ok(Msg::Sessions { items })
                }
                K_EXITED => Ok(Msg::Exited {
                    id: get_str(o, "id")?.to_string(),
                    status: get_i32(o, "status")?,
                }),
                K_ERROR => Ok(Msg::Error {
                    text: get_str(o, "text")?.to_string(),
                }),
                _ => Err(format!("unknown kind byte {kind}")),
            }
        }
        _ => Err(format!("unknown kind byte {kind}")),
    }
}

#[allow(dead_code)] // keeper module not wired into the window yet
fn frame(kind: u8, payload: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(5 + payload.len());
    out.push(kind);
    out.extend_from_slice(&(payload.len() as u32).to_be_bytes());
    out.extend_from_slice(payload);
    out
}

/// Encode output bytes as one or more Output frames, each within MAX_PAYLOAD.
#[allow(dead_code)] // keeper module not wired into the window yet
pub fn encode_output(id: &str, bytes: &[u8]) -> Vec<u8> {
    let idlen = id.as_bytes().len().min(u16::MAX as usize);
    let chunk_max = MAX_PAYLOAD.saturating_sub(2 + idlen);
    if bytes.is_empty() || chunk_max == 0 {
        return frame(K_OUTPUT, &raw_payload(id, bytes));
    }
    let mut out = Vec::new();
    for chunk in bytes.chunks(chunk_max) {
        out.extend_from_slice(&frame(K_OUTPUT, &raw_payload(id, chunk)));
    }
    out
}

/// Encode one message as a frame.
#[allow(dead_code)] // keeper module not wired into the window yet
pub fn encode(m: &Msg) -> Vec<u8> {
    let (kind, payload): (u8, Vec<u8>) = match m {
        Msg::Output { id, bytes } => return encode_output(id, bytes),
        Msg::Hello { version } => (
            K_HELLO,
            json!({ "version": version }).to_string().into_bytes(),
        ),
        Msg::List => (K_LIST, b"{}".to_vec()),
        Msg::Spawn {
            id,
            shell,
            args,
            cwd,
            cols,
            rows,
            env,
        } => {
            let env_json: Vec<Value> = env.iter().map(|(k, v)| json!([k, v])).collect();
            let v = json!({
                "id": id,
                "shell": shell,
                "args": args,
                "cwd": cwd,
                "cols": cols,
                "rows": rows,
                "env": env_json
            });
            (K_SPAWN, v.to_string().into_bytes())
        }
        Msg::Attach { id, cols, rows } => (
            K_ATTACH,
            json!({ "id": id, "cols": cols, "rows": rows })
                .to_string()
                .into_bytes(),
        ),
        Msg::Detach { id } => (
            K_DETACH,
            json!({ "id": id }).to_string().into_bytes(),
        ),
        Msg::Input { id, bytes } => (K_INPUT, raw_payload(id, bytes)),
        Msg::Resize { id, cols, rows } => (
            K_RESIZE,
            json!({ "id": id, "cols": cols, "rows": rows })
                .to_string()
                .into_bytes(),
        ),
        Msg::Kill { id } => (K_KILL, json!({ "id": id }).to_string().into_bytes()),
        Msg::Welcome { version, pid } => (
            K_WELCOME,
            json!({ "version": version, "pid": pid })
                .to_string()
                .into_bytes(),
        ),
        Msg::Sessions { items } => {
            let arr: Vec<Value> = items.iter().map(session_to_json).collect();
            (
                K_SESSIONS,
                json!({ "items": arr }).to_string().into_bytes(),
            )
        }
        Msg::Replay { id, bytes } => (K_REPLAY, raw_payload(id, bytes)),
        Msg::Exited { id, status } => (
            K_EXITED,
            json!({ "id": id, "status": status })
                .to_string()
                .into_bytes(),
        ),
        Msg::Error { text } => (
            K_ERROR,
            json!({ "text": text }).to_string().into_bytes(),
        ),
    };
    frame(kind, &payload)
}

/// Take complete frames from the front of `buf` (and remove them).
/// A broken frame gives Err and the caller closes the connection.
#[allow(dead_code)] // keeper module not wired into the window yet
pub fn decode_all(buf: &mut Vec<u8>) -> Result<Vec<Msg>, String> {
    let mut out = Vec::new();
    let mut pos = 0usize;
    let mut err: Option<String> = None;
    loop {
        if buf.len() - pos < 5 {
            break;
        }
        let kind = buf[pos];
        let len = u32::from_be_bytes([
            buf[pos + 1],
            buf[pos + 2],
            buf[pos + 3],
            buf[pos + 4],
        ]) as usize;
        if len > MAX_PAYLOAD {
            err = Some(format!("frame length {len} exceeds {MAX_PAYLOAD}"));
            break;
        }
        if buf.len() - pos < 5 + len {
            break;
        }
        let payload = &buf[pos + 5..pos + 5 + len];
        match decode_one(kind, payload) {
            Ok(m) => {
                out.push(m);
                pos += 5 + len;
            }
            Err(e) => {
                err = Some(e);
                break;
            }
        }
    }
    if pos > 0 {
        buf.drain(..pos);
    }
    match err {
        Some(e) => Err(e),
        None => Ok(out),
    }
}

// ---------------------------------------------------------------------------
// Output ring
// ---------------------------------------------------------------------------

/// Bounded byte buffer that keeps the newest output for a Replay.
#[allow(dead_code)] // keeper module not wired into the window yet
pub struct Ring {
    buf: VecDeque<u8>,
    max: usize,
    total: u64,
    dropped: bool,
}

#[allow(dead_code)] // keeper module not wired into the window yet
impl Ring {
    #[allow(dead_code)] // keeper module not wired into the window yet
    pub fn new(max_bytes: usize) -> Self {
        Ring {
            buf: VecDeque::new(),
            max: max_bytes,
            total: 0,
            dropped: false,
        }
    }

    #[allow(dead_code)] // keeper module not wired into the window yet
    pub fn push(&mut self, bytes: &[u8]) {
        if bytes.is_empty() {
            return;
        }
        self.total = self.total.saturating_add(bytes.len() as u64);
        if self.max == 0 {
            self.dropped = true;
            return;
        }
        if bytes.len() > self.max {
            self.buf.clear();
            self.buf.extend(&bytes[bytes.len() - self.max..]);
            self.dropped = true;
            return;
        }
        let overflow = (self.buf.len() + bytes.len()).saturating_sub(self.max);
        if overflow > 0 {
            self.buf.drain(..overflow);
            self.dropped = true;
        }
        self.buf.extend(bytes);
    }

    #[allow(dead_code)] // keeper module not wired into the window yet
    pub fn len(&self) -> usize {
        self.buf.len()
    }

    #[allow(dead_code)] // keeper module not wired into the window yet
    pub fn total_seen(&self) -> u64 {
        self.total
    }

    /// Content for a Replay. When old data was dropped the cut can be inside an
    /// escape sequence or a UTF-8 character: start after the first `\n` in the
    /// kept data (if one is in the first 4096 bytes) and reset attributes.
    #[allow(dead_code)] // keeper module not wired into the window yet
    pub fn replay(&self) -> Vec<u8> {
        let data: Vec<u8> = self.buf.iter().copied().collect();
        if !self.dropped {
            return data;
        }
        let limit = data.len().min(4096);
        let cut = data[..limit].iter().position(|&b| b == b'\n');
        let mut out = Vec::with_capacity(data.len() + 4);
        out.extend_from_slice(b"\x1b[0m");
        match cut {
            Some(pos) => out.extend_from_slice(&data[pos + 1..]),
            None => out.extend_from_slice(&data),
        }
        out
    }

    #[allow(dead_code)] // keeper module not wired into the window yet
    pub fn clear(&mut self) {
        self.buf.clear();
        self.dropped = false;
    }
}

// ---------------------------------------------------------------------------
// Session table
// ---------------------------------------------------------------------------

struct Entry {
    info: SessionInfo,
    ring: Ring,
}

/// The keeper's state without the processes.
#[allow(dead_code)] // keeper module not wired into the window yet
pub struct Table {
    max: usize,
    items: Vec<Entry>,
}

#[allow(dead_code)] // keeper module not wired into the window yet
impl Table {
    #[allow(dead_code)] // keeper module not wired into the window yet
    pub fn new(max_sessions: usize) -> Self {
        Table {
            max: max_sessions,
            items: Vec::new(),
        }
    }

    #[allow(dead_code)] // keeper module not wired into the window yet
    pub fn add(&mut self, info: SessionInfo, ring_bytes: usize) -> Result<(), String> {
        if self.items.iter().any(|e| e.info.id == info.id) {
            return Err(format!("duplicate session id {}", info.id));
        }
        if self.items.len() >= self.max {
            return Err("session table full".to_string());
        }
        self.items.push(Entry {
            info,
            ring: Ring::new(ring_bytes),
        });
        Ok(())
    }

    #[allow(dead_code)] // keeper module not wired into the window yet
    pub fn get(&self, id: &str) -> Option<&SessionInfo> {
        self.items
            .iter()
            .find(|e| e.info.id == id)
            .map(|e| &e.info)
    }

    /// Oldest first (by start time, insertion order on ties).
    #[allow(dead_code)] // keeper module not wired into the window yet
    pub fn list(&self) -> Vec<SessionInfo> {
        let mut v: Vec<SessionInfo> = self.items.iter().map(|e| e.info.clone()).collect();
        v.sort_by_key(|s| s.started_at);
        v
    }

    #[allow(dead_code)] // keeper module not wired into the window yet
    pub fn on_output(&mut self, id: &str, bytes: &[u8], now: i64) {
        if let Some(e) = self.items.iter_mut().find(|e| e.info.id == id) {
            e.ring.push(bytes);
            e.info.last_output_at = now;
        }
    }

    #[allow(dead_code)] // keeper module not wired into the window yet
    pub fn replay(&self, id: &str) -> Option<Vec<u8>> {
        self.items
            .iter()
            .find(|e| e.info.id == id)
            .map(|e| e.ring.replay())
    }

    #[allow(dead_code)] // keeper module not wired into the window yet
    pub fn set_attached(&mut self, id: &str, on: bool) -> bool {
        if let Some(e) = self.items.iter_mut().find(|e| e.info.id == id) {
            e.info.attached = on;
            true
        } else {
            false
        }
    }

    #[allow(dead_code)] // keeper module not wired into the window yet
    pub fn resize(&mut self, id: &str, cols: u16, rows: u16) -> bool {
        if let Some(e) = self.items.iter_mut().find(|e| e.info.id == id) {
            e.info.cols = cols;
            e.info.rows = rows;
            true
        } else {
            false
        }
    }

    /// alive = false, kept for one more attach.
    #[allow(dead_code)] // keeper module not wired into the window yet
    pub fn mark_exited(&mut self, id: &str) -> bool {
        if let Some(e) = self.items.iter_mut().find(|e| e.info.id == id) {
            e.info.alive = false;
            true
        } else {
            false
        }
    }

    #[allow(dead_code)] // keeper module not wired into the window yet
    pub fn remove(&mut self, id: &str) -> bool {
        let before = self.items.len();
        self.items.retain(|e| e.info.id != id);
        self.items.len() != before
    }

    /// Sessions to end by themselves: not alive and not attached; or alive,
    /// not attached and silent for more than `idle_secs` (0 = never).
    #[allow(dead_code)] // keeper module not wired into the window yet
    pub fn expired(&self, now: i64, idle_secs: i64) -> Vec<String> {
        let mut out = Vec::new();
        for e in &self.items {
            if e.info.attached {
                continue;
            }
            if !e.info.alive {
                out.push(e.info.id.clone());
            } else if idle_secs > 0
                && now.saturating_sub(e.info.last_output_at) > idle_secs
            {
                out.push(e.info.id.clone());
            }
        }
        out
    }
}

// ---------------------------------------------------------------------------
// Ids and paths
// ---------------------------------------------------------------------------

/// 1..=64 chars of [A-Za-z0-9_-].
#[allow(dead_code)] // keeper module not wired into the window yet
pub fn valid_id(id: &str) -> bool {
    let n = id.len();
    if n == 0 || n > 64 {
        return false;
    }
    id.bytes()
        .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
}

/// "s" + 8 hex chars from a simple mix of seed and n.
#[allow(dead_code)] // keeper module not wired into the window yet
pub fn new_id(seed: u64, n: u32) -> String {
    let mut x = seed ^ (n as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15);
    x ^= x >> 33;
    x = x.wrapping_mul(0xFF51_AFD7_ED55_8CCD);
    x ^= x >> 33;
    x = x.wrapping_mul(0xC4CE_B9FE_1A85_EC53);
    x ^= x >> 33;
    format!("s{:08x}", (x & 0xFFFF_FFFF) as u32)
}

/// `$XDG_RUNTIME_DIR/vaanam/keeper.sock` when the runtime dir is given, else
/// `<data_dir>/keeper-<uid>.sock`. Falls back to `/tmp/vaanam-<uid>/keeper.sock`
/// when the path would be too long for a Unix socket.
#[allow(dead_code)] // keeper module not wired into the window yet
pub fn socket_path(runtime_dir: Option<&str>, data_dir: &str, uid: u32) -> String {
    let p = match runtime_dir {
        Some(rd) if !rd.is_empty() => {
            format!("{}/vaanam/keeper.sock", rd.trim_end_matches('/'))
        }
        _ => format!(
            "{}/keeper-{}.sock",
            data_dir.trim_end_matches('/'),
            uid
        ),
    };
    if p.len() < 104 {
        p
    } else {
        format!("/tmp/vaanam-{}/keeper.sock", uid)
    }
}

// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;

    fn rt(m: &Msg) -> Msg {
        let mut buf = encode(m);
        let mut msgs = decode_all(&mut buf).expect("decode");
        assert_eq!(msgs.len(), 1);
        assert!(buf.is_empty());
        msgs.remove(0)
    }

    fn info(id: &str, started: i64) -> SessionInfo {
        SessionInfo {
            id: id.to_string(),
            pid: 100,
            cwd: Some("/tmp".to_string()),
            title: "bash".to_string(),
            cols: 80,
            rows: 24,
            attached: false,
            started_at: started,
            last_output_at: started,
            alive: true,
        }
    }

    #[test]
    fn round_trip_all_variants() {
        let cases: Vec<Msg> = vec![
            Msg::Hello { version: VERSION },
            Msg::List,
            Msg::Spawn {
                id: "s1".into(),
                shell: "/bin/bash".into(),
                args: vec!["-l".into()],
                cwd: Some("/home/u".into()),
                cols: 80,
                rows: 24,
                env: vec![("TERM".into(), "xterm-256color".into())],
            },
            Msg::Spawn {
                id: "s2".into(),
                shell: "/bin/sh".into(),
                args: vec![],
                cwd: None,
                cols: 1,
                rows: 1,
                env: vec![],
            },
            Msg::Attach {
                id: "s1".into(),
                cols: 120,
                rows: 40,
            },
            Msg::Detach { id: "s1".into() },
            Msg::Input {
                id: "s1".into(),
                bytes: vec![],
            },
            Msg::Input {
                id: "s1".into(),
                bytes: b"ls -la\n".to_vec(),
            },
            Msg::Resize {
                id: "s1".into(),
                cols: 80,
                rows: 24,
            },
            Msg::Kill { id: "s1".into() },
            Msg::Welcome {
                version: VERSION,
                pid: 4242,
            },
            Msg::Sessions { items: vec![] },
            Msg::Sessions {
                items: vec![SessionInfo {
                    id: "s1".into(),
                    pid: 7,
                    cwd: Some("/tmp".into()),
                    title: "bash".into(),
                    cols: 80,
                    rows: 24,
                    attached: true,
                    started_at: 100,
                    last_output_at: 200,
                    alive: true,
                }],
            },
            Msg::Replay {
                id: "s1".into(),
                bytes: vec![],
            },
            Msg::Replay {
                id: "s1".into(),
                bytes: vec![0u8, 1, 2, 255],
            },
            Msg::Output {
                id: "s1".into(),
                bytes: vec![],
            },
            Msg::Output {
                id: "s1".into(),
                bytes: vec![b'x'; 70000],
            },
            Msg::Exited {
                id: "s1".into(),
                status: 0,
            },
            Msg::Exited {
                id: "s1".into(),
                status: -1,
            },
            Msg::Error {
                text: "boom".into(),
            },
        ];
        assert!(cases.len() >= 20);
        for m in &cases {
            assert_eq!(&rt(m), m);
        }
    }

    #[test]
    fn round_trip_non_ascii() {
        let m = Msg::Error {
            text: "h\u{e9}llo \u{65e5}\u{672c}\u{8a9e}".into(),
        };
        assert_eq!(rt(&m), m);
        let m = Msg::Spawn {
            id: "s\u{e9}".into(),
            shell: "/bin/bash".into(),
            args: vec!["--title=\u{fc}".into()],
            cwd: Some("/home/\u{fc}".into()),
            cols: 80,
            rows: 24,
            env: vec![("LANG".into(), "en_US.UTF-8".into())],
        };
        assert_eq!(rt(&m), m);
        let m = Msg::Output {
            id: "s1".into(),
            bytes: "h\u{e9}llo".as_bytes().to_vec(),
        };
        assert_eq!(rt(&m), m);
        let m = Msg::Sessions {
            items: vec![SessionInfo {
                id: "s1".into(),
                pid: 1,
                cwd: None,
                title: "\u{65e5}\u{672c}\u{8a9e}".into(),
                cols: 80,
                rows: 24,
                attached: false,
                started_at: 0,
                last_output_at: 0,
                alive: false,
            }],
        };
        assert_eq!(rt(&m), m);
    }

    #[test]
    fn two_frames_in_one_buffer() {
        let a = Msg::Hello { version: 1 };
        let b = Msg::Kill { id: "s1".into() };
        let mut buf = encode(&a);
        buf.extend(encode(&b));
        let msgs = decode_all(&mut buf).expect("decode");
        assert_eq!(msgs, vec![a, b]);
        assert!(buf.is_empty());
    }

    #[test]
    fn cut_at_every_byte_position() {
        let m = Msg::Spawn {
            id: "s1".into(),
            shell: "/bin/bash".into(),
            args: vec!["-l".into()],
            cwd: Some("/tmp".into()),
            cols: 80,
            rows: 24,
            env: vec![("A".into(), "B".into())],
        };
        let full = encode(&m);
        let mut buf = Vec::new();
        let mut got: Vec<Msg> = Vec::new();
        for (i, b) in full.iter().enumerate() {
            buf.push(*b);
            let msgs = decode_all(&mut buf).expect("decode");
            if i + 1 < full.len() {
                assert!(msgs.is_empty(), "message arrived early at byte {}", i);
            } else {
                assert_eq!(msgs.len(), 1);
                got.extend(msgs);
            }
        }
        assert_eq!(got, vec![m]);
        assert!(buf.is_empty());
    }

    #[test]
    fn cut_at_every_byte_position_raw() {
        let m = Msg::Output {
            id: "s1".into(),
            bytes: b"hello world".to_vec(),
        };
        let full = encode(&m);
        let mut buf = Vec::new();
        let mut got: Vec<Msg> = Vec::new();
        for (i, b) in full.iter().enumerate() {
            buf.push(*b);
            let msgs = decode_all(&mut buf).expect("decode");
            if i + 1 < full.len() {
                assert!(msgs.is_empty());
            } else {
                got.extend(msgs);
            }
        }
        assert_eq!(got, vec![m]);
    }

    #[test]
    fn length_too_big() {
        let mut buf = Vec::new();
        buf.push(K_HELLO);
        buf.extend_from_slice(&((MAX_PAYLOAD as u32) + 1).to_be_bytes());
        let r = decode_all(&mut buf);
        assert!(r.is_err());
        assert!(buf.len() == 5);
    }

    #[test]
    fn length_at_limit_is_accepted() {
        let mut buf = Vec::new();
        buf.push(K_ERROR);
        buf.extend_from_slice(&(MAX_PAYLOAD as u32).to_be_bytes());
        // payload not there yet: no error, nothing decoded
        let r = decode_all(&mut buf).expect("no error yet");
        assert!(r.is_empty());
        assert_eq!(buf.len(), 5);
    }

    #[test]
    fn unknown_kind() {
        let mut buf = vec![200u8];
        buf.extend_from_slice(&0u32.to_be_bytes());
        let r = decode_all(&mut buf);
        assert!(r.is_err());
    }

    #[test]
    fn bad_json() {
        let mut buf = vec![K_HELLO];
        let payload = b"not json";
        buf.extend_from_slice(&(payload.len() as u32).to_be_bytes());
        buf.extend_from_slice(payload);
        let r = decode_all(&mut buf);
        assert!(r.is_err());
    }

    #[test]
    fn bad_json_missing_field() {
        let mut buf = vec![K_KILL];
        let payload = b"{}";
        buf.extend_from_slice(&(payload.len() as u32).to_be_bytes());
        buf.extend_from_slice(payload);
        assert!(decode_all(&mut buf).is_err());
    }

    #[test]
    fn raw_frame_too_short() {
        let mut buf = vec![K_INPUT];
        let payload = [0u8, 5];
        buf.extend_from_slice(&(payload.len() as u32).to_be_bytes());
        buf.extend_from_slice(&payload);
        assert!(decode_all(&mut buf).is_err());
    }

    #[test]
    fn ring_under_limit() {
        let mut r = Ring::new(16);
        r.push(b"abc");
        r.push(b"def");
        assert_eq!(r.len(), 6);
        assert_eq!(r.total_seen(), 6);
        assert_eq!(r.replay(), b"abcdef");
    }

    #[test]
    fn ring_exactly_at_limit() {
        let mut r = Ring::new(8);
        r.push(b"12345678");
        assert_eq!(r.len(), 8);
        assert_eq!(r.total_seen(), 8);
        assert_eq!(r.replay(), b"12345678");
    }

    #[test]
    fn ring_far_over_limit() {
        let mut r = Ring::new(8);
        r.push(b"0123456789abcdef");
        assert_eq!(r.len(), 8);
        assert_eq!(r.total_seen(), 16);
        let rep = r.replay();
        assert!(rep.ends_with(b"89abcdef"));
        assert_eq!(rep.len(), 8 + 4);
    }

    #[test]
    fn ring_drops_oldest() {
        let mut r = Ring::new(10);
        r.push(b"aaaa");
        r.push(b"bbbb");
        r.push(b"cccc");
        assert_eq!(r.len(), 10);
        assert_eq!(r.total_seen(), 12);
        let rep = r.replay();
        assert!(rep.ends_with(b"aabbbbcccc"));
    }

    #[test]
    fn ring_replay_cut_with_newline() {
        let mut r = Ring::new(12);
        r.push(b"line1\nline2\nline3\n");
        // kept: "ine2\nline3\n" (12 bytes), dropped = true
        assert_eq!(r.len(), 12);
        let rep = r.replay();
        assert!(rep.starts_with(b"\x1b[0m"));
        assert!(rep.ends_with(b"line3\n"));
        assert!(!rep.windows(5).any(|w| w == b"ine2\n"));
    }

    #[test]
    fn ring_replay_cut_without_newline() {
        let mut r = Ring::new(8);
        r.push(b"0123456789abcdef");
        let rep = r.replay();
        assert!(rep.starts_with(b"\x1b[0m"));
        assert!(rep.ends_with(b"89abcdef"));
        assert_eq!(rep.len(), 4 + 8);
    }

    #[test]
    fn ring_replay_no_drop_no_reset() {
        let mut r = Ring::new(64);
        r.push(b"hello\n");
        assert_eq!(r.replay(), b"hello\n");
    }

    #[test]
    fn ring_clear() {
        let mut r = Ring::new(16);
        r.push(b"abcdefghijklmnopqrst");
        assert!(r.len() > 0);
        r.clear();
        assert_eq!(r.len(), 0);
        assert!(r.replay().is_empty());
        r.push(b"xy");
        assert_eq!(r.replay(), b"xy");
    }

    #[test]
    fn ring_zero_max() {
        let mut r = Ring::new(0);
        r.push(b"abc");
        assert_eq!(r.len(), 0);
        assert_eq!(r.total_seen(), 3);
        assert!(r.replay().starts_with(b"\x1b[0m"));
    }

    #[test]
    fn table_add_get_list() {
        let mut t = Table::new(4);
        assert!(t.add(info("s1", 100), 1024).is_ok());
        assert!(t.add(info("s2", 50), 1024).is_ok());
        assert!(t.get("s1").is_some());
        assert!(t.get("nope").is_none());
        let l = t.list();
        assert_eq!(l.len(), 2);
        assert_eq!(l[0].id, "s2");
        assert_eq!(l[1].id, "s1");
    }

    #[test]
    fn table_duplicate_and_full() {
        let mut t = Table::new(2);
        assert!(t.add(info("s1", 1), 16).is_ok());
        assert!(t.add(info("s1", 2), 16).is_err());
        assert!(t.add(info("s2", 2), 16).is_ok());
        assert!(t.add(info("s3", 3), 16).is_err());
        assert_eq!(t.list().len(), 2);
    }

    #[test]
    fn table_output_and_replay() {
        let mut t = Table::new(4);
        assert!(t.add(info("s1", 1), 8).is_ok());
        t.on_output("s1", b"hello", 10);
        assert_eq!(t.get("s1").map(|s| s.last_output_at), Some(10));
        assert_eq!(t.replay("s1"), Some(b"hello".to_vec()));
        assert_eq!(t.replay("nope"), None);
        t.on_output("nope", b"x", 11);
        assert_eq!(t.replay("s1"), Some(b"hello".to_vec()));
    }

    #[test]
    fn table_attach_resize_exit_remove() {
        let mut t = Table::new(4);
        assert!(t.add(info("s1", 1), 16).is_ok());
        assert!(t.set_attached("s1", true));
        assert_eq!(t.get("s1").map(|s| s.attached), Some(true));
        assert!(!t.set_attached("nope", true));
        assert!(t.resize("s1", 100, 30));
        let s = t.get("s1").expect("session");
        assert_eq!((s.cols, s.rows), (100, 30));
        assert!(!t.resize("nope", 1, 1));
        assert!(t.mark_exited("s1"));
        assert_eq!(t.get("s1").map(|s| s.alive), Some(false));
        assert!(!t.mark_exited("nope"));
        assert!(t.remove("s1"));
        assert!(!t.remove("s1"));
        assert!(t.get("s1").is_none());
    }

    #[test]
    fn table_expired_rules() {
        let mut t = Table::new(8);
        assert!(t.add(info("dead", 1), 16).is_ok());
        assert!(t.add(info("idle", 2), 16).is_ok());
        assert!(t.add(info("busy", 3), 16).is_ok());
        assert!(t.add(info("att", 4), 16).is_ok());
        t.mark_exited("dead");
        t.on_output("idle", b"x", 100);
        t.on_output("busy", b"x", 180);
        t.on_output("att", b"x", 100);
        t.set_attached("att", true);
        t.mark_exited("att");
        let e = t.expired(200, 50);
        assert!(e.contains(&"dead".to_string()));
        assert!(e.contains(&"idle".to_string()));
        assert!(!e.contains(&"busy".to_string()));
        assert!(!e.contains(&"att".to_string()));
        // idle_secs = 0 means never expire alive sessions
        let e0 = t.expired(100000, 0);
        assert!(e0.contains(&"dead".to_string()));
        assert!(!e0.contains(&"idle".to_string()));
        assert!(!e0.contains(&"busy".to_string()));
    }

    #[test]
    fn table_expired_not_yet() {
        let mut t = Table::new(4);
        assert!(t.add(info("s1", 1), 16).is_ok());
        t.on_output("s1", b"x", 100);
        assert!(t.expired(120, 50).is_empty());
        assert_eq!(t.expired(151, 50), vec!["s1".to_string()]);
    }

    #[test]
    fn valid_id_cases() {
        assert!(valid_id("s1"));
        assert!(valid_id("abc_DEF-123"));
        assert!(valid_id(&"a".repeat(64)));
        assert!(!valid_id(""));
        assert!(!valid_id(&"a".repeat(65)));
        assert!(!valid_id("has space"));
        assert!(!valid_id("has/slash"));
        assert!(!valid_id("has.dot"));
        assert!(!valid_id("caf\u{e9}"));
    }

    #[test]
    fn new_id_cases() {
        let a = new_id(42, 1);
        let b = new_id(42, 2);
        let c = new_id(43, 1);
        assert_ne!(a, b);
        assert_ne!(a, c);
        assert!(a.starts_with('s'));
        assert_eq!(a.len(), 9);
        assert!(valid_id(&a));
        assert!(valid_id(&b));
        assert!(valid_id(&c));
        assert_eq!(new_id(42, 1), a);
    }

    #[test]
    fn socket_path_cases() {
        let p = socket_path(Some("/run/user/1000"), "/home/u/.local/share/vaanam", 1000);
        assert_eq!(p, "/run/user/1000/vaanam/keeper.sock");
        let p = socket_path(None, "/home/u/.local/share/vaanam", 1000);
        assert_eq!(p, "/home/u/.local/share/vaanam/keeper-1000.sock");
        let long = format!("/very/long/{}", "x".repeat(120));
        let p = socket_path(None, &long, 1000);
        assert_eq!(p, "/tmp/vaanam-1000/keeper.sock");
        let p = socket_path(Some(""), "/data", 7);
        assert_eq!(p, "/data/keeper-7.sock");
    }

    // -----------------------------------------------------------------------
    // Additional edge-case tests
    // -----------------------------------------------------------------------

    #[test]
    fn decode_empty_buffer_is_noop() {
        let mut buf: Vec<u8> = Vec::new();
        let msgs = decode_all(&mut buf).expect("empty buffer is not an error");
        assert!(msgs.is_empty());
        assert!(buf.is_empty());
    }

    #[test]
    fn decode_partial_header_is_noop() {
        for n in 0..5 {
            let mut buf = vec![K_HELLO; n];
            let msgs = decode_all(&mut buf).expect("partial header is not an error");
            assert!(msgs.is_empty());
            assert_eq!(buf.len(), n);
        }
    }

    #[test]
    fn decode_partial_payload_is_noop() {
        let m = Msg::Kill { id: "s1".into() };
        let full = encode(&m);
        for cut in 5..full.len() {
            let mut buf = full[..cut].to_vec();
            let msgs = decode_all(&mut buf).expect("partial payload is not an error");
            assert!(msgs.is_empty(), "decoded early at cut {}", cut);
            assert_eq!(buf.len(), cut);
        }
    }

    #[test]
    fn decode_good_frame_then_bad_frame_keeps_bad() {
        let good = encode(&Msg::Hello { version: 1 });
        let mut buf = good.clone();
        buf.push(200u8);
        buf.extend_from_slice(&0u32.to_be_bytes());
        let r = decode_all(&mut buf);
        assert!(r.is_err());
        // The good frame was consumed; the bad frame remains.
        assert_eq!(buf.len(), 5);
        assert_eq!(buf[0], 200);
    }

    #[test]
    fn decode_raw_empty_id_and_empty_bytes() {
        let m = Msg::Input {
            id: String::new(),
            bytes: Vec::new(),
        };
        assert_eq!(rt(&m), m);
        let m = Msg::Output {
            id: String::new(),
            bytes: Vec::new(),
        };
        assert_eq!(rt(&m), m);
        let m = Msg::Replay {
            id: String::new(),
            bytes: Vec::new(),
        };
        assert_eq!(rt(&m), m);
    }

    #[test]
    fn decode_raw_id_truncated() {
        let mut buf = vec![K_INPUT];
        let payload = [0u8, 5, b'a', b'b'];
        buf.extend_from_slice(&(payload.len() as u32).to_be_bytes());
        buf.extend_from_slice(&payload);
        assert!(decode_all(&mut buf).is_err());
    }

    #[test]
    fn decode_raw_id_not_utf8() {
        let mut buf = vec![K_INPUT];
        let payload = [0u8, 2, 0xC3, 0x28];
        buf.extend_from_slice(&(payload.len() as u32).to_be_bytes());
        buf.extend_from_slice(&payload);
        assert!(decode_all(&mut buf).is_err());
    }

    #[test]
    fn decode_raw_id_truncated_utf8() {
        let mut buf = vec![K_INPUT];
        // idlen 3, bytes E2 82 (truncated three-byte sequence)
        let payload = [0u8, 3, 0xE2, 0x82];
        buf.extend_from_slice(&(payload.len() as u32).to_be_bytes());
        buf.extend_from_slice(&payload);
        assert!(decode_all(&mut buf).is_err());
    }

    #[test]
    fn decode_raw_id_emoji_and_tamil() {
        let id = "s\u{1F600}\u{0B9A}\u{0BCD}";
        let m = Msg::Output {
            id: id.to_string(),
            bytes: b"ok".to_vec(),
        };
        assert_eq!(rt(&m), m);
    }

    #[test]
    fn decode_raw_id_combining_marks() {
        let id = "e\u{0301}a\u{0300}";
        let m = Msg::Input {
            id: id.to_string(),
            bytes: vec![0u8, 255],
        };
        assert_eq!(rt(&m), m);
    }

    #[test]
    fn decode_raw_payload_ends_inside_escape_sequence() {
        // Raw payload is opaque bytes; an escape sequence cut in half must
        // survive the round trip unchanged.
        let bytes = b"\x1b[31".to_vec();
        let m = Msg::Output {
            id: "s1".into(),
            bytes,
        };
        assert_eq!(rt(&m), m);
    }

    #[test]
    fn decode_raw_payload_ends_inside_utf8() {
        let bytes = vec![0xE2, 0x82];
        let m = Msg::Output {
            id: "s1".into(),
            bytes,
        };
        assert_eq!(rt(&m), m);
    }

    #[test]
    fn decode_json_wrong_types() {
        let cases: Vec<(u8, &[u8])> = vec![
            (K_HELLO, b"{\"version\":\"1\"}"),
            (K_HELLO, b"{\"version\":-1}"),
            (K_HELLO, b"{\"version\":4294967296}"),
            (K_KILL, b"{\"id\":5}"),
            (K_KILL, b"{\"id\":null}"),
            (K_ATTACH, b"{\"id\":\"s1\",\"cols\":\"80\",\"rows\":24}"),
            (K_ATTACH, b"{\"id\":\"s1\",\"cols\":65536,\"rows\":24}"),
            (K_RESIZE, b"{\"id\":\"s1\",\"cols\":80,\"rows\":-1}"),
            (K_EXITED, b"{\"id\":\"s1\",\"status\":2147483648}"),
            (K_EXITED, b"{\"id\":\"s1\",\"status\":-2147483649}"),
            (K_WELCOME, b"{\"version\":1,\"pid\":4294967296}"),
            (K_SPAWN, b"{\"id\":\"s1\",\"shell\":\"/bin/sh\",\"args\":\"-l\",\"cwd\":null,\"cols\":80,\"rows\":24,\"env\":[]}"),
            (K_SPAWN, b"{\"id\":\"s1\",\"shell\":\"/bin/sh\",\"args\":[],\"cwd\":5,\"cols\":80,\"rows\":24,\"env\":[]}"),
            (K_SPAWN, b"{\"id\":\"s1\",\"shell\":\"/bin/sh\",\"args\":[],\"cwd\":null,\"cols\":80,\"rows\":24,\"env\":[[\"A\"]]}"),
            (K_SPAWN, b"{\"id\":\"s1\",\"shell\":\"/bin/sh\",\"args\":[],\"cwd\":null,\"cols\":80,\"rows\":24,\"env\":[[\"A\",\"B\",\"C\"]]}"),
            (K_SPAWN, b"{\"id\":\"s1\",\"shell\":\"/bin/sh\",\"args\":[],\"cwd\":null,\"cols\":80,\"rows\":24,\"env\":[[\"A\",5]]}"),
            (K_SESSIONS, b"{\"items\":{}}"),
            (K_SESSIONS, b"{\"items\":[5]}"),
            (K_SESSIONS, b"{\"items\":[{\"id\":\"s1\"}]}"),
            (K_SESSIONS, b"{\"items\":[{\"id\":\"s1\",\"pid\":1,\"cwd\":null,\"title\":\"t\",\"cols\":80,\"rows\":24,\"attached\":\"yes\",\"started_at\":0,\"last_output_at\":0,\"alive\":true}]}"),
            (K_ERROR, b"{\"text\":5}"),
        ];
        for (kind, payload) in cases {
            let mut buf = vec![kind];
            buf.extend_from_slice(&(payload.len() as u32).to_be_bytes());
            buf.extend_from_slice(payload);
            assert!(
                decode_all(&mut buf).is_err(),
                "kind {} payload {:?} should be rejected",
                kind,
                std::str::from_utf8(payload).unwrap_or("<non-utf8>")
            );
        }
    }

    #[test]
    fn decode_json_missing_fields() {
        let cases: Vec<(u8, &[u8])> = vec![
            (K_HELLO, b"{}"),
            (K_SPAWN, b"{\"id\":\"s1\"}"),
            (K_ATTACH, b"{\"id\":\"s1\"}"),
            (K_DETACH, b"{}"),
            (K_RESIZE, b"{\"id\":\"s1\"}"),
            (K_KILL, b"{}"),
            (K_WELCOME, b"{\"version\":1}"),
            (K_SESSIONS, b"{}"),
            (K_EXITED, b"{\"id\":\"s1\"}"),
            (K_ERROR, b"{}"),
        ];
        for (kind, payload) in cases {
            let mut buf = vec![kind];
            buf.extend_from_slice(&(payload.len() as u32).to_be_bytes());
            buf.extend_from_slice(payload);
            assert!(
                decode_all(&mut buf).is_err(),
                "kind {} payload {:?} should be rejected",
                kind,
                std::str::from_utf8(payload).unwrap_or("<non-utf8>")
            );
        }
    }

    #[test]
    fn decode_json_not_utf8() {
        let mut buf = vec![K_ERROR];
        let payload = [0xFF, 0xFE];
        buf.extend_from_slice(&(payload.len() as u32).to_be_bytes());
        buf.extend_from_slice(&payload);
        assert!(decode_all(&mut buf).is_err());
    }

    #[test]
    fn decode_json_empty_payload() {
        let mut buf = vec![K_LIST];
        buf.extend_from_slice(&0u32.to_be_bytes());
        assert!(decode_all(&mut buf).is_err());
    }

    #[test]
    fn decode_json_trailing_garbage() {
        let mut buf = vec![K_KILL];
        let payload = b"{\"id\":\"s1\"} trailing";
        buf.extend_from_slice(&(payload.len() as u32).to_be_bytes());
        buf.extend_from_slice(payload);
        assert!(decode_all(&mut buf).is_err());
    }

    #[test]
    fn decode_json_extreme_integers() {
        // i64::MIN and i64::MAX are valid for started_at/last_output_at.
        let payload = format!(
            "{{\"items\":[{{\"id\":\"s1\",\"pid\":4294967295,\"cwd\":null,\"title\":\"t\",\"cols\":65535,\"rows\":65535,\"attached\":false,\"started_at\":{},\"last_output_at\":{},\"alive\":true}}]}}",
            i64::MIN,
            i64::MAX
        );
        let mut buf = vec![K_SESSIONS];
        buf.extend_from_slice(&(payload.len() as u32).to_be_bytes());
        buf.extend_from_slice(payload.as_bytes());
        let msgs = decode_all(&mut buf).expect("extreme integers decode");
        assert_eq!(msgs.len(), 1);
        match &msgs[0] {
            Msg::Sessions { items } => {
                assert_eq!(items.len(), 1);
                assert_eq!(items[0].pid, u32::MAX);
                assert_eq!(items[0].cols, u16::MAX);
                assert_eq!(items[0].rows, u16::MAX);
                assert_eq!(items[0].started_at, i64::MIN);
                assert_eq!(items[0].last_output_at, i64::MAX);
            }
            other => panic!("unexpected message {:?}", other),
        }
    }

    #[test]
    fn decode_json_u64_max_for_i64_field_is_rejected() {
        let payload = format!(
            "{{\"items\":[{{\"id\":\"s1\",\"pid\":1,\"cwd\":null,\"title\":\"t\",\"cols\":80,\"rows\":24,\"attached\":false,\"started_at\":{},\"last_output_at\":0,\"alive\":true}}]}}",
            u64::MAX
        );
        let mut buf = vec![K_SESSIONS];
        buf.extend_from_slice(&(payload.len() as u32).to_be_bytes());
        buf.extend_from_slice(payload.as_bytes());
        assert!(decode_all(&mut buf).is_err());
    }

    #[test]
    fn decode_json_negative_for_u64_field_is_rejected() {
        let payload = b"{\"version\":-1}";
        let mut buf = vec![K_HELLO];
        buf.extend_from_slice(&(payload.len() as u32).to_be_bytes());
        buf.extend_from_slice(payload);
        assert!(decode_all(&mut buf).is_err());
    }

    #[test]
    fn decode_json_float_for_integer_field_is_rejected() {
        let payload = b"{\"version\":1.5}";
        let mut buf = vec![K_HELLO];
        buf.extend_from_slice(&(payload.len() as u32).to_be_bytes());
        buf.extend_from_slice(payload);
        assert!(decode_all(&mut buf).is_err());
    }

    #[test]
    fn decode_json_unicode_text_round_trip() {
        let m = Msg::Error {
            text: "\u{0B9A}\u{0BCD}\u{1F600}e\u{0301}".into(),
        };
        assert_eq!(rt(&m), m);
        let m = Msg::Sessions {
            items: vec![SessionInfo {
                id: "s1".into(),
                pid: 1,
                cwd: Some("/home/\u{0B9A}".into()),
                title: "\u{1F600}\u{0B9A}\u{0BCD}".into(),
                cols: 80,
                rows: 24,
                attached: false,
                started_at: 0,
                last_output_at: 0,
                alive: true,
            }],
        };
        assert_eq!(rt(&m), m);
    }

    #[test]
    fn ring_push_empty_is_noop() {
        let mut r = Ring::new(8);
        r.push(b"");
        assert_eq!(r.len(), 0);
        assert_eq!(r.total_seen(), 0);
        assert!(r.replay().is_empty());
        r.push(b"abc");
        r.push(b"");
        assert_eq!(r.len(), 3);
        assert_eq!(r.total_seen(), 3);
        assert_eq!(r.replay(), b"abc");
    }

    #[test]
    fn ring_push_exactly_max_after_data() {
        let mut r = Ring::new(4);
        r.push(b"ab");
        r.push(b"cdef");
        assert_eq!(r.len(), 4);
        assert_eq!(r.total_seen(), 6);
        let rep = r.replay();
        assert!(rep.starts_with(b"\x1b[0m"));
        assert!(rep.ends_with(b"cdef"));
    }

    #[test]
    fn ring_push_larger_than_max_keeps_tail() {
        let mut r = Ring::new(4);
        r.push(b"0123456789");
        assert_eq!(r.len(), 4);
        assert_eq!(r.total_seen(), 10);
        let rep = r.replay();
        assert!(rep.starts_with(b"\x1b[0m"));
        assert!(rep.ends_with(b"6789"));
    }

    #[test]
    fn ring_replay_newline_at_first_byte() {
        let mut r = Ring::new(4);
        r.push(b"x\nabc");
        // kept: "abc" plus? max 4, push 5 bytes -> keeps last 4: "\nabc"
        assert_eq!(r.len(), 4);
        let rep = r.replay();
        assert!(rep.starts_with(b"\x1b[0m"));
        assert!(rep.ends_with(b"abc"));
        assert!(!rep.windows(1).any(|w| w == b"\n"));
    }

    #[test]
    fn ring_replay_newline_beyond_4096_is_not_used() {
        let mut r = Ring::new(5000);
        let mut data = vec![b'a'; 4096];
        data.push(b'\n');
        data.extend_from_slice(b"tail");
        r.push(&data);
        // No drop: replay is exact.
        assert_eq!(r.replay(), data);
        // Force a drop by pushing more than max. The kept tail is 5000 bytes:
        // 4096 'b', then '\n' at index 4096, then 903 'c'. The newline sits
        // just past the first 4096 bytes of the kept data.
        let mut r2 = Ring::new(5000);
        let mut big = vec![b'b'; 4196];
        big.push(b'\n');
        big.extend_from_slice(&vec![b'c'; 903]);
        r2.push(&big);
        assert_eq!(r2.len(), 5000);
        let rep = r2.replay();
        assert!(rep.starts_with(b"\x1b[0m"));
        // The newline is at index 4096 of the kept data, outside the first
        // 4096 bytes, so the whole kept data is appended after the reset.
        assert!(rep.ends_with(&big[big.len() - 5000..]));
    }

    #[test]
    fn ring_replay_newline_at_4095_is_used() {
        let mut r = Ring::new(5000);
        let mut data = vec![b'a'; 4095];
        data.push(b'\n');
        data.extend_from_slice(&vec![b'b'; 1000]);
        r.push(&data);
        assert_eq!(r.len(), 5000);
        let rep = r.replay();
        assert!(rep.starts_with(b"\x1b[0m"));
        // Newline at index 4095 of kept data: everything after it is kept.
        assert!(rep.ends_with(&vec![b'b'; 1000]));
        assert!(!rep.windows(1).any(|w| w == b"\n"));
    }

    #[test]
    fn ring_clear_resets_dropped_flag() {
        let mut r = Ring::new(4);
        r.push(b"0123456789");
        assert!(r.replay().starts_with(b"\x1b[0m"));
        r.clear();
        assert_eq!(r.len(), 0);
        assert!(r.replay().is_empty());
        r.push(b"ab");
        assert_eq!(r.replay(), b"ab");
    }

    #[test]
    fn ring_total_seen_saturates_on_repeated_pushes() {
        let mut r = Ring::new(4);
        for _ in 0..1000 {
            r.push(b"abcd");
        }
        assert_eq!(r.len(), 4);
        assert_eq!(r.total_seen(), 4000);
        assert!(r.replay().starts_with(b"\x1b[0m"));
    }

    #[test]
    fn table_list_ties_keep_insertion_order() {
        let mut t = Table::new(8);
        assert!(t.add(info("s1", 100), 16).is_ok());
        assert!(t.add(info("s2", 100), 16).is_ok());
        assert!(t.add(info("s3", 100), 16).is_ok());
        let l = t.list();
        assert_eq!(l.iter().map(|s| s.id.as_str()).collect::<Vec<_>>(), vec!["s1", "s2", "s3"]);
    }

    #[test]
    fn table_add_zero_max_is_full() {
        let mut t = Table::new(0);
        assert!(t.add(info("s1", 1), 16).is_err());
        assert!(t.list().is_empty());
    }

    #[test]
    fn table_get_missing_and_operations_on_missing() {
        let mut t = Table::new(4);
        assert!(t.get("nope").is_none());
        assert!(!t.set_attached("nope", true));
        assert!(!t.resize("nope", 1, 1));
        assert!(!t.mark_exited("nope"));
        assert!(!t.remove("nope"));
        assert_eq!(t.replay("nope"), None);
        t.on_output("nope", b"x", 1);
        assert!(t.list().is_empty());
    }

    #[test]
    fn table_expired_boundary_is_strict() {
        let mut t = Table::new(4);
        assert!(t.add(info("s1", 1), 16).is_ok());
        t.on_output("s1", b"x", 100);
        // now - last_output_at == idle_secs is not expired (strict >).
        assert!(t.expired(150, 50).is_empty());
        assert_eq!(t.expired(151, 50), vec!["s1".to_string()]);
    }

    #[test]
    fn table_expired_attached_never_expires() {
        let mut t = Table::new(4);
        assert!(t.add(info("s1", 1), 16).is_ok());
        t.set_attached("s1", true);
        t.mark_exited("s1");
        assert!(t.expired(1_000_000, 1).is_empty());
    }

    #[test]
    fn table_expired_negative_idle_means_never() {
        let mut t = Table::new(4);
        assert!(t.add(info("s1", 1), 16).is_ok());
        t.on_output("s1", b"x", 100);
        assert!(t.expired(1_000_000, -1).is_empty());
    }

    #[test]
    fn table_expired_clock_skew_does_not_expire() {
        let mut t = Table::new(4);
        assert!(t.add(info("s1", 1), 16).is_ok());
        t.on_output("s1", b"x", 1000);
        // now < last_output_at: difference is negative, not > idle_secs.
        assert!(t.expired(500, 50).is_empty());
    }

    #[test]
    fn table_remove_then_readd_same_id() {
        let mut t = Table::new(4);
        assert!(t.add(info("s1", 1), 16).is_ok());
        assert!(t.remove("s1"));
        assert!(t.add(info("s1", 2), 16).is_ok());
        assert_eq!(t.get("s1").map(|s| s.started_at), Some(2));
    }

    #[test]
    fn table_output_updates_last_output_at_even_for_empty_bytes() {
        let mut t = Table::new(4);
        assert!(t.add(info("s1", 1), 16).is_ok());
        t.on_output("s1", b"", 42);
        assert_eq!(t.get("s1").map(|s| s.last_output_at), Some(42));
        assert_eq!(t.replay("s1"), Some(Vec::new()));
    }

    #[test]
    fn valid_id_boundaries() {
        assert!(valid_id("a"));
        assert!(valid_id("_"));
        assert!(valid_id("-"));
        assert!(valid_id("0"));
        assert!(valid_id("Z"));
        assert!(valid_id(&"a".repeat(64)));
        assert!(!valid_id(&"a".repeat(65)));
        assert!(!valid_id("a b"));
        assert!(!valid_id("a\tb"));
        assert!(!valid_id("a\nb"));
        assert!(!valid_id("a:b"));
        assert!(!valid_id("a@b"));
        assert!(!valid_id("\u{0B9A}"));
        assert!(!valid_id("\u{1F600}"));
        assert!(!valid_id("e\u{0301}"));
    }

    #[test]
    fn new_id_deterministic_and_distinct() {
        let a = new_id(0, 0);
        assert_eq!(a, new_id(0, 0));
        assert_eq!(a.len(), 9);
        assert!(a.starts_with('s'));
        assert!(valid_id(&a));
        let mut seen = std::collections::HashSet::new();
        for n in 0..1000u32 {
            let id = new_id(12345, n);
            assert!(valid_id(&id));
            assert!(seen.insert(id), "duplicate id at n={}", n);
        }
    }

    #[test]
    fn socket_path_trailing_slashes_are_trimmed() {
        let p = socket_path(Some("/run/user/1000/"), "/data/", 1000);
        assert_eq!(p, "/run/user/1000/vaanam/keeper.sock");
        let p = socket_path(None, "/data/", 7);
        assert_eq!(p, "/data/keeper-7.sock");
    }

    #[test]
    fn socket_path_empty_data_dir() {
        let p = socket_path(None, "", 7);
        assert_eq!(p, "/keeper-7.sock");
    }

    #[test]
    fn socket_path_runtime_dir_root() {
        let p = socket_path(Some("/"), "/data", 7);
        assert_eq!(p, "/vaanam/keeper.sock");
    }

    #[test]
    fn socket_path_length_boundary() {
        // 103 chars: kept as is.
        let base = "/tmp/";
        let fill = 103 - base.len() - "/keeper-7.sock".len();
        let dir = format!("{}{}", base, "x".repeat(fill));
        let p = socket_path(None, &dir, 7);
        assert_eq!(p.len(), 103);
        assert!(p.starts_with(&dir));
        // 104 chars: falls back to /tmp/vaanam-7/keeper.sock.
        let fill = 104 - base.len() - "/keeper-7.sock".len();
        let dir = format!("{}{}", base, "x".repeat(fill));
        let p = socket_path(None, &dir, 7);
        assert_eq!(p, "/tmp/vaanam-7/keeper.sock");
    }

    #[test]
    fn encode_decode_repeated_calls_are_stable() {
        let m = Msg::Spawn {
            id: "s1".into(),
            shell: "/bin/bash".into(),
            args: vec!["-l".into()],
            cwd: Some("/tmp".into()),
            cols: 80,
            rows: 24,
            env: vec![("A".into(), "B".into())],
        };
        let first = encode(&m);
        for _ in 0..100 {
            assert_eq!(encode(&m), first);
            let mut buf = first.clone();
            let msgs = decode_all(&mut buf).expect("decode");
            assert_eq!(msgs, vec![m.clone()]);
            assert!(buf.is_empty());
        }
    }

    #[test]
    fn decode_all_multiple_frames_with_partial_tail() {
        let a = Msg::Hello { version: 1 };
        let b = Msg::Kill { id: "s1".into() };
        let mut buf = encode(&a);
        buf.extend(encode(&b));
        let tail = encode(&Msg::List);
        buf.extend_from_slice(&tail[..3]);
        let msgs = decode_all(&mut buf).expect("decode");
        assert_eq!(msgs, vec![a, b]);
        assert_eq!(buf.len(), 3);
        assert_eq!(buf, tail[..3].to_vec());
    }

    #[test]
    fn decode_all_length_at_limit_with_payload() {
        // Build a K_ERROR frame whose payload is exactly MAX_PAYLOAD bytes.
        // JSON string of that size: {"text":"..."} with padding.
        let prefix = b"{\"text\":\"";
        let suffix = b"\"}";
        let pad_len = MAX_PAYLOAD - prefix.len() - suffix.len();
        let mut payload = Vec::with_capacity(MAX_PAYLOAD);
        payload.extend_from_slice(prefix);
        payload.extend(std::iter::repeat(b'a').take(pad_len));
        payload.extend_from_slice(suffix);
        assert_eq!(payload.len(), MAX_PAYLOAD);
        let mut buf = vec![K_ERROR];
        buf.extend_from_slice(&(MAX_PAYLOAD as u32).to_be_bytes());
        buf.extend_from_slice(&payload);
        let msgs = decode_all(&mut buf).expect("decode at limit");
        assert_eq!(msgs.len(), 1);
        match &msgs[0] {
            Msg::Error { text } => assert_eq!(text.len(), pad_len),
            other => panic!("unexpected message {:?}", other),
        }
        assert!(buf.is_empty());
    }

    #[test]
    fn decode_all_length_one_over_limit_with_payload() {
        let prefix = b"{\"text\":\"";
        let suffix = b"\"}";
        let pad_len = MAX_PAYLOAD + 1 - prefix.len() - suffix.len();
        let mut payload = Vec::with_capacity(MAX_PAYLOAD + 1);
        payload.extend_from_slice(prefix);
        payload.extend(std::iter::repeat(b'a').take(pad_len));
        payload.extend_from_slice(suffix);
        assert_eq!(payload.len(), MAX_PAYLOAD + 1);
        let mut buf = vec![K_ERROR];
        buf.extend_from_slice(&((MAX_PAYLOAD + 1) as u32).to_be_bytes());
        buf.extend_from_slice(&payload);
        assert!(decode_all(&mut buf).is_err());
        // The bad frame is not consumed.
        assert_eq!(buf.len(), 5 + MAX_PAYLOAD + 1);
    }

    #[test]
    fn table_expired_extreme_times_do_not_overflow() {
        let mut t = Table::new(4);
        let mut s = info("s1", 1);
        s.last_output_at = i64::MAX;
        assert!(t.add(s, 16).is_ok());
        // now is far below last_output_at: the difference saturates.
        assert!(t.expired(i64::MIN, 50).is_empty());

        let mut t2 = Table::new(4);
        let mut s2 = info("s2", 1);
        s2.last_output_at = i64::MIN;
        assert!(t2.add(s2, 16).is_ok());
        // now is far above last_output_at: the difference saturates to i64::MAX.
        assert_eq!(t2.expired(i64::MAX, 50), vec!["s2".to_string()]);
    }

    #[test]
    fn encode_output_splits_large_payload() {
        let id = "s1";
        let total = 2 * 1024 * 1024 + 3;
        let bytes: Vec<u8> = (0..total).map(|i| (i % 251) as u8).collect();
        let m = Msg::Output {
            id: id.into(),
            bytes: bytes.clone(),
        };
        let mut buf = encode(&m);
        let msgs = decode_all(&mut buf).expect("decode");
        assert!(msgs.len() > 1);
        let mut got = Vec::new();
        for msg in msgs {
            match msg {
                Msg::Output { id: gid, bytes: gb } => {
                    assert_eq!(gid, id);
                    got.extend_from_slice(&gb);
                }
                other => panic!("unexpected message {:?}", other),
            }
        }
        assert_eq!(got, bytes);
        assert!(buf.is_empty());
    }

    #[test]
    fn decode_json_list_non_object_is_rejected() {
        let cases: Vec<&[u8]> = vec![b"[]", b"null", b"\"x\"", b"5", b"true"];
        for payload in cases {
            let mut buf = vec![K_LIST];
            buf.extend_from_slice(&(payload.len() as u32).to_be_bytes());
            buf.extend_from_slice(payload);
            assert!(
                decode_all(&mut buf).is_err(),
                "K_LIST payload {:?} should be rejected",
                std::str::from_utf8(payload).unwrap_or("<non-utf8>")
            );
        }
    }

    #[test]
    fn decode_json_extra_fields_are_ignored() {
        let cases: Vec<(u8, &[u8])> = vec![
            (K_HELLO, b"{\"version\":1,\"extra\":true}"),
            (K_LIST, b"{\"extra\":1}"),
            (K_SPAWN, b"{\"id\":\"s1\",\"shell\":\"/bin/sh\",\"args\":[],\"cwd\":null,\"cols\":80,\"rows\":24,\"env\":[],\"extra\":1}"),
            (K_ATTACH, b"{\"id\":\"s1\",\"cols\":80,\"rows\":24,\"extra\":1}"),
            (K_DETACH, b"{\"id\":\"s1\",\"extra\":1}"),
            (K_RESIZE, b"{\"id\":\"s1\",\"cols\":80,\"rows\":24,\"extra\":1}"),
            (K_KILL, b"{\"id\":\"s1\",\"extra\":1}"),
            (K_WELCOME, b"{\"version\":1,\"pid\":2,\"extra\":1}"),
            (K_SESSIONS, b"{\"items\":[],\"extra\":1}"),
            (K_EXITED, b"{\"id\":\"s1\",\"status\":0,\"extra\":1}"),
            (K_ERROR, b"{\"text\":\"x\",\"extra\":1}"),
        ];
        for (kind, payload) in cases {
            let mut buf = vec![kind];
            buf.extend_from_slice(&(payload.len() as u32).to_be_bytes());
            buf.extend_from_slice(payload);
            let msgs = decode_all(&mut buf).expect("extra fields should be ignored");
            assert_eq!(msgs.len(), 1, "kind {} should decode one message", kind);
            assert!(buf.is_empty());
        }
    }

    #[test]
    fn decode_json_u32_max_accepted() {
        let payload = b"{\"version\":4294967295}";
        let mut buf = vec![K_HELLO];
        buf.extend_from_slice(&(payload.len() as u32).to_be_bytes());
        buf.extend_from_slice(payload);
        let msgs = decode_all(&mut buf).expect("u32::MAX version accepted");
        assert_eq!(msgs, vec![Msg::Hello { version: u32::MAX }]);

        let payload = b"{\"version\":1,\"pid\":4294967295}";
        let mut buf = vec![K_WELCOME];
        buf.extend_from_slice(&(payload.len() as u32).to_be_bytes());
        buf.extend_from_slice(payload);
        let msgs = decode_all(&mut buf).expect("u32::MAX pid accepted");
        assert_eq!(msgs, vec![Msg::Welcome { version: 1, pid: u32::MAX }]);

        let payload = b"{\"items\":[{\"id\":\"s1\",\"pid\":4294967295,\"cwd\":null,\"title\":\"t\",\"cols\":65535,\"rows\":65535,\"attached\":false,\"started_at\":0,\"last_output_at\":0,\"alive\":true}]}";
        let mut buf = vec![K_SESSIONS];
        buf.extend_from_slice(&(payload.len() as u32).to_be_bytes());
        buf.extend_from_slice(payload);
        let msgs = decode_all(&mut buf).expect("u32::MAX pid and u16::MAX dims accepted");
        match &msgs[0] {
            Msg::Sessions { items } => {
                assert_eq!(items[0].pid, u32::MAX);
                assert_eq!(items[0].cols, u16::MAX);
                assert_eq!(items[0].rows, u16::MAX);
            }
            other => panic!("unexpected message {:?}", other),
        }
    }

    #[test]
    fn socket_path_long_runtime_dir_falls_back() {
        let long = format!("/run/user/{}", "x".repeat(120));
        let p = socket_path(Some(&long), "/data", 1000);
        assert_eq!(p, "/tmp/vaanam-1000/keeper.sock");
    }

    #[test]
    fn decode_raw_empty_id_nonempty_bytes() {
        let m = Msg::Input {
            id: String::new(),
            bytes: b"abc".to_vec(),
        };
        assert_eq!(rt(&m), m);
        let m = Msg::Output {
            id: String::new(),
            bytes: vec![0u8, 255],
        };
        assert_eq!(rt(&m), m);
        let m = Msg::Replay {
            id: String::new(),
            bytes: b"\x1b[0m".to_vec(),
        };
        assert_eq!(rt(&m), m);
    }
}
