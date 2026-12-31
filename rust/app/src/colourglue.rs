//! The window side of text colours, profiles and rules.
//! Part of the window: works on the `State` of main.rs.

use super::*;
use crate::pickview::PickView;
use crate::profiles::Profile;
use crate::schemes::Scheme;
use std::path::{Path, PathBuf};

#[derive(Clone, Copy, PartialEq, Eq)]
enum Mode {
    Closed,
    Colours,
    Profiles,
}

struct ViewState {
    view: Option<Rc<PickView>>,
    mode: Mode,
    pending: Option<Rc<Profile>>,
    sky_before: Option<(String, String)>,
    home_schemes: Vec<Scheme>,
    desk_started: bool,
}

thread_local! {
    static VIEW: RefCell<ViewState> = RefCell::new(ViewState {
        view: None,
        mode: Mode::Closed,
        pending: None,
        sky_before: None,
        home_schemes: Vec::new(),
        desk_started: false,
    });
}

fn schemes_dir() -> PathBuf {
    config_dir_path().join("schemes")
}

fn same_colours(a: &Scheme, b: &Scheme) -> bool {
    a.fg == b.fg && a.bg == b.bg && a.cursor == b.cursor && a.palette == b.palette && a.ground == b.ground
}

/// Every regular file in `dir`, sorted by name, at most 200 files and 1 MiB each.
pub(crate) fn load_schemes(dir: &Path) -> Vec<Scheme> {
    let Ok(read) = std::fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut files: Vec<(String, PathBuf)> = Vec::new();
    for entry in read.flatten() {
        let path = entry.path();
        let Ok(meta) = std::fs::metadata(&path) else {
            continue;
        };
        if !meta.is_file() {
            continue;
        }
        let name = entry.file_name().to_string_lossy().into_owned();
        files.push((name, path));
    }
    files.sort_by(|a, b| a.0.cmp(&b.0));
    files.truncate(200);
    let mut out = Vec::new();
    for (name, path) in files {
        let Ok(meta) = std::fs::metadata(&path) else {
            continue;
        };
        if meta.len() > 1_048_576 {
            continue;
        }
        let Ok(bytes) = std::fs::read(&path) else {
            continue;
        };
        let text = String::from_utf8_lossy(&bytes);
        out.extend(schemeimport::parse(&text, &name));
    }
    out
}

/// Save one scheme as `dir/<id>.json`.
pub(crate) fn save_scheme(dir: &Path, s: &Scheme) -> Result<PathBuf, String> {
    std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    let path = dir.join(format!("{}.json", s.id));
    let text = schemes::to_json(s);
    config::write_private(&path, &text).map_err(|e| e.to_string())?;
    Ok(path)
}

fn view() -> Option<Rc<PickView>> {
    VIEW.with_borrow(|s| s.view.clone())
}

fn set_mode(mode: Mode) {
    VIEW.with_borrow_mut(|s| s.mode = mode);
}

fn start_deskmode(state: &Rc<RefCell<State>>) {
    let already = VIEW.with_borrow(|s| s.desk_started);
    if already {
        return;
    }
    VIEW.with_borrow_mut(|s| s.desk_started = true);
    let st = state.clone();
    deskmode::start(move |light| {
        crate::crash::guard("desk mode", || {
            let changed = textlook::set_desktop_light(light);
            if changed || crate::calm::contrast() {
                repaint_all(&st);
            }
        });
    });
}

