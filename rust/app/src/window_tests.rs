//! Unit tests of the window code in main.rs and its parts.

#[cfg(test)]
mod cli_tests {
    use crate::{run_decide_run, run_import};
    use std::fs;
    use std::path::PathBuf;

    fn tmp_dir(tag: &str) -> PathBuf {
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        let p = std::env::temp_dir().join(format!(
            "vaanam-cli-{}-{}-{}",
            tag,
            std::process::id(),
            nanos
        ));
        let _ = fs::create_dir_all(&p);
        p
    }

    #[test]
    fn import_into_empty_config() {
        let home = tmp_dir("home");
        let cfg = tmp_dir("cfg");
        let kitty_dir = home.join(".config/kitty");
        let _ = fs::create_dir_all(&kitty_dir);
        let _ = fs::write(
            kitty_dir.join("kitty.conf"),
            "font_family JetBrains Mono\nfont_size 13.0\n",
        );
        let (out, code) = run_import(&home, &cfg, false, false);
        assert_eq!(code, 0);
        assert!(out.contains("set font = JetBrains Mono"));
        let text = fs::read_to_string(cfg.join("config.json")).unwrap_or_default();
        assert!(text.contains("\"font\""));
        assert!(text.contains("JetBrains Mono"));
        let _ = fs::remove_dir_all(&home);
        let _ = fs::remove_dir_all(&cfg);
    }

    #[test]
    fn import_second_run_keeps() {
        let home = tmp_dir("home2");
        let cfg = tmp_dir("cfg2");
        let kitty_dir = home.join(".config/kitty");
        let _ = fs::create_dir_all(&kitty_dir);
        let _ = fs::write(
            kitty_dir.join("kitty.conf"),
            "font_family JetBrains Mono\nfont_size 13.0\n",
        );
        let _ = run_import(&home, &cfg, false, false);
        let (out, code) = run_import(&home, &cfg, false, false);
        assert_eq!(code, 0);
        assert!(out.contains("kept font"));
        let _ = fs::remove_dir_all(&home);
        let _ = fs::remove_dir_all(&cfg);
    }

    #[test]
    fn import_force_replaces_and_backs_up() {
        let home = tmp_dir("home3");
        let cfg = tmp_dir("cfg3");
        let kitty_dir = home.join(".config/kitty");
        let _ = fs::create_dir_all(&kitty_dir);
        let _ = fs::write(
            kitty_dir.join("kitty.conf"),
            "font_family JetBrains Mono\nfont_size 13.0\n",
        );
        let old = r#"{"font":"Old Font"}"#;
        let _ = fs::write(cfg.join("config.json"), old);
        {
            use std::os::unix::fs::PermissionsExt;
            let _ = fs::set_permissions(
                cfg.join("config.json"),
                fs::Permissions::from_mode(0o644),
            );
        }
        let (out, code) = run_import(&home, &cfg, false, false);
        assert_eq!(code, 0);
        assert!(out.contains("kept font"));
        let text = fs::read_to_string(cfg.join("config.json")).unwrap_or_default();
        assert!(text.contains("Old Font"));
        let (out, code) = run_import(&home, &cfg, false, true);
        assert_eq!(code, 0);
        assert!(out.contains("set font = JetBrains Mono"));
        let text = fs::read_to_string(cfg.join("config.json")).unwrap_or_default();
        assert!(text.contains("JetBrains Mono"));
        let bak = fs::read_to_string(cfg.join("config.json.bak")).unwrap_or_default();
        assert_eq!(bak, old);
        {
            use std::os::unix::fs::PermissionsExt;
            let cfg_mode = fs::metadata(cfg.join("config.json"))
                .unwrap()
                .permissions()
                .mode()
                & 0o777;
            let bak_mode = fs::metadata(cfg.join("config.json.bak"))
                .unwrap()
                .permissions()
                .mode()
                & 0o777;
            assert_eq!(cfg_mode, 0o600);
            assert_eq!(bak_mode, 0o600);
        }
        let _ = fs::remove_dir_all(&home);
        let _ = fs::remove_dir_all(&cfg);
    }

