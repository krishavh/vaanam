use std::cell::RefCell;
use std::collections::HashMap;

use serde_json::{Map, Value};

const MAX_ENTRIES: usize = 64;
const MAX_OUTPUT: usize = 2 * 1024 * 1024;
const MAX_INPUT: usize = 256 * 1024;
const MAX_KEYS: usize = 1024;

const HEX: &[u8; 16] = b"0123456789abcdef";

/// Bytes that the relay had read but not shown yet, keys that the program did not take yet, and the exact-key modes.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Carry {
    pub output: Vec<u8>,
    pub input: Vec<u8>,
    pub keys: String,
}

impl Carry {
    pub fn is_empty(&self) -> bool {
        self.output.is_empty() && self.input.is_empty() && self.keys.is_empty()
    }
}

fn hex_encode(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len() * 2);
    for &b in bytes {
        let hi = HEX[(b >> 4) as usize] as char;
        let lo = HEX[(b & 0x0f) as usize] as char;
        out.push(hi);
        out.push(lo);
    }
    out
}

fn hex_nibble(b: u8) -> Option<u8> {
    match b {
        b'0'..=b'9' => Some(b - b'0'),
        b'a'..=b'f' => Some(b - b'a' + 10),
        _ => None,
    }
}

fn hex_decode(s: &str) -> Option<Vec<u8>> {
    let bytes = s.as_bytes();
    if bytes.len() % 2 != 0 {
        return None;
    }
    let mut out = Vec::with_capacity(bytes.len() / 2);
    for pair in bytes.chunks_exact(2) {
        let [a, b] = pair else {
            return None;
        };
        let hi = hex_nibble(*a)?;
        let lo = hex_nibble(*b)?;
        out.push((hi << 4) | lo);
    }
    Some(out)
}

/// `text` is a JSON object (the session text). Gives the same object with one more key, "carry":
/// `[{"pid":123,"output":"<hex>","input":"<hex>","keys":"1,5|0|1"}, ..]`. Empty carries are left out; none left = `text` unchanged.
/// Text that is no JSON object comes back unchanged.
pub fn add(text: &str, carries: &[(i32, Carry)]) -> String {
    let mut value: Value = match serde_json::from_str(text) {
        Ok(v) => v,
        Err(_) => return text.to_string(),
    };
    let obj = match value.as_object_mut() {
        Some(o) => o,
        None => return text.to_string(),
    };

    let mut list = Vec::new();
    for (pid, carry) in carries {
        if carry.is_empty() {
            continue;
        }
        let mut entry = Map::new();
        entry.insert("pid".to_string(), Value::from(*pid));
        entry.insert("output".to_string(), Value::String(hex_encode(&carry.output)));
        entry.insert("input".to_string(), Value::String(hex_encode(&carry.input)));
        entry.insert("keys".to_string(), Value::String(carry.keys.clone()));
        list.push(Value::Object(entry));
    }

    if list.is_empty() {
        return text.to_string();
    }

    obj.insert("carry".to_string(), Value::Array(list));
    match serde_json::to_string(&value) {
        Ok(s) => s,
        Err(_) => text.to_string(),
    }
}

/// The list out of such a text. No key, a wrong type, odd or wrong hex, pid <= 0: that entry (or everything) is left out, never a panic.
/// Limits: at most 64 entries; `output` at most 2 MB of bytes, `input` at most 256 KB, `keys` at most 256 letters; larger = that entry is left out.
pub fn read(text: &str) -> Vec<(i32, Carry)> {
    let value: Value = match serde_json::from_str(text) {
        Ok(v) => v,
        Err(_) => return Vec::new(),
    };
    let obj = match value.as_object() {
        Some(o) => o,
        None => return Vec::new(),
    };
    let arr = match obj.get("carry").and_then(|v| v.as_array()) {
        Some(a) => a,
        None => return Vec::new(),
    };

    let mut out = Vec::new();
    for item in arr {
        if out.len() >= MAX_ENTRIES {
            break;
        }
        let entry = match item.as_object() {
            Some(e) => e,
            None => continue,
        };

        let pid = match entry.get("pid").and_then(|v| v.as_i64()) {
            Some(p) if p > 0 && p <= i32::MAX as i64 => p as i32,
            _ => continue,
        };

        let output_hex = match entry.get("output").and_then(|v| v.as_str()) {
            Some(s) => s,
            None => continue,
        };
        if output_hex.len() % 2 != 0 || output_hex.len() / 2 > MAX_OUTPUT {
            continue;
        }
        let output = match hex_decode(output_hex) {
            Some(v) => v,
            None => continue,
        };

        let input_hex = match entry.get("input").and_then(|v| v.as_str()) {
            Some(s) => s,
            None => continue,
        };
        if input_hex.len() % 2 != 0 || input_hex.len() / 2 > MAX_INPUT {
            continue;
        }
        let input = match hex_decode(input_hex) {
            Some(v) => v,
            None => continue,
        };

        let keys = match entry.get("keys").and_then(|v| v.as_str()) {
            Some(s) => s,
            None => continue,
        };
        if keys.chars().count() > MAX_KEYS {
            continue;
        }

        out.push((
            pid,
            Carry {
                output,
                input,
                keys: keys.to_string(),
            },
        ));
    }
    out
}