/// Start the colour and profile side of the window.
pub(crate) fn start(state: &Rc<RefCell<State>>, overlay: &gtk4::Overlay) {
    let own = load_schemes(&schemes_dir());
    textlook::set_own_schemes(own);

    let v = PickView::new();
    overlay.add_overlay(v.widget());

    let st = state.clone();
    v.connect_move(move |row| {
        crate::crash::guard("colour move", || {
            let mode = VIEW.with_borrow(|s| s.mode);
            if mode != Mode::Colours {
                return;
            }
            let id = row.id.as_str();
            let preview = Some(id);
            let theme = st.borrow().theme;
            for t in all_terms(&st) {
                t.dress().set_preview(preview);
                t.apply_theme(theme);
            }
        });
    });

    let st = state.clone();
    v.connect_take(move |row| {
        crate::crash::guard("colour take", || {
            let mode = VIEW.with_borrow(|s| s.mode);
            set_mode(Mode::Closed);
            match mode {
                Mode::Colours => take_colour(&st, &row.id),
                Mode::Profiles => {
                    open_profile(&st, &row.id);
                    focus_focus_terminal(&st);
                }
                Mode::Closed => {}
            }
        });
    });

    let st = state.clone();
    v.connect_cancel(move || {
        crate::crash::guard("colour cancel", || {
            let mode = VIEW.with_borrow(|s| s.mode);
            set_mode(Mode::Closed);
            if mode == Mode::Colours {
                let theme = st.borrow().theme;
                for t in all_terms(&st) {
                    t.dress().set_preview(None);
                    t.apply_theme(theme);
                }
            }
            focus_focus_terminal(&st);
        });
    });

    VIEW.with_borrow_mut(|s| s.view = Some(v));
    let accent = state.borrow().theme.accent;
    set_accent(accent);

    let stack = state.borrow().stack.clone();
    let st = state.clone();
    stack.connect_visible_child_notify(move |_| {
        crate::crash::guard("sky sync", || {
            let st = st.clone();
            crate::timers::idle_add_local_once(move || sync_sky(&st));
        });
    });

    {
        let root = state.borrow().window.clone();
        root.connect_is_active_notify(move |root| {
            crate::crash::guard("desk active", || {
                if root.is_active() && crate::os::is_mac() {
                    deskmode::check();
                }
            });
        });
    }

    if !state.borrow().cfg.text.colours_light.is_empty() || crate::calm::contrast() {
        start_deskmode(state);
    }
}

/// Repaint every terminal with the current theme.
pub(crate) fn repaint_all(state: &Rc<RefCell<State>>) {
    let theme = state.borrow().theme;
    for t in all_terms(state) {
        t.apply_theme(theme);
    }
    if let Some(v) = view() {
        v.set_accent(theme.accent);
    }
}

/// Give the accent to the picker.
pub(crate) fn set_accent(hex: &str) {
    if let Some(v) = view() {
        v.set_accent(hex);
    }
}

pub(crate) fn is_open() -> bool {
    match view() {
        Some(v) => v.is_open(),
        None => false,
    }
}

/// The picker widget while it is open.
pub(crate) fn picker() -> Option<gtk4::Widget> {
    let v = view()?;
    if v.is_open() {
        Some(v.widget().clone().upcast())
    } else {
        None
    }
}

/// Send a key name to the picker, as the script step `pick:key:` does.
pub(crate) fn picker_key(name: &str) {
    if let Some(v) = view() {
        v.key(name);
    }
}

/// The profile name and colours of a pane, for the session.
pub(crate) fn look_of(term: &Term) -> session::PaneLook {
    match term.dress().profile() {
        Some(p) => session::PaneLook {
            profile: Some(p.name.clone()),
            colours: p.colours.clone(),
        },
        None => session::PaneLook::default(),
    }
}

/// The next pane that is made gets the same profile object as `old`.
pub(crate) fn next_like(old: &Rc<Term>) {
    let p = old.dress().profile();
    VIEW.with_borrow_mut(|s| s.pending = p);
}

fn is_known_scheme(id: &str) -> bool {
    schemes::find(id, &textlook::own_schemes()).is_some()
        || schemes::builtin().iter().any(|s| s.id == id)
}

/// The next pane that is made gets the profile of `look`, or a profile with its colours.
pub(crate) fn next_look(state: &Rc<RefCell<State>>, look: Option<&session::PaneLook>) {
    let Some(look) = look else {
        VIEW.with_borrow_mut(|s| s.pending = None);
        return;
    };
    let profiles = state.borrow().cfg.profiles.clone();
    let found = look
        .profile
        .as_deref()
        .and_then(|name| profiles::find(&profiles, name))
        .cloned();
    let pending = match found {
        Some(p) => Some(Rc::new(p)),
        None => {
            let name = look.profile.as_deref();
            let colours = look.colours.as_deref();
            match (name, colours) {
                (Some(name), Some(c)) if is_known_scheme(c) => Some(Rc::new(Profile {
                    name: name.to_string(),
                    colours: Some(c.to_string()),
                    ..Profile::default()
                })),
                _ => None,
            }
        }
    };
    VIEW.with_borrow_mut(|s| s.pending = pending);
}

/// Called for every new terminal before its program starts.
pub(crate) fn dress(state: &Rc<RefCell<State>>, term: &Rc<Term>, exec: Option<&str>) {
    let pending = VIEW.with_borrow_mut(|s| s.pending.take());
    if let Some(p) = pending {
        term.dress().set_profile(Some(p));
        let cfg = state.borrow().cfg.clone();
        term.refresh_font(&cfg);
    }
    let hosts = exec.map(profiles::ssh_hosts).unwrap_or_default();
    check_rule(state, term, &hosts, None);
    let theme = state.borrow().theme;
    term.apply_theme(theme);
}

