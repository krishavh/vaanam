//! Command line doors without a window: --discover, --import-terminals, --decide.
//! Part of the window: works on the `State` of main.rs.

use super::*;

pub(crate) fn run_discover(home: &std::path::Path, mac: bool) -> (String, i32) {
    let found = importer::discover(home, mac);
    let merged = importer::merge(&found);
    (importer::report(&found, &merged), 0)
}

pub(crate) fn import_source_for(found: &[importer::Found], key: &str) -> String {
    for f in found {
        let has = match key {
            "font" => f.font.is_some(),
            "font_scale" => f.font_size.is_some(),
            "scrollback" => f.scrollback.is_some(),
            "cursor_shape" => f.cursor_shape.is_some(),
            "cursor_blink" => f.cursor_blink.is_some(),
            "shell" => f.shell.is_some(),
            "opacity" => f.opacity.is_some(),
            "keys" => f.keys.is_some(),
            "key_prefix" => f.key_prefix.is_some(),
            _ => false,
        };
        if has {
            return f.source.clone();
        }
    }
    "unknown".to_string()
}

pub(crate) fn value_display(v: &serde_json::Value) -> String {
    match v {
        serde_json::Value::String(s) => s.clone(),
        other => other.to_string(),
    }
}

pub(crate) fn make_private(path: &std::path::Path) {
    use std::os::unix::fs::PermissionsExt;
    let meta = match std::fs::metadata(path) {
        Ok(m) => m,
        Err(_) => return,
    };
    if meta.permissions().mode() & 0o777 == 0o600 {
        return;
    }
    if let Err(e) = std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o600)) {
        eprintln!("vaanam-rs: chmod {}: {}", path.display(), e);
    }
}

pub(crate) fn run_import(
    home: &std::path::Path,
    cfg_dir: &std::path::Path,
    mac: bool,
    force: bool,
) -> (String, i32) {
    let found = importer::discover(home, mac);
    let merged = importer::merge(&found);
    let mut patch = importer::to_config_patch(&merged);
    if let (true, Some(keys)) = (omarchy::here(), patch.as_object_mut()) {
        // There these follow the desktop (omarchy::defaults); a value in the config would stop that.
        keys.retain(|k, _| !matches!(k.as_str(), "font" | "font_scale" | "cursor_shape" | "cursor_blink"));
    }
    let empty = patch
        .as_object()
        .map(|m| m.is_empty())
        .unwrap_or(true);
    if empty {
        return ("nothing found\n".to_string(), 0);
    }
    let path = cfg_dir.join("config.json");
    // A small mistake in the file must not cost the person all settings.
    if let Err(e) = config::read_json_or_empty(&path) {
        return (format!("nothing changed: {}\n", e), 1);
    }
    let old_exists = path.is_file();
    let old_text = std::fs::read_to_string(&path).unwrap_or_default();
    let (new_text, applied, kept) = importer::apply_patch(&old_text, &patch, force);
    let mut out = String::new();
    for key in &applied {
        let src = import_source_for(&found, key);
        if key == "keys" {
            out.push_str(&format!(
                "set keys = {} (from {})\n",
                merged.keys_note, src
            ));
            if let Some(f) = found
                .iter()
                .find(|f| !f.installed_only && f.keys.is_some())
            {
                for line in f.keys_skipped.iter().take(10) {
                    out.push_str(&format!("  left out: {}\n", line));
                }
            }
            continue;
        }
        let val = patch
            .get(key)
            .map(value_display)
            .unwrap_or_default();
        out.push_str(&format!("set {} = {} (from {})\n", key, val, src));
    }
    for key in &kept {
        out.push_str(&format!("kept {} (your own setting)\n", key));
    }
    if applied.is_empty() {
        make_private(&path);
        make_private(&cfg_dir.join("config.json.bak"));
        return (out, 0);
    }
    if old_exists {
        let bak = cfg_dir.join("config.json.bak");
        if bak.exists() {
            make_private(&bak);
        } else {
            match std::fs::read_to_string(&path) {
                Ok(text) => {
                    if let Err(e) = config::write_private(&bak, &text) {
                        eprintln!("vaanam-rs: backup config: {}", e);
                        return (String::new(), 1);
                    }
                }
                Err(e) => {
                    eprintln!("vaanam-rs: read config for backup: {}", e);
                    return (String::new(), 1);
                }
            }
        }
    }
    if let Err(e) = std::fs::create_dir_all(cfg_dir) {
        eprintln!("vaanam-rs: create config dir: {}", e);
        return (String::new(), 1);
    }
    let payload = format!("{}\n", new_text);
    if let Err(e) = config::write_private(&path, &payload) {
        eprintln!("vaanam-rs: write config: {}", e);
        return (String::new(), 1);
    }
    (out, 0)
}

pub(crate) fn run_decide(json: &str) -> (String, i32) {
    (format!("{}\n", decide::decide_json(json)), 0)
}

pub(crate) fn run_decide_run(line: &str, cwd: &str, home: &str) -> (String, i32) {
    let d = decide::decide_run(line, cwd, home, false);
    match d.verdict {
        decide::Verdict::Allow => ("allow\n".to_string(), 0),
        _ => (format!("confirm {}: {}\n", d.rule, d.reason), 3),
    }
}

pub(crate) fn read_stdin_limited(max: usize) -> Result<String, String> {
    use std::io::Read;
    let mut buf = Vec::new();
    let stdin = std::io::stdin();
    let mut handle = stdin.lock();
    let mut chunk = [0u8; 8192];
    loop {
        match handle.read(&mut chunk) {
            Ok(0) => break,
            Ok(n) => {
                if buf.len() + n > max {
                    return Err("stdin too large".to_string());
                }
                buf.extend_from_slice(&chunk[..n]);
            }
            Err(e) => return Err(format!("stdin: {}", e)),
        }
    }
    String::from_utf8(buf).map_err(|e| format!("stdin: {}", e))
}
