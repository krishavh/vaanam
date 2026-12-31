use std::fs;
use std::path::Path;

use crate::config;
use crate::profiles::{self, Profile};
use crate::schemeimport;
use crate::schemes::{self, Scheme};

const MAX_FILE: u64 = 1_048_576;

fn clean_line(s: &str) -> String {
    s.chars().filter(|c| !c.is_control()).collect()
}

fn clean_file_name(path: &Path) -> String {
    let raw = path
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| "file".to_string());
    let cleaned = clean_line(&raw);
    if cleaned.is_empty() {
        "file".to_string()
    } else {
        cleaned
    }
}

fn read_file_limited(path: &Path) -> Result<String, String> {
    let meta = fs::metadata(path).map_err(|e| format!("cannot read: {}", e))?;
    if meta.len() > MAX_FILE {
        return Err("file is larger than 1 MiB".to_string());
    }
    let bytes = fs::read(path).map_err(|e| format!("cannot read: {}", e))?;
    if bytes.len() as u64 > MAX_FILE {
        return Err("file is larger than 1 MiB".to_string());
    }
    Ok(String::from_utf8_lossy(&bytes).into_owned())
}

fn existing_content(path: &Path) -> Option<String> {
    if !path.exists() {
        return None;
    }
    fs::read_to_string(path).ok()
}

fn candidate_scheme(s: &Scheme, id: &str, name: String) -> Scheme {
    Scheme {
        id: id.to_string(),
        name,
        source: s.source.clone(),
        fg: s.fg,
        bg: s.bg,
        cursor: s.cursor,
        palette: s.palette,
        ground: s.ground,
    }
}

pub fn list(own: &[Scheme]) -> String {
    let mut out = String::new();
    out.push_str(&format!(
        "{:<24} {:<5} {:>5} {:>5}  {} | {}\n",
        "id", "kind", "ground", "worst", "name", "source"
    ));
    for s in own.iter().chain(schemes::builtin().iter()) {
        let d = schemes::dress(s, None, 3.0);
        let kind = if s.light() { "light" } else { "dark" };
        let ground_pct = (d.ground * 100.0).round() as i32;
        out.push_str(&format!(
            "{:<24} {:<5} {:>4}% {:>5.1}  {} | {}\n",
            clean_line(&s.id),
            kind,
            ground_pct,
            d.worst,
            clean_line(&s.name),
            clean_line(&s.source)
        ));
    }
    out.push_str("Use: \"colours\": \"NAME\" in config.json, or Ctrl+Alt+, in the window.\n");
    out
}

pub fn import(files: &[String], dir: &Path) -> (String, i32) {
    if files.is_empty() {
        return ("Use: vaanam --import-colours FILE...\n".to_string(), 2);
    }
    if let Err(e) = fs::create_dir_all(dir) {
        return (
            format!(
                "cannot make folder {}: {}\n",
                clean_line(&dir.to_string_lossy()),
                e
            ),
            1,
        );
    }

    let mut out = String::new();
    let mut found_any = false;

    for file in files {
        let path = Path::new(file);
        let file_name = clean_file_name(path);
        let text = match read_file_limited(path) {
            Ok(t) => t,
            Err(e) => {
                out.push_str(&format!("{}: {}\n", file_name, e));
                continue;
            }
        };

        let found = schemeimport::parse(&text, &file_name);
        if found.is_empty() {
            out.push_str(&format!(
                "nothing found in {}: no scheme in this file\n",
                file_name
            ));
            continue;
        }
        found_any = true;

        for s in found {
            let base_id = schemes::slug(&s.id);
            let base_name = clean_line(&s.name);
            let mut n: u32 = 1;
            let mut chosen_id = base_id.clone();
            let mut chosen_name = base_name.clone();
            let mut already = false;

            loop {
                let id = if n == 1 {
                    base_id.clone()
                } else {
                    format!("{}-{}", base_id, n)
                };
                let name = if n == 1 {
                    base_name.clone()
                } else {
                    format!("{} {}", base_name, n)
                };
                let candidate = candidate_scheme(&s, &id, name.clone());
                let json = schemes::to_json(&candidate);
                let target = dir.join(format!("{}.json", id));

                match existing_content(&target) {
                    Some(existing) if existing == json => {
                        chosen_id = id;
                        chosen_name = name;
                        already = true;
                        break;
                    }
                    Some(_) => {
                        n = n.saturating_add(1);
                        if n == u32::MAX {
                            break;
                        }
                    }
                    None => {
                        if let Err(e) = config::write_private(&target, &json) {
                            out.push_str(&format!(
                                "cannot write {}: {}\n",
                                clean_line(&target.to_string_lossy()),
                                e
                            ));
                            chosen_id = id;
                            chosen_name = name;
                            break;
                        }
                        chosen_id = id;
                        chosen_name = name;
                        break;
                    }
                }
            }

            if already {
                out.push_str(&format!(
                    "read {} ({}) from {}: already there\n",
                    chosen_name, chosen_id, file_name
                ));
            } else {
                out.push_str(&format!(
                    "read {} ({}) from {}\n",
                    chosen_name, chosen_id, file_name
                ));
            }
        }
    }

    (out, if found_any { 0 } else { 1 })
}