fn check_folder_rule(state: &Rc<RefCell<State>>, term: &Rc<Term>) {
    match term.place().far() {
        Some(far) => {
            let mut hosts = Vec::new();
            if let Some(hop) = &far.hop {
                hosts.push(hop.clone());
            }
            hosts.push(far.host.clone());
            check_hosts(state, term, &hosts);
        }
        None => {
            let folder = term.cwd();
            check_rule(state, term, &[], folder.as_deref());
        }
    }
}

/// Wire the shell events of one terminal to the colour rules.
pub(crate) fn wire(state: &Rc<RefCell<State>>, term: &Rc<Term>) {
    let st = state.clone();
    let weak = Rc::downgrade(term);
    term.connect_shell(move |ev| {
        crate::crash::guard("shell colour", || {
            let Some(t) = weak.upgrade() else {
                return;
            };
            match ev {
                ShellEv::Start(rec) => {
                    let hosts = profiles::ssh_hosts(&rec.line);
                    if rec.far.is_some() {
                        if !hosts.is_empty() {
                            let mut all = hosts.clone();
                            if let Some(far) = t.place().far() {
                                if let Some(hop) = &far.hop {
                                    all.push(hop.clone());
                                }
                                all.push(far.host.clone());
                            }
                            check_hosts(&st, &t, &all);
                        }
                        return;
                    }
                    if !hosts.is_empty() {
                        check_rule(&st, &t, &hosts, None);
                        return;
                    }
                    let n = rec.n;
                    let weak = Rc::downgrade(&t);
                    let st2 = st.clone();
                    crate::timers::timeout_add_local_once(Duration::from_millis(500), move || {
                        crate::crash::guard("ssh colour", || {
                            let Some(t) = weak.upgrade() else {
                                return;
                            };
                            let same = {
                                let log = t.log();
                                log.running().map(|r| r.n) == Some(n)
                            };
                            if !same {
                                return;
                            }
                            let Some(pid) = os::foreground_pid(t.pid()) else {
                                return;
                            };
                            if pid == t.pid() {
                                return;
                            }
                            let Some(line) = read_cmdline(pid) else {
                                return;
                            };
                            let hosts = profiles::ssh_hosts(&line);
                            if !hosts.is_empty() {
                                check_rule(&st2, &t, &hosts, None);
                            }
                        });
                    });
                }
                ShellEv::End(_) => {
                    check_folder_rule(&st, &t);
                }
                ShellEv::Prompt => {
                    check_folder_rule(&st, &t);
                    let has_rules = !st.borrow().cfg.colour_rules.is_empty();
                    if has_rules {
                        let weak = Rc::downgrade(&t);
                        let st2 = st.clone();
                        crate::timers::timeout_add_local_once(Duration::from_millis(200), move || {
                            crate::crash::guard("folder colour", || {
                                let Some(t) = weak.upgrade() else {
                                    return;
                                };
                                let running = {
                                    let log = t.log();
                                    log.running().is_some()
                                };
                                if running {
                                    return;
                                }
                                check_folder_rule(&st2, &t);
                            });
                        });
                    }
                }
            }
        });
    });
}

fn read_cmdline(pid: i32) -> Option<String> {
    use std::io::Read;
    let path = format!("/proc/{}/cmdline", pid);
    let mut f = std::fs::File::open(path).ok()?;
    let mut buf = vec![0u8; 4096];
    let n = f.read(&mut buf).ok()?;
    buf.truncate(n);
    Some(cmdline_line(&buf))
}

fn quote_word(word: &str) -> String {
    let safe = !word.is_empty()
        && word
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"@%_+=:,./-".contains(&b));
    if safe {
        return word.to_string();
    }
    let mut out = String::with_capacity(word.len() + 2);
    out.push('\'');
    for ch in word.chars() {
        if ch == '\'' {
            out.push_str("'\\''");
        } else {
            out.push(ch);
        }
    }
    out.push('\'');
    out
}

fn cmdline_line(bytes: &[u8]) -> String {
    let mut words = Vec::new();
    for part in bytes.split(|b| *b == 0) {
        if part.is_empty() {
            continue;
        }
        let word = String::from_utf8_lossy(part);
        words.push(quote_word(&word));
    }
    if words.len() >= 2 {
        let first = words[0].rsplit('/').next().unwrap_or(&words[0]);
        let second = words[1].rsplit('/').next().unwrap_or(&words[1]);
        let interpreter = matches!(
            first,
            "sh" | "bash" | "dash" | "zsh" | "ksh" | "perl" | "python" | "python3"
        );
        let is_script = matches!(second, "ssh" | "mosh" | "autossh");
        if interpreter && is_script {
            words.remove(0);
        }
    }
    words.join(" ")
}