    #[test]
    fn import_existing_bak_gets_mode_600() {
        let home = tmp_dir("home4");
        let cfg = tmp_dir("cfg4");
        let kitty_dir = home.join(".config/kitty");
        let _ = fs::create_dir_all(&kitty_dir);
        let _ = fs::write(
            kitty_dir.join("kitty.conf"),
            "font_family JetBrains Mono\nfont_size 13.0\n",
        );
        let old = r#"{"font":"Old Font"}"#;
        let _ = fs::write(cfg.join("config.json"), old);
        let old_bak = r#"{"font":"Older Backup"}"#;
        let bak_path = cfg.join("config.json.bak");
        let _ = fs::write(&bak_path, old_bak);
        {
            use std::os::unix::fs::PermissionsExt;
            let _ = fs::set_permissions(&bak_path, fs::Permissions::from_mode(0o644));
        }
        let (out, code) = run_import(&home, &cfg, false, true);
        assert_eq!(code, 0);
        assert!(out.contains("set font = JetBrains Mono"));
        let bak = fs::read_to_string(&bak_path).unwrap_or_default();
        assert_eq!(bak, old_bak);
        {
            use std::os::unix::fs::PermissionsExt;
            let bak_mode = fs::metadata(&bak_path)
                .unwrap()
                .permissions()
                .mode()
                & 0o777;
            assert_eq!(bak_mode, 0o600);
        }
        let _ = fs::remove_dir_all(&home);
        let _ = fs::remove_dir_all(&cfg);
    }

    #[test]
    fn decide_run_confirm_and_allow() {
        let (out, code) = run_decide_run("rm -rf /", "/home/u", "/home/u");
        assert_eq!(code, 3);
        assert!(out.starts_with("confirm rm-root"));
        let (out, code) = run_decide_run("ls", "/home/u", "/home/u");
        assert_eq!(code, 0);
        assert_eq!(out.trim(), "allow");
    }

    #[test]
    fn import_keys_into_empty_config() {
        let home = tmp_dir("homek");
        let cfg = tmp_dir("cfgk");
        let kitty_dir = home.join(".config/kitty");
        let _ = fs::create_dir_all(&kitty_dir);
        let _ = fs::write(
            kitty_dir.join("kitty.conf"),
            "font_family JetBrains Mono\nfont_size 13.0\nmap ctrl+alt+t new_tab\nmap f9 launch vim\n",
        );
        let (out, code) = run_import(&home, &cfg, false, false);
        assert_eq!(code, 0);
        assert!(out.contains("set keys = "), "{}", out);
        assert!(out.contains("left out: f9 launch"), "{}", out);
        let text = fs::read_to_string(cfg.join("config.json")).unwrap_or_default();
        assert!(text.contains("\"new-tab\": \"Ctrl+Alt+T\""), "{}", text);
        let c = crate::config::load_from(&cfg);
        let keys = crate::userkeys::resolve(
            &crate::keymap::rows(false),
            &c.keys,
            &c.key_set,
            &c.key_prefix,
            false,
        );
        assert!(
            keys.problems.iter().all(|p| !p.wrong),
            "{:?}",
            keys.problems
        );
        let (out, code) = run_import(&home, &cfg, false, false);
        assert_eq!(code, 0);
        assert!(out.contains("kept keys"), "{}", out);
        let _ = fs::remove_dir_all(&home);
        let _ = fs::remove_dir_all(&cfg);
    }