pub fn profiles(all: &[Profile]) -> String {
    if all.is_empty() {
        return "No profiles yet. Add one in config.json:\n  \"profiles\": [{\"name\": \"Work\", \"folder\": \"~/work\"}]\n".to_string();
    }
    let mut out = String::new();
    for p in all {
        out.push_str(&format!(
            "{:<20} {}\n",
            clean_line(&p.name),
            clean_line(&profiles::summary(p))
        ));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;
    use std::sync::atomic::{AtomicU64, Ordering};

    static COUNTER: AtomicU64 = AtomicU64::new(0);

    fn temp_dir() -> PathBuf {
        let n = COUNTER.fetch_add(1, Ordering::SeqCst);
        let dir = std::env::temp_dir().join(format!(
            "vaanam-colourcli-test-{}-{}",
            std::process::id(),
            n
        ));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn sample_scheme(name: &str, fg: [u8; 3]) -> Scheme {
        Scheme {
            id: schemes::slug(name),
            name: name.to_string(),
            source: "test".to_string(),
            fg,
            bg: [0, 0, 0],
            cursor: None,
            palette: [[0, 0, 0]; 16],
            ground: None,
        }
    }

    #[test]
    fn list_has_usage_and_builtin() {
        let text = list(&[]);
        assert!(text.contains("Use: \"colours\": \"NAME\""));
        assert!(text.contains("gruvbox-dark"));
    }

    #[test]
    fn import_writes_and_avoids_overwrite() {
        let dir = temp_dir();
        let file = dir.join("one.json");
        let s = sample_scheme("Test Scheme", [200, 200, 200]);
        let json = schemes::to_json(&s);
        fs::write(&file, &json).unwrap();

        let (out, code) = import(&[file.to_string_lossy().into_owned()], &dir);
        assert_eq!(code, 0);
        assert!(out.contains("read Test Scheme (test-scheme)"));
        assert!(dir.join("test-scheme.json").exists());

        let (out2, code2) = import(&[file.to_string_lossy().into_owned()], &dir);
        assert_eq!(code2, 0);
        assert!(out2.contains("already there"));

        let s2 = sample_scheme("Test Scheme", [100, 100, 100]);
        let file2 = dir.join("two.json");
        fs::write(&file2, schemes::to_json(&s2)).unwrap();
        let (out3, code3) = import(&[file2.to_string_lossy().into_owned()], &dir);
        assert_eq!(code3, 0);
        assert!(out3.contains("test-scheme-2"));
        assert!(dir.join("test-scheme-2.json").exists());

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn import_no_args_and_nothing_found() {
        let (out, code) = import(&[], Path::new("."));
        assert_eq!(code, 2);
        assert!(out.contains("Use:"));

        let dir = temp_dir();
        let file = dir.join("empty.txt");
        fs::write(&file, "not a scheme").unwrap();
        let (out2, code2) = import(&[file.to_string_lossy().into_owned()], &dir);
        assert_eq!(code2, 1);
        assert!(out2.contains("nothing found"));
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn profiles_empty_and_nonempty() {
        let empty = profiles(&[]);
        assert!(empty.contains("profiles"));

        let p = Profile {
            name: "Work".to_string(),
            folder: Some("~/work".to_string()),
            env: vec![("SECRET".to_string(), "value".to_string())],
            ..Default::default()
        };
        let text = profiles(&[p]);
        assert!(text.contains("Work"));
        assert!(text.contains("~/work"));
        assert!(!text.contains("value"));
    }
}