fn host_groups(hosts: &[String]) -> Vec<Vec<String>> {
    let aliases: Vec<(String, String)> = sshpick::load_hosts(None)
        .into_iter()
        .map(|h| (h.alias, h.hostname))
        .collect();
    hosts
        .iter()
        .map(|h| profiles::host_names(h, &aliases))
        .collect()
}

fn rule_for(rules: &[profiles::Rule], names: &[String], folder: Option<&str>, home: &str) -> Option<String> {
    if rules.is_empty() {
        return None;
    }
    profiles::pick(rules, names, folder, home).map(|s| s.to_string())
}

fn first_rule(rules: &[profiles::Rule], hosts: &[Vec<String>], home: &str) -> Option<String> {
    for names in hosts {
        if let Some(id) = rule_for(rules, names, None, home) {
            return Some(id);
        }
    }
    None
}

fn apply_rule(state: &Rc<RefCell<State>>, term: &Rc<Term>, id: Option<String>) {
    if term.dress().set_rule(id.as_deref()) {
        let theme = state.borrow().theme;
        term.apply_theme(theme);
    }
}

/// Apply the rule that matches the given hosts or folder.
pub(crate) fn check_rule(state: &Rc<RefCell<State>>, term: &Rc<Term>, hosts: &[String], folder: Option<&str>) {
    let (rules, home) = {
        let s = state.borrow();
        (s.cfg.colour_rules.clone(), omarchy::home().to_string_lossy().into_owned())
    };
    let mut names = Vec::new();
    for group in host_groups(hosts) {
        names.extend(group);
    }
    let id = rule_for(&rules, &names, folder, &home);
    apply_rule(state, term, id);
}

/// Apply the rule of the innermost host that fits, one host at a time.
fn check_hosts(state: &Rc<RefCell<State>>, term: &Rc<Term>, hosts: &[String]) {
    let (rules, home) = {
        let s = state.borrow();
        (s.cfg.colour_rules.clone(), omarchy::home().to_string_lossy().into_owned())
    };
    let groups = host_groups(hosts);
    let id = first_rule(&rules, &groups, &home);
    apply_rule(state, term, id);
}

/// Called by `reload_config` after `apply_config` of all terminals.
pub(crate) fn reload(state: &Rc<RefCell<State>>, changed: &[&str]) {
    let has = |name: &str| changed.iter().any(|c| *c == name);
    if has("colour_rules") {
        for t in all_terms(state) {
            let idle = {
                let log = t.log();
                log.running().is_none()
            };
            if idle {
                check_folder_rule(state, &t);
            }
        }
    }
    if has("colours") || has("profiles") || has("colour_rules") || has("theme") {
        repaint_all(state);
    }
    if !state.borrow().cfg.text.colours_light.is_empty() || crate::calm::contrast() {
        start_deskmode(state);
    }
}

fn scheme_colours(s: &Scheme) -> Vec<[u8; 3]> {
    let mut out = vec![s.bg, s.fg];
    for i in 1..=6 {
        out.push(s.palette[i]);
    }
    out
}

fn theme_colours(theme: &'static themes::Theme) -> Vec<[u8; 3]> {
    let mut out = Vec::new();
    let bg = [
        (theme.bg[0].clamp(0.0, 1.0) * 255.0).round() as u8,
        (theme.bg[1].clamp(0.0, 1.0) * 255.0).round() as u8,
        (theme.bg[2].clamp(0.0, 1.0) * 255.0).round() as u8,
    ];
    out.push(bg);
    if let Some(rgb) = schemes::parse_hex(theme.fg) {
        out.push(rgb);
    }
    for i in 1..=6 {
        if let Some(hex) = theme.palette.get(i) {
            if let Some(rgb) = schemes::parse_hex(hex) {
                out.push(rgb);
            }
        }
    }
    out
}

fn scheme_detail(s: &Scheme) -> String {
    let light = if s.light() { "light \u{00b7} " } else { "" };
    format!("{}{}", light, s.source)
}

fn active_wanted(state: &Rc<RefCell<State>>) -> String {
    match active_term(state) {
        Some(t) => t.dress().wanted(),
        None => String::new(),
    }
}