    #[test]
    fn import_kept_only_makes_files_private() {
        use std::os::unix::fs::PermissionsExt;
        let home = tmp_dir("home5");
        let cfg = tmp_dir("cfg5");
        let kitty_dir = home.join(".config/kitty");
        let _ = fs::create_dir_all(&kitty_dir);
        let _ = fs::write(
            kitty_dir.join("kitty.conf"),
            "font_family JetBrains Mono\nfont_size 13.0\n",
        );
        let (_, code) = run_import(&home, &cfg, false, false);
        assert_eq!(code, 0);
        let cfg_path = cfg.join("config.json");
        let bak_path = cfg.join("config.json.bak");
        let cfg_text = fs::read_to_string(&cfg_path).unwrap_or_default();
        let bak_text = r#"{"font":"Older Backup"}"#;
        let _ = fs::write(&bak_path, bak_text);
        let _ = fs::set_permissions(&cfg_path, fs::Permissions::from_mode(0o644));
        let _ = fs::set_permissions(&bak_path, fs::Permissions::from_mode(0o644));
        let (out, code) = run_import(&home, &cfg, false, false);
        assert_eq!(code, 0);
        assert!(out.contains("kept font"));
        assert_eq!(fs::read_to_string(&cfg_path).unwrap_or_default(), cfg_text);
        assert_eq!(fs::read_to_string(&bak_path).unwrap_or_default(), bak_text);
        let cfg_mode = fs::metadata(&cfg_path).unwrap().permissions().mode() & 0o777;
        let bak_mode = fs::metadata(&bak_path).unwrap().permissions().mode() & 0o777;
        assert_eq!(cfg_mode, 0o600);
        assert_eq!(bak_mode, 0o600);
        let _ = fs::remove_dir_all(&home);
        let _ = fs::remove_dir_all(&cfg);
    }
}

#[cfg(test)]
mod session_tests {
    use crate::new_window_args;

    #[test]
    fn new_window_args_with_cwd() {
        assert_eq!(
            new_window_args(Some("/tmp")),
            vec!["--cwd".to_string(), "/tmp".to_string()]
        );
    }

    #[test]
    fn new_window_args_none() {
        assert!(new_window_args(None).is_empty());
        assert!(new_window_args(Some("")).is_empty());
    }