thread_local! {
    static CARRIES: RefCell<HashMap<i32, Carry>> = RefCell::new(HashMap::new());
}

/// Main thread only (thread_local map by pid). `put` before the shells are taken, `take` when a pane adopts its shell; `clear` afterwards.
pub fn put(list: Vec<(i32, Carry)>) {
    CARRIES.with(|cell| {
        let mut map = cell.borrow_mut();
        for (pid, carry) in list {
            map.insert(pid, carry);
        }
    });
}

pub fn take(pid: i32) -> Carry {
    CARRIES.with(|cell| cell.borrow_mut().remove(&pid).unwrap_or_default())
}

pub fn clear() {
    CARRIES.with(|cell| cell.borrow_mut().clear());
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trip_all_bytes() {
        let output: Vec<u8> = (0..=255u8).collect();
        let input: Vec<u8> = (0..=255u8).rev().collect();
        let carry = Carry {
            output: output.clone(),
            input: input.clone(),
            keys: "1,5|0|1".to_string(),
        };
        let text = r#"{"session":"x"}"#;
        let added = add(text, &[(42, carry.clone())]);
        let got = read(&added);
        assert_eq!(got, vec![(42, carry)]);
    }

    #[test]
    fn empty_carries_left_out() {
        let text = r#"{"session":"x"}"#;
        let empty = Carry::default();
        assert_eq!(add(text, &[(1, empty.clone())]), text);
        assert_eq!(add(text, &[]), text);
    }

    #[test]
    fn non_object_unchanged() {
        let text = r#"[1,2,3]"#;
        let carry = Carry {
            output: vec![1],
            input: Vec::new(),
            keys: String::new(),
        };
        assert_eq!(add(text, &[(1, carry)]), text);
        assert_eq!(add("not json", &[]), "not json");
    }

    #[test]
    fn wrong_entries_skipped_good_kept() {
        let text = r#"{"carry":[
            {"pid":0,"output":"","input":"","keys":""},
            {"pid":1,"output":"0g","input":"","keys":""},
            {"pid":2,"output":"0","input":"","keys":""},
            {"pid":3,"output":"","input":"","keys":""},
            {"pid":4,"output":"ff","input":"00","keys":"a"}
        ]}"#;
        let got = read(text);
        assert_eq!(
            got,
            vec![
                (
                    3,
                    Carry {
                        output: Vec::new(),
                        input: Vec::new(),
                        keys: String::new(),
                    }
                ),
                (
                    4,
                    Carry {
                        output: vec![0xff],
                        input: vec![0x00],
                        keys: "a".to_string(),
                    }
                ),
            ]
        );
    }

    #[test]
    fn limits() {
        let big_output = "00".repeat(MAX_OUTPUT + 1);
        let big_input = "00".repeat(MAX_INPUT + 1);
        let big_keys = "a".repeat(MAX_KEYS + 1);
        let text = format!(
            r#"{{"carry":[
                {{"pid":1,"output":"{}","input":"","keys":""}},
                {{"pid":2,"output":"","input":"{}","keys":""}},
                {{"pid":3,"output":"","input":"","keys":"{}"}},
                {{"pid":4,"output":"00","input":"00","keys":"a"}}
            ]}}"#,
            big_output, big_input, big_keys
        );
        let got = read(&text);
        assert_eq!(
            got,
            vec![(
                4,
                Carry {
                    output: vec![0],
                    input: vec![0],
                    keys: "a".to_string(),
                }
            )]
        );
    }

    #[test]
    fn put_take_clear() {
        clear();
        let a = Carry {
            output: vec![1, 2],
            input: vec![3],
            keys: "k".to_string(),
        };
        let b = Carry {
            output: Vec::new(),
            input: vec![4],
            keys: String::new(),
        };
        put(vec![(10, a.clone()), (20, b.clone())]);
        assert_eq!(take(10), a);
        assert_eq!(take(10), Carry::default());
        assert_eq!(take(20), b);
        clear();
        assert_eq!(take(20), Carry::default());
    }
}