/// Open the colour picker.
pub(crate) fn open_colours(state: &Rc<RefCell<State>>) {
    let home = std::env::var_os("HOME").map(PathBuf::from).unwrap_or_default();
    let saved = load_schemes(&schemes_dir());
    let mut home_schemes = schemeimport::from_home(&home);
    home_schemes.retain(|h| !saved.iter().any(|s| same_colours(h, s)));
    let mut own = home_schemes.clone();
    for s in &saved {
        if !own.iter().any(|h| h.id == s.id) {
            own.push(s.clone());
        }
    }
    textlook::set_own_schemes(own);
    VIEW.with_borrow_mut(|s| s.home_schemes = home_schemes.clone());

    let theme = state.borrow().theme;
    let wanted = active_wanted(state);
    let mut rows = Vec::new();
    rows.push(pickview::Row {
        id: "sky".to_string(),
        title: "Colours of the sky".to_string(),
        detail: theme.name.to_string(),
        colours: theme_colours(theme),
        mark: wanted == "sky",
    });
    for s in home_schemes.iter().chain(saved.iter()) {
        if home_schemes.iter().any(|h| h.id == s.id) && saved.iter().any(|x| x.id == s.id) && !std::ptr::eq(s, home_schemes.iter().find(|h| h.id == s.id).unwrap_or(s)) {
            continue;
        }
        rows.push(pickview::Row {
            id: s.id.clone(),
            title: s.name.clone(),
            detail: scheme_detail(s),
            colours: scheme_colours(s),
            mark: wanted == s.id,
        });
    }
    for s in schemes::builtin() {
        rows.push(pickview::Row {
            id: s.id.clone(),
            title: s.name.clone(),
            detail: scheme_detail(s),
            colours: scheme_colours(s),
            mark: wanted == s.id,
        });
    }
    if let Some(v) = view() {
        v.open("Text colours", rows, true);
        set_mode(Mode::Colours);
    }
}

fn take_colour(state: &Rc<RefCell<State>>, id: &str) {
    let home_schemes = VIEW.with_borrow(|s| s.home_schemes.clone());
    if let Some(s) = home_schemes.iter().find(|s| s.id == id) {
        let dir = schemes_dir();
        if let Err(e) = save_scheme(&dir, s) {
            toast(state, &format!("CANNOT SAVE THE COLOURS: {}", e), 3500);
            return;
        }
        let own = load_schemes(&dir);
        textlook::set_own_schemes(own);
    }
    let theme = state.borrow().theme;
    for t in all_terms(state) {
        t.dress().set_preview(None);
        t.apply_theme(theme);
    }
    let key = {
        let s = state.borrow();
        if textlook::desktop_light() && !s.cfg.text.colours_light.is_empty() {
            "colours_light"
        } else {
            "colours"
        }
    };
    let value = if id == "sky" && key != "colours_light" { "" } else { id };
    let dir = config_dir_path();
    if let Err(e) = settings::write_key(&dir, key, serde_json::Value::String(value.to_string())) {
        toast(state, &e, 3500);
    } else {
        reload_config(state);
    }
    repaint_all(state);
    if let Some(t) = active_term(state) {
        if schemes::slug(&t.dress().wanted()) != schemes::slug(id) {
            toast(state, "THIS PANE KEEPS THE COLOURS OF ITS PROFILE OR RULE", 3500);
        }
    }
    set_mode(Mode::Closed);
    focus_focus_terminal(state);
}

fn scheme_name(id: &str) -> Option<String> {
    if id == "sky" {
        return Some("Colours of the sky".to_string());
    }
    if let Some(s) = schemes::find(id, &textlook::own_schemes()) {
        return Some(s.name.clone());
    }
    schemes::builtin()
        .iter()
        .find(|s| s.id == id)
        .map(|s| s.name.clone())
}

fn text_colours_toast(name: &str, key: &str) -> String {
    let upper = name.to_uppercase();
    if key.is_empty() {
        format!("TEXT COLOURS {}", upper)
    } else {
        format!(
            "TEXT COLOURS {}  \u{00b7}  CHANGE WITH {}",
            upper,
            key.to_uppercase()
        )
    }
}