    #[test]
    fn config_text_ok_accepts_object() {
        assert!(crate::config_text_ok(r#"{"theme":"sky"}"#));
        assert!(crate::config_text_ok("{}"));
    }

    #[test]
    fn config_text_ok_rejects_bad() {
        assert!(!crate::config_text_ok("{not json"));
        assert!(!crate::config_text_ok(""));
        assert!(!crate::config_text_ok("[1,2]"));
        assert!(!crate::config_text_ok("123"));
    }

    #[test]
    fn config_diff_none() {
        let a = crate::config::Config::default();
        let b = crate::config::Config::default();
        assert!(crate::config_diff(&a, &b).is_empty());
    }

    #[test]
    fn config_diff_one_key() {
        let a = crate::config::Config::default();
        let mut b = crate::config::Config::default();
        b.theme = "ember".to_string();
        assert_eq!(crate::config_diff(&a, &b), vec!["theme"]);
    }

    #[test]
    fn config_diff_several_keys() {
        let a = crate::config::Config::default();
        let mut b = crate::config::Config::default();
        b.theme = "ember".to_string();
        b.fps = 60;
        b.font = "Mono".to_string();
        let mut got = crate::config_diff(&a, &b);
        got.sort();
        assert_eq!(got, vec!["font", "fps", "theme"]);
    }

    #[test]
    fn config_diff_reports_each_new_field() {
        let a = crate::config::Config::default();
        let mut b = a.clone();
        b.tab_keeps_profile = !b.tab_keeps_profile;
        assert_eq!(crate::config_diff(&a, &b), vec!["tab_keeps_profile"]);
        let mut b = a.clone();
        b.session_log = !b.session_log;
        assert_eq!(crate::config_diff(&a, &b), vec!["session_log"]);
        let mut b = a.clone();
        b.session_log_mb = b.session_log_mb.wrapping_add(1);
        assert_eq!(crate::config_diff(&a, &b), vec!["session_log_mb"]);
        let mut b = a.clone();
        b.session_log_days = b.session_log_days.wrapping_add(1);
        assert_eq!(crate::config_diff(&a, &b), vec!["session_log_days"]);
        let mut b = a.clone();
        b.scrollback_command = format!("{}x", b.scrollback_command);
        assert_eq!(crate::config_diff(&a, &b), vec!["scrollback_command"]);
        let mut b = a.clone();
        b.keep_shells = !b.keep_shells;
        assert_eq!(crate::config_diff(&a, &b), vec!["keep_shells"]);
        let mut b = a.clone();
        b.voice.speak = !b.voice.speak;
        assert_eq!(crate::config_diff(&a, &b), vec!["voice"]);
    }

    #[test]
    fn level_bars_range() {
        assert_eq!(crate::level_bars(0.0), "");
        assert_eq!(crate::level_bars(1.0).chars().count(), 8);
        assert_eq!(crate::level_bars(0.5).chars().count(), 4);
        assert_eq!(crate::level_bars(-1.0), "");
        assert_eq!(crate::level_bars(2.0).chars().count(), 8);
        assert_eq!(crate::level_bars(f32::NAN), "");
    }

    #[test]
    fn session_text_without_saved_at_ignores_timestamp() {
        let a = r#"{"version":2,"saved_at":100,"tabs":[]}"#;
        let b = r#"{"version":2,"saved_at":999,"tabs":[]}"#;
        assert_eq!(
            crate::session_text_without_saved_at(a),
            crate::session_text_without_saved_at(b)
        );
    }

    #[test]
    fn session_text_without_saved_at_detects_change() {
        let a = r#"{"version":2,"saved_at":100,"tabs":[]}"#;
        let b = r#"{"version":2,"saved_at":100,"tabs":[1]}"#;
        assert_ne!(
            crate::session_text_without_saved_at(a),
            crate::session_text_without_saved_at(b)
        );
    }

    #[test]
    fn session_text_without_saved_at_bad_json() {
        assert_eq!(
            crate::session_text_without_saved_at("not json"),
            "not json"
        );
    }

    #[test]
    fn pane_cwds_depth_first() {
        use crate::session::Layout;
        let l = Layout::Split {
            vertical_divider: true,
            ratio: 0.5,
            first: Box::new(Layout::Pane {
                cwd: Some("/a".into()),
                title: None,
                scrollback: None,
            }),
            second: Box::new(Layout::Split {
                vertical_divider: false,
                ratio: 0.3,
                first: Box::new(Layout::Pane {
                    cwd: Some("/b".into()),
                    title: None,
                    scrollback: None,
                }),
                second: Box::new(Layout::Pane {
                    cwd: None,
                    title: None,
                    scrollback: None,
                }),
            }),
        };
        let cwds = crate::pane_cwds_from_layout(&l);
        assert_eq!(
            cwds,
            vec![Some("/a".to_string()), Some("/b".to_string()), None]
        );
    }

    #[test]
    fn pane_texts_depth_first() {
        use crate::session::Layout;
        let l = Layout::Split {
            vertical_divider: true,
            ratio: 0.5,
            first: Box::new(Layout::Pane {
                cwd: None,
                title: None,
                scrollback: Some("one".into()),
            }),
            second: Box::new(Layout::Pane {
                cwd: None,
                title: None,
                scrollback: Some("two".into()),
            }),
        };
        let texts = crate::pane_texts_from_layout(&l);
        assert_eq!(
            texts,
            vec![Some("one".to_string()), Some("two".to_string())]
        );
    }

    #[test]
    fn fill_pane_scrollback_pairs_in_order() {
        use crate::session::Layout;
        let mut l = Layout::Split {
            vertical_divider: true,
            ratio: 0.5,
            first: Box::new(Layout::Pane {
                cwd: None,
                title: None,
                scrollback: None,
            }),
            second: Box::new(Layout::Pane {
                cwd: None,
                title: None,
                scrollback: None,
            }),
        };
        let texts = vec![Some("a".to_string()), Some("b".to_string())];
        let mut idx = 0usize;
        crate::fill_pane_scrollback(&mut l, &texts, &mut idx);
        assert_eq!(idx, 2);
        match &l {
            Layout::Split { first, second, .. } => {
                match first.as_ref() {
                    Layout::Pane { scrollback, .. } => {
                        assert_eq!(scrollback.as_deref(), Some("a"))
                    }
                    _ => panic!("expected pane"),
                }
                match second.as_ref() {
                    Layout::Pane { scrollback, .. } => {
                        assert_eq!(scrollback.as_deref(), Some("b"))
                    }
                    _ => panic!("expected pane"),
                }
            }
            _ => panic!("expected split"),
        }
    }

    #[test]
    fn spoken_plan_variants() {
        use crate::SpokenPlan;
        use crate::intents::Intent;
        assert_eq!(
            crate::spoken_plan(&Intent::None, false),
            SpokenPlan::Nothing
        );
        assert_eq!(
            crate::spoken_plan(&Intent::Action("split-right".into()), true),
            SpokenPlan::RunAction("split-right".into())
        );
        assert_eq!(
            crate::spoken_plan(&Intent::Action("nope".into()), false),
            SpokenPlan::Fallback("nope".into())
        );
        assert_eq!(
            crate::spoken_plan(&Intent::Theme("ember".into()), false),
            SpokenPlan::SetTheme("ember".into())
        );
        assert_eq!(
            crate::spoken_plan(&Intent::Theme("next".into()), false),
            SpokenPlan::NextTheme
        );
        assert_eq!(
            crate::spoken_plan(&Intent::Ssh("nas".into()), false),
            SpokenPlan::OpenSsh("nas".into())
        );
        assert_eq!(
            crate::spoken_plan(&Intent::Ping("nas".into()), false),
            SpokenPlan::TypeLine("ping -c 4 nas".into())
        );
        assert_eq!(
            crate::spoken_plan(&Intent::Ping("all".into()), false),
            SpokenPlan::Fallback("ping all".into())
        );
        assert_eq!(
            crate::spoken_plan(&Intent::Ping("bad host!".into()), false),
            SpokenPlan::Fallback("bad host!".into())
        );
        assert_eq!(
            crate::spoken_plan(
                &Intent::Focus { cmd: "start".into(), minutes: Some(25), text: None },
                false
            ),
            SpokenPlan::Focus { cmd: "start".into(), minutes: Some(25), text: None }
        );
        assert_eq!(
            crate::spoken_plan(
                &Intent::Focus { cmd: "bogus".into(), minutes: None, text: None },
                false
            ),
            SpokenPlan::Fallback("bogus".into())
        );
        assert_eq!(
            crate::spoken_plan(&Intent::Unknown("hello".into()), false),
            SpokenPlan::Fallback("hello".into())
        );
    }
}

#[test]
fn a_script_has_its_own_name_in_the_close_question() {
    assert_eq!(crate::script_name("./deploy.sh now").as_deref(), Some("deploy.sh"));
    assert_eq!(crate::script_name("bash -i tools/run.sh").as_deref(), Some("run.sh"));
    assert_eq!(crate::script_name("").as_deref(), Some("a script"));
    assert_eq!(crate::script_name("bash"), None);
    assert_eq!(crate::script_name("/bin/zsh -l"), None);
    assert_eq!(crate::script_name("sudo -i"), None);
}

#[test]
fn one_window_owns_the_session_file() {
    let d = std::env::temp_dir().join(format!("vaanam-lock-{}", std::process::id()));
    let p = d.join("session.json");
    let (first, other) = crate::sessionglue::lock_session(&p);
    assert!(first.is_some() && !other);
    let (second, other) = crate::sessionglue::lock_session(&p);
    assert!(second.is_none() && other, "a second window starts fresh");
    drop(first);
    let (third, other) = crate::sessionglue::lock_session(&p);
    assert!(third.is_some() && !other, "free after the first window closed");
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn the_import_leaves_a_file_with_a_mistake_alone() {
    let d = std::env::temp_dir().join(format!("vaanam-imp-{}", std::process::id()));
    let cfg = d.join(".config/vaanam");
    std::fs::create_dir_all(d.join(".config/kitty")).unwrap();
    std::fs::create_dir_all(&cfg).unwrap();
    std::fs::write(d.join(".config/kitty/kitty.conf"), "font_family TestMono\nfont_size 13\n").unwrap();
    let broken = "{\"theme\": \"kolam\",}";
    std::fs::write(cfg.join("config.json"), broken).unwrap();
    let (out, code) = crate::cli::run_import(&d, &cfg, false, false);
    assert_eq!(std::fs::read_to_string(cfg.join("config.json")).unwrap(), broken);
    assert!(code == 1 && out.contains("nothing changed"), "{} {}", code, out);
    let _ = std::fs::remove_dir_all(&d);
}