/// Set the colours by id, also for `colours:<id>`.
pub(crate) fn set_colours(state: &Rc<RefCell<State>>, id: &str) {
    let id = id.strip_prefix("colours:").unwrap_or(id);
    if id == "sky" {
        take_colour(state, "sky");
        let mac = crate::os::is_mac();
        let key = keymap::pretty(&keymap::first_key("colours", mac), mac);
        if let Some(name) = scheme_name("sky") {
            let msg = text_colours_toast(&name, &key);
            toast(state, &msg, 4000);
        }
        return;
    }
    let known = schemes::find(id, &textlook::own_schemes()).is_some()
        || schemes::builtin().iter().any(|s| s.id == id);
    if !known {
        toast(state, "NO COLOURS WITH THIS NAME", 3500);
        return;
    }
    take_colour(state, id);
    let mac = crate::os::is_mac();
    let key = keymap::pretty(&keymap::first_key("colours", mac), mac);
    if let Some(name) = scheme_name(id) {
        let msg = text_colours_toast(&name, &key);
        toast(state, &msg, 4000);
    }
}

/// Open the profile picker.
pub(crate) fn open_profiles(state: &Rc<RefCell<State>>) {
    let profiles = state.borrow().cfg.profiles.clone();
    if profiles.is_empty() {
        toast(state, "NO PROFILES YET  \u{00b7}  MAKE ONE HERE", 3500);
        let settings = state.borrow().settings.clone();
        if !settings.is_open() {
            extras::toggle_settings(state);
        }
        settings.show_page("Profiles");
        profview::open_profile(None);
        return;
    }
    let own = textlook::own_schemes();
    let mut rows = Vec::new();
    for p in &profiles {
        let colours = p
            .colours
            .as_deref()
            .and_then(|id| schemes::find(id, &own))
            .map(scheme_colours)
            .unwrap_or_default();
        rows.push(pickview::Row {
            id: p.name.clone(),
            title: p.name.clone(),
            detail: profiles::summary(p),
            colours,
            mark: false,
        });
    }
    if let Some(v) = view() {
        v.open("Start a profile", rows, false);
        set_mode(Mode::Profiles);
    }
}

/// Start a profile in a new tab. The only place that starts a profile program.
pub(crate) fn open_profile(state: &Rc<RefCell<State>>, name: &str) -> bool {
    let p = {
        let s = state.borrow();
        profiles::find(&s.cfg.profiles, name).cloned()
    };
    let Some(p) = p else {
        toast(state, &format!("NO PROFILE {}", name.to_uppercase()), 3500);
        return false;
    };
    let p = Rc::new(p);
    VIEW.with_borrow_mut(|s| s.pending = Some(p.clone()));
    let home = omarchy::home().to_string_lossy().into_owned();
    let folder = p.folder.as_deref().map(|f| profiles::expand_home(f, &home));
    let folder = match folder {
        Some(f) if crate::disk::is_dir(&f) => Some(f),
        Some(_) => {
            toast(state, "THE FOLDER OF THIS PROFILE IS GONE", 3500);
            None
        }
        None => None,
    };
    let folder = folder.or_else(|| active_term(state).and_then(|t| t.base_dir()));
    let command = p.command.clone();
    let id = add_tab(state, folder.as_deref(), command.as_deref());
    VIEW.with_borrow_mut(|s| s.pending = None);
    let strip = state.borrow().strip_view.clone();
    strip.set_name(id, Some(p.name.as_str()));
    {
        let mut s = state.borrow_mut();
        if let Some(tab) = s.tabs.iter_mut().find(|t| t.id == id) {
            tab.name = Some(p.name.clone());
        }
    }
    sync_sky(state);
    true
}

fn next_sky(before: Option<(String, String)>, now: &str, wanted: Option<&str>) -> (Option<(String, String)>, Option<String>) {
    match wanted {
        Some(w) => match before {
            Some((b, set)) => {
                if now == set {
                    if w == set.as_str() {
                        (Some((b, set)), None)
                    } else {
                        (Some((b, w.to_string())), Some(w.to_string()))
                    }
                } else if now == w {
                    (Some((b, w.to_string())), None)
                } else if w == set.as_str() {
                    (Some((b, set)), None)
                } else {
                    (Some((now.to_string(), w.to_string())), Some(w.to_string()))
                }
            }
            None => {
                let before = Some((now.to_string(), w.to_string()));
                if now != w {
                    (before, Some(w.to_string()))
                } else {
                    (before, None)
                }
            }
        },
        None => match before {
            Some((b, set)) => {
                if now == set {
                    (None, Some(b))
                } else {
                    (None, None)
                }
            }
            None => (None, None),
        },
    }
}

/// Keep the sky of a profile while the profile is active.
pub(crate) fn sync_sky(state: &Rc<RefCell<State>>) {
    let (now, wanted) = {
        let s = state.borrow();
        let now = s.theme.name.to_string();
        let wanted = active_term(state)
            .and_then(|t| t.dress().profile())
            .and_then(|p| p.sky.clone())
            .filter(|w| themes::choices().iter().any(|c| c == w));
        (now, wanted)
    };
    let before = VIEW.with_borrow(|s| s.sky_before.clone());
    let (next, set) = next_sky(before, &now, wanted.as_deref());
    VIEW.with_borrow_mut(|s| s.sky_before = next);
    if let Some(w) = set {
        retheme(state, themes::get(&w), false);
    }
}

/// Entries for the command palette.
pub(crate) fn bar_entries(state: &Rc<RefCell<State>>) -> Vec<omni::Entry> {
    let mut out = Vec::new();
    let profiles = state.borrow().cfg.profiles.clone();
    for p in &profiles {
        out.push(omni::Entry {
            what: omni::What::Action,
            id: format!("profile:{}", p.name),
            title: format!("Profile: {}", p.name),
            detail: profiles::summary(p),
            t: 0,
            uses: 0,
        });
    }
    let mut seen = std::collections::HashSet::new();
    for s in textlook::own_schemes().iter().chain(schemes::builtin().iter()) {
        if !seen.insert(s.id.clone()) {
            continue;
        }
        out.push(omni::Entry {
            what: omni::What::Action,
            id: format!("colours:{}", s.id),
            title: format!("Colours: {} (text)", s.name),
            detail: if s.light() { "light".to_string() } else { "dark".to_string() },
            t: 0,
            uses: 0,
        });
    }
    out.push(omni::Entry {
        what: omni::What::Action,
        id: "colours:sky".to_string(),
        title: "Colours: Colours of the sky (text)".to_string(),
        detail: "sky".to_string(),
        t: 0,
        uses: 0,
    });
    out
}

/// Run one of the colour/profile actions.
pub(crate) fn run(state: &Rc<RefCell<State>>, id: &str) -> bool {
    if id == "colours" {
        if is_open() {
            if let Some(v) = view() {
                v.close();
            }
            set_mode(Mode::Closed);
            let theme = state.borrow().theme;
            for t in all_terms(state) {
                t.dress().set_preview(None);
                t.apply_theme(theme);
            }
            focus_focus_terminal(state);
        } else {
            open_colours(state);
        }
        return true;
    }
    if id == "profiles" {
        if is_open() {
            if let Some(v) = view() {
                v.close();
            }
            set_mode(Mode::Closed);
            focus_focus_terminal(state);
        } else {
            open_profiles(state);
        }
        return true;
    }
    if let Some(name) = id.strip_prefix("profile:") {
        open_profile(state, name);
        return true;
    }
    if let Some(col) = id.strip_prefix("colours:") {
        set_colours(state, col);
        return true;
    }
    false
}

/// Script steps for tests.
pub(crate) fn script(state: &Rc<RefCell<State>>, step: &str) -> bool {
    if step == "colours?" {
        if let Some(t) = active_term(state) {
            println!("{}", t.dress().state_line());
        }
        return true;
    }
    if step == "pick?" {
        if let Some(v) = view() {
            println!("{}", v.state_line());
        }
        return true;
    }
    if let Some(name) = step.strip_prefix("pick:key:") {
        if let Some(v) = view() {
            v.key(name);
        }
        return true;
    }
    if let Some(q) = step.strip_prefix("pick:text:") {
        if let Some(v) = view() {
            v.set_query(q);
        }
        return true;
    }
    if step == "desk:light" || step == "desk:dark" {
        let light = step == "desk:light";
        textlook::set_desktop_light(light);
        deskmode::set_wants_for_test(light);
        repaint_all(state);
        return true;
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_dir(tag: &str) -> PathBuf {
        let mut p = std::env::temp_dir();
        p.push(format!("vaanam-colourglue-{}-{}", tag, std::process::id()));
        let _ = std::fs::remove_dir_all(&p);
        std::fs::create_dir_all(&p).expect("temp dir");
        p
    }

    #[test]
    fn load_and_save_schemes() {
        let dir = temp_dir("schemes");
        let s = Scheme {
            id: "mine".to_string(),
            name: "Mine".to_string(),
            source: "test".to_string(),
            fg: [1, 2, 3],
            bg: [4, 5, 6],
            cursor: None,
            palette: [[0; 3]; 16],
            ground: None,
        };
        let path = save_scheme(&dir, &s).expect("save");
        assert!(path.exists());
        std::fs::write(dir.join("kitty.conf"), "background #010203\nforeground #040506\n").expect("kitty");
        std::fs::write(dir.join("broken.txt"), "not a scheme").expect("broken");
        std::fs::create_dir_all(dir.join("sub")).expect("sub");
        let loaded = load_schemes(&dir);
        assert!(loaded.iter().any(|x| x.id == "mine"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn cmdline_quotes_words() {
        assert_eq!(cmdline_line(b"ssh\0host\0"), "ssh host");
        assert_eq!(cmdline_line(b"ssh\0a b\0"), "ssh 'a b'");
        assert_eq!(cmdline_line(b"a'b\0"), "'a'\\''b'");
        assert_eq!(cmdline_line(b"a/b:c@d%_+=,.-1\0"), "a/b:c@d%_+=,.-1");
        assert_eq!(cmdline_line(b"/usr/bin/perl\0/usr/bin/mosh\0host\0"), "/usr/bin/mosh host");
        assert_eq!(cmdline_line(b"/usr/bin/ssh\0host\0"), "/usr/bin/ssh host");
        assert_eq!(cmdline_line(b"/usr/bin/perl\0/usr/bin/ssh\0host\0"), "/usr/bin/ssh host");
        assert_eq!(cmdline_line(b"vim\0ssh\0prod1\0"), "vim ssh prod1");
        assert_eq!(cmdline_line(b"/usr/bin/perl\0/usr/bin/mosh\0host\0"), "/usr/bin/mosh host");
    }

    #[test]
    fn first_rule_takes_innermost_host() {
        let rules = vec![
            profiles::Rule {
                host: Some("far1".to_string()),
                folder: None,
                colours: "nord".to_string(),
            },
            profiles::Rule {
                host: Some("far2".to_string()),
                folder: None,
                colours: "dracula".to_string(),
            },
        ];
        let home = "/home/tester";
        let far2 = vec!["far2".to_string()];
        let far1 = vec!["far1".to_string()];
        let other = vec!["other".to_string()];
        assert_eq!(
            first_rule(&rules, &[far2.clone(), far1.clone()], home),
            Some("dracula".to_string())
        );
        assert_eq!(
            first_rule(&rules, &[other.clone(), far1.clone()], home),
            Some("nord".to_string())
        );
        assert_eq!(first_rule(&rules, &[other], home), None);
    }

    #[test]
    fn sky_decision() {
        let (b, s) = next_sky(None, "dawn", Some("night"));
        assert_eq!(b, Some(("dawn".to_string(), "night".to_string())));
        assert_eq!(s, Some("night".to_string()));
        let (b, s) = next_sky(b, "night", Some("night"));
        assert_eq!(b, Some(("dawn".to_string(), "night".to_string())));
        assert_eq!(s, None);
        let (b, s) = next_sky(b, "night", None);
        assert_eq!(b, None);
        assert_eq!(s, Some("dawn".to_string()));
        let (b, s) = next_sky(None, "dawn", None);
        assert_eq!(b, None);
        assert_eq!(s, None);
    }

    #[test]
    fn sky_profile_to_profile() {
        let (b, s) = next_sky(None, "dawn", Some("night"));
        assert_eq!(b, Some(("dawn".to_string(), "night".to_string())));
        assert_eq!(s, Some("night".to_string()));
        let (b, s) = next_sky(b, "night", Some("dusk"));
        assert_eq!(b, Some(("dawn".to_string(), "dusk".to_string())));
        assert_eq!(s, Some("dusk".to_string()));
        let (b, s) = next_sky(b, "dusk", None);
        assert_eq!(b, None);
        assert_eq!(s, Some("dawn".to_string()));
    }

    #[test]
    fn text_colours_toast_text() {
        assert_eq!(
            text_colours_toast("Nord", "Ctrl+Shift+C"),
            "TEXT COLOURS NORD  \u{00b7}  CHANGE WITH CTRL+SHIFT+C"
        );
        assert_eq!(text_colours_toast("Nord", ""), "TEXT COLOURS NORD");
        assert_eq!(
            text_colours_toast("Colours of the sky", "Alt+C"),
            "TEXT COLOURS COLOURS OF THE SKY  \u{00b7}  CHANGE WITH ALT+C"
        );
    }

    #[test]
    fn sky_user_changed() {
        let (b, s) = next_sky(None, "dawn", Some("night"));
        assert_eq!(b, Some(("dawn".to_string(), "night".to_string())));
        assert_eq!(s, Some("night".to_string()));
        let (b, s) = next_sky(b, "dusk", Some("night"));
        assert_eq!(b, Some(("dawn".to_string(), "night".to_string())));
        assert_eq!(s, None);
        let (b, s) = next_sky(b, "dusk", None);
        assert_eq!(b, None);
        assert_eq!(s, None);
    }
}
