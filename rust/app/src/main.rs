// Port of vaanam/app.py, vaanam/window.py and the stage-1 window wiring.
// Vaanam in Rust, stage 1: tabs, living skies, theme switch, config, reactive backdrop.

// The prints of std panic when the terminal that started Vaanam is gone. In a key handler that ended
// the window with every shell in it. These two do the same work and ignore a write that fails.
macro_rules! println { ($($t:tt)*) => {{ use std::io::Write as _; let _ = writeln!(std::io::stdout(), $($t)*); }} }
macro_rules! eprintln { ($($t:tt)*) => {{ use std::io::Write as _; let _ = writeln!(std::io::stderr(), $($t)*); }} }

mod ai;
mod anchor;
mod askbar;
mod handoff;
mod windowglue;
mod workspace;
mod wsglue;
mod wsview;
mod coach;
mod crash;
mod config;
mod decide;
mod disk;
mod findbar;
mod copymode;
mod gridtext;
mod marklayer;
mod scan;
mod textglue;
mod focus;
mod focusbar;
mod gate;
mod ghost;
mod hud;
mod importer;
mod intents;
mod os;
mod keymap;
mod userkeys;
mod userkeysglue;
mod keysview;
mod importkeys;
mod keys_overlay;
mod macwin;
mod meteorglue;
mod meteors;
mod nl;
mod omarchy;
mod omarchyglue;
mod omarchysetup;
mod paneglue;
mod panes;
mod panetree;
mod areas;
mod routermap;
mod routermodel;
mod sky;
mod shaders;
mod sshpick;
mod suggest;
mod sysinfo;
mod term;
mod themes;
mod timers;
mod topbar;
mod update;
mod updateglue;
mod voice;
mod session;
mod keeper;
mod shellmarks;
mod fuzzy;
mod history;
mod links;
mod alertrules;
mod snippets;
mod ansi;
mod progkeys;
mod proglue;
mod prognote;
mod progscan;
mod relay;
mod remoteglue;
mod projscan;
mod shellint;
mod cmdlog;
mod badges;
mod appmenu;
mod calc;
mod fixit;
mod oracle;
mod vteprops;
mod flow;
mod starmap;
mod omni;
mod starview;
mod views;
mod dropin;
mod omniview;
mod peek;
mod progress;
mod recap;
mod daysky;
mod lensview;
mod lens;
mod eta;
mod popview;
mod skythumbs;
mod settingsview;
mod tabview;
mod plates;
mod postcard;
mod complete;
mod gitinfo;
mod grab;
mod settings;
mod sticky;
mod extras;
mod extras2;
mod kolamglue;
mod kolamview;
mod kolam;
mod voiceglue;
mod voiceplan;
mod sessionglue;
mod focusglue;
mod frame;
mod script;
mod cli;
mod reload;
mod readlight;
mod optable;
mod ctllayout;
mod ctlproto;
mod ctlsock;
mod ctlcli;
mod ctlglue;
mod optshell;
#[cfg(test)]
mod window_tests;
#[cfg(test)]
mod fuzz_tests;
mod schemes;
mod profiles;
mod pickview;
mod schemeimport;
mod deskmode;
mod colourcli;
mod textlook;
mod colourglue;
mod picdec;
mod piclayer;
mod scrollval;
mod textout;
mod rowread;
mod outglue;
mod deepfind;
mod sessionlog;
mod pagerfile;
mod copymouse;
mod logglue;
mod quick;
mod quickglue;
mod quickkey;
mod startline;
mod tabtime;
mod filewatch;
mod startsize;
mod a11y;
mod calm;
mod profedit;
mod profview;
mod profglue;
mod place;
mod farhook;
mod seqcut;
mod carry;
mod progtitle;
mod feedpipe;
mod keycodes;
mod progfront;
mod keyglue;
mod rowgate;
mod tmpbox;
mod bulk;
mod bulkglue;
mod feedpace;
mod picplan;
mod picmark;
mod picinflate;

use crate::timers::Stop as _;
use std::cell::{Cell, RefCell};
use std::path::PathBuf;
use std::rc::{Rc, Weak};
use std::time::{Duration, Instant};

use gtk4::glib;
use gtk4::prelude::*;
use gtk4::{gdk, gio, Application, ApplicationWindow, Box as GtkBox, CssProvider, EventControllerKey, EventControllerMotion, Orientation, Overlay, Stack};

use crate::askbar::AskBar;
use crate::findbar::FindBar;
use crate::focus::FocusSession;
use crate::focusbar::FocusBar;
use crate::ghost::Ghost;
use crate::hud::Hud;
use crate::keys_overlay::KeysOverlay;
use crate::panes::{Dir, PaneTree};
use crate::sky::Sky;
use crate::sshpick::SshPick;
use crate::suggest::SuggestEngine;
use crate::term::{Activity, ShellEv, Term};
use crate::themes::Theme;
use crate::voiceglue::*;
use crate::sessionglue::*;
use crate::focusglue::*;
use crate::script::*;
use crate::cli::*;
use crate::reload::*;

const APP_ID: &str = "net.hd.Vaanam";
const APP_TITLE: &str = "Vaanam";

struct Opts {
    theme: Option<String>,
    exec: Option<String>,
    cwd: Option<String>,
    no_sky: bool,
    no_hud: bool,
    seconds: Option<f64>,
    shot: Option<PathBuf>,
    shot_at: f64,
    self_test: bool,
    version: bool,
    help: bool,
    script: Option<String>,
    nl: Option<String>,
    discover: bool,
    import_terminals: bool,
    force: bool,
    decide: Option<String>,
    decide_run: Option<String>,
    fix: Option<String>,
    fix_exit: i32,
    /// A program to run instead of the shell: `-e PROGRAM ARGS...`.
    command: Vec<String>,
    app_id: Option<String>,
    title: Option<String>,
    omarchy: Option<String>,
    update: Option<String>,
    take: Option<String>,
    workspace: Option<String>,
    keys: bool,
    quick: bool,
    profile: Option<String>,
    list_colours: bool,
    import_colours: Option<Vec<String>>,
    list_profiles: bool,
    completions: Option<String>,
    man: bool,
}

fn parse_args(mut it: impl Iterator<Item = String>) -> Opts {
    let mut o = Opts {
        theme: None,
        exec: None,
        cwd: None,
        no_sky: false,
        no_hud: false,
        seconds: None,
        shot: None,
        shot_at: 3.0,
        self_test: false,
        version: false,
        help: false,
        script: None,
        nl: None,
        discover: false,
        import_terminals: false,
        force: false,
        decide: None,
        decide_run: None,
        fix: None,
        fix_exit: 1,
        command: Vec::new(),
        app_id: None,
        title: None,
        omarchy: None,
        update: None,
        take: None,
        workspace: None,
        keys: false,
        quick: false,
        profile: None,
        list_colours: false,
        import_colours: None,
        list_profiles: false,
        completions: None,
        man: false,
    };
    while let Some(a) = it.next() {
        // The options that launch scripts give to a terminal, in the spelling of foot, kitty, Alacritty and Ghostty.
        let (name, joined) = split_option(&a);
        let mut value = || joined.map(str::to_string).or_else(|| it.next());
        match name {
            "--app-id" | "--class" => {
                o.app_id = value();
                continue;
            }
            "--title" | "-T" => {
                o.title = value();
                continue;
            }
            "--profile" => {
                o.profile = value();
                continue;
            }
            "--working-directory" | "-D" => {
                o.cwd = value();
                continue;
            }
            "-e" | "--" => {
                o.command = it.collect();
                break;
            }
            "--omarchy" => {
                o.omarchy = Some(it.next().unwrap_or_default());
                continue;
            }
            "--update" => {
                o.update = Some(it.next().unwrap_or_default());
                continue;
            }
            "--workspace" => {
                o.workspace = value().filter(|s| !s.is_empty());
                continue;
            }
            "--take" => {
                o.take = value().filter(|s| !s.is_empty());
                continue;
            }
            "--import-colours" => {
                o.import_colours = Some(it.collect());
                break;
            }
            "--completions" => {
                o.completions = Some(it.next().unwrap_or_default());
                continue;
            }
            _ => {}
        }
        match a.as_str() {
            "--theme" => {
                if let Some(v) = it.next() {
                    o.theme = Some(v);
                }
            }
            "--exec" => {
                if let Some(v) = it.next() {
                    o.exec = Some(v);
                }
            }
            "--cwd" => {
                if let Some(v) = it.next() {
                    o.cwd = Some(v);
                }
            }
            "--no-sky" => o.no_sky = true,
            "--no-hud" => o.no_hud = true,
            "--seconds" => {
                if let Some(v) = it.next() {
                    match v.parse::<f64>() {
                        Ok(n) if n > 0.0 => o.seconds = Some(n),
                        _ => eprintln!("vaanam-rs: bad --seconds value: {}", v),
                    }
                }
            }
            "--shot" => {
                if let Some(v) = it.next() {
                    o.shot = Some(PathBuf::from(v));
                }
            }
            "--shot-at" => {
                if let Some(v) = it.next() {
                    match v.parse::<f64>() {
                        Ok(n) if n > 0.0 => o.shot_at = n,
                        _ => eprintln!("vaanam-rs: bad --shot-at value: {}", v),
                    }
                }
            }
            "--self-test" => o.self_test = true,
            "--keys" => o.keys = true,
            "--quick" => o.quick = true,
            "--version" => o.version = true,
            "--man" => o.man = true,
            "--script" => {
                if let Some(v) = it.next() {
                    o.script = Some(v);
                }
            }
            "--nl" => {
                if let Some(v) = it.next() {
                    o.nl = Some(v);
                }
            }
            "--discover" => o.discover = true,
            "--colours" => o.list_colours = true,
            "--profiles" => o.list_profiles = true,
            "--import-terminals" => o.import_terminals = true,
            "--force" => o.force = true,
            "--decide" => {
                match it.next() {
                    Some(v) => o.decide = Some(v),
                    None => o.decide = Some("-".to_string()),
                }
            }
            "--decide-run" => {
                if let Some(v) = it.next() {
                    o.decide_run = Some(v);
                }
            }
            "--fix" => {
                if let Some(v) = it.next() {
                    o.fix = Some(v);
                }
            }
            "--exit" => {
                if let Some(v) = it.next() {
                    match v.parse::<i32>() {
                        Ok(n) => o.fix_exit = n,
                        Err(_) => eprintln!("vaanam-rs: bad --exit value: {}", v),
                    }
                }
            }
            "-h" | "--help" => o.help = true,
            other if !other.starts_with('-') => {
                o.command = std::iter::once(a).chain(it).collect();
                break;
            }
            other => eprintln!("vaanam-rs: unknown option: {}", other),
        }
    }
    o
}

/// `--name=value` as its two parts; anything else is a name alone.
fn split_option(arg: &str) -> (&str, Option<&str>) {
    match arg.split_once('=') {
        Some((name, value)) if name.starts_with("--") => (name, Some(value)),
        _ => (arg, None),
    }
}

/// One line for `sh -c` that runs exactly these words, whatever is in them.
fn exec_line(command: &[String]) -> String {
    let words = command.iter().map(|w| format!(" '{}'", w.replace('\'', "'\\''")));
    "exec".to_string() + &words.collect::<String>()
}

fn usage() {
    println!("{}", optable::help());
    println!("script steps: newtab closetab next prev goto:N sky sky:NAME zoom+ zoom- zoom0");
    println!("              type:TEXT keys:TEXT press:KEY nl? ghost panes? topbar? text? lines?");
    println!("              shot:PATH hud? focus? state keys? toast? shortcuts find:TEXT find? cmds?");
    println!("              ask:TEXT ask? ssh ssh:TEXT ssh? explain filter:TEXT act:ID");
    println!("              actvia:HOW:ID coach? combo:TEXT risk? session? save quit wait:MS");
    println!("              moment:meteor[:S] moment:ember[:S] moment:moon:V|off moments?");
    println!("              moment:freeze moment:thaw flow? offer?");
    println!("              kolam? kolam:open kolam:key:KEY stars stars? stars:key:KEY stars:filter:TEXT");
    println!("              bar bar? bar:key:KEY bar:TEXT");
    println!("              jump:-1 jump:1 badges? lastout?");
    println!("              menu? drop:PATH[|PATH...] paste:TEXT peek peek:PATH peek?");
    println!("              settings settings:page:NAME settings:find:TEXT settings:set:KEY=JSON settings?");
    println!("              userkeys? hit:KEY settings:key:ID=KEY");
    println!("              grab grab:letter:a grab? complete pop:key:Down pop? postcard sticky? ctl?");
    println!("              colours? pick? pick:key:NAME pick:text:TEXT desk:light|dark");
    println!("              save-text:PATH save-text-plain:PATH outfiles? log? findinfo?");
    println!("              quick? quick:ask quick:show quickkey? quickkey:press");
}

fn shader_dir() -> Option<PathBuf> {
    if let Ok(v) = std::env::var("VAANAM_SHADERS") {
        if !v.is_empty() {
            return Some(PathBuf::from(v));
        }
    }
    let dev = std::env::var("VAANAM_DEV")
        .map(|v| v == "1")
        .unwrap_or(false);
    if dev {
        let p = PathBuf::from(routermodel::SRC_DIR).join("../../vaanam/shaders");
        if p.is_dir() {
            return Some(p);
        }
    }
    None
}

struct Tab {
    id: usize,
    panes: Rc<PaneTree>,
    title: String,
    name: Option<String>,
}

struct State {
    window: ApplicationWindow,
    overlay: Overlay,
    stack: Stack,
    strip: GtkBox,
    topbar: Rc<topbar::TopBar>,
    strip_view: Rc<tabview::TabStrip>,
    tabs: Vec<Tab>,
    active_id: usize,
    next_id: usize,
    theme: &'static Theme,
    sky: Option<Rc<Sky>>,
    hud: Rc<Hud>,
    css: CssProvider,
    reactive: bool,
    font_scale: f64,
    engine: Rc<RefCell<SuggestEngine>>,
    keys_overlay: Rc<KeysOverlay>,
    input_locked: Rc<Cell<bool>>,
    focus: Rc<RefCell<FocusSession>>,
    focusbar: Rc<FocusBar>,
    focus_tick: Rc<Cell<bool>>,
    focus_calm: Rc<Cell<bool>>,
    focus_hud_hidden: Rc<Cell<bool>>,
    focus_last_input: Rc<Cell<Instant>>,
    focus_jot_entry: gtk4::Entry,
    zen: Cell<bool>,
    zen_hud_was_on: Cell<bool>,
    confirm_close: bool,
    session_save_ok: Cell<bool>,
    /// This window saves as soon as the window that owns session.json closes.
    session_waits: Cell<bool>,
    update: updateglue::Update,
    /// Held by the one window that owns session.json.
    session_lock: RefCell<Option<std::fs::File>>,
    close_guard_key: RefCell<Option<String>>,
    close_guard_at: Cell<Option<Instant>>,
    close_guard_skip: Cell<bool>,
    toast_label: gtk4::Label,
    toast_source: Rc<Cell<Option<glib::SourceId>>>,
    findbar: Rc<FindBar>,
    nav: Rc<textglue::TextNav>,
    askbar: Rc<AskBar>,
    ai_client: Rc<ai::AiClient>,
    ai_request: RefCell<Option<ai::AiRequest>>,
    sshpick: Rc<SshPick>,
    coach: coach::Coach,
    cfg: Rc<config::Config>,
    config_monitor: Option<gio::FileMonitor>,
    config_reload_source: Rc<Cell<Option<glib::SourceId>>>,
    config_reloads: Cell<u64>,
    config_invalid_toasted: Cell<bool>,
    voice: Option<Rc<RefCell<voice::Voice>>>,
    voice_timer: Option<glib::SourceId>,
    voice_last: String,
    voice_last_intent: String,
    voice_pill: Cell<bool>,
    voice_level_at: Cell<Instant>,
    voice_pending: Option<voiceplan::Pending>,
    voice_ask: Cell<bool>,
    voice_tell: Cell<Option<i32>>,
    session_restored: Cell<bool>,
    session_last_text: RefCell<String>,
    session_last_bytes: Cell<usize>,
    cmds_seen: Cell<u64>,
    flow: Rc<flow::Flow>,
    stars: Rc<views::Stars>,
    omni: Rc<omniview::OmniView>,
    peek_card: Rc<peek::PeekCard>,
    peek_gen: Rc<Cell<u64>>,
    recap_card: Rc<views::RecapCard>,
    daysky: Rc<daysky::DaySky>,
    kolam: Rc<kolamglue::KolamGlue>,
    frame: Rc<frame::Frame>,
    top_handle: gtk4::WindowHandle,
    settings: Rc<settingsview::SettingsView>,
    lens: Rc<lensview::LensView>,
    extras: Rc<extras::Extras>,
}

/// Dark or light entries, menus and scroll bars. The GTK of Arch warns about the old name of this setting; the
/// new name makes Ubuntu's theme look for a file that it does not have. So the new one is for Omarchy only.
fn widgets_dark(dark: bool) {
    let Some(gs) = gtk4::Settings::default() else {
        return;
    };
    const SCHEME: &str = "gtk-interface-color-scheme";
    let nick = if dark { "dark" } else { "light" };
    let value = gs
        .find_property(SCHEME)
        .filter(|_| omarchy::here())
        .and_then(|p| glib::EnumClass::with_type(p.value_type()))
        .and_then(|c| c.to_value_by_nick(nick));
    match value {
        Some(v) => gs.set_property_from_value(SCHEME, &v),
        None => gs.set_gtk_application_prefer_dark_theme(dark),
    }
}

fn apply_css(provider: &CssProvider, theme: &Theme) {
    let [r, g, b] = theme.bg.map(|v| (v * 255.0).round() as u8);
    let css = format!(
        r#"
window {{ background-color: transparent; }}
.vaanam-flat {{ background-color: rgb({r},{g},{b}); }}
.term-page {{ background: transparent; }}
vte-terminal {{
    background-color: transparent;
    background-image: none;
}}
.vaanam-keys {{ background-image: none; background-color: rgba(11, 14, 24, 0.985); border-radius: 18px; border: 1px solid rgba(255,255,255,0.14); padding: 16px 20px; box-shadow: 0 18px 60px rgba(0,0,0,0.60), 0 0 0 4000px rgba(3,5,10,0.52); }}
.vaanam-keys entry {{ background: transparent; border: none; box-shadow: none; outline: none; font-size: 17px; color: #e6edf7; min-height: 34px; }}
.vaanam-keys-group {{ font-size: 10px; font-weight: 600; letter-spacing: 2px; opacity: 0.95; margin: 4px 6px 6px 6px; }}
.vaanam-keys-row {{ padding: 3px 6px; border-radius: 8px; min-height: 0; }}
.vaanam-keys-row label {{ font-size: 13px; }}
.vaanam-keycap {{ font-size: 11px; font-weight: 600; background-color: rgba(255,255,255,0.10); border: 1px solid rgba(255,255,255,0.18); border-bottom-width: 2px; border-radius: 6px; padding: 1px 7px; margin-left: 4px; }}
.vaanam-keys-or {{ font-size: 10px; opacity: 0.45; margin-left: 6px; margin-right: 2px; }}
.vaanam-keys-hint {{ font-size: 11px; opacity: 0.5; }}
.vaanam-toast {{ background-color: rgba(8, 11, 20, 0.86); border-radius: 14px; padding: 8px 16px; font-size: 11pt; letter-spacing: 1px; border: 1px solid rgba(255,255,255,0.10); color: #e6edf7; }}
.vfb-jot {{ background-color: rgba(8, 10, 20, 0.88); border: 1px solid rgba(255,255,255,0.14); border-radius: 10px; padding: 6px 10px; color: #e6edf7; font-size: 13px; }}
paned.vpane > separator {{ min-width: 1px; min-height: 1px; background-color: alpha(@fg, 0.14); }}
.vaanam-eta {{ font-size: 11px; color: rgba(255,255,255,0.45); }}
"#
    );
    crate::omarchy::style(&provider, &css);
}

fn active_tab(state: &State) -> Option<&Tab> {
    state.tabs.iter().find(|t| t.id == state.active_id)
}

/// Parse the moon progress and driver pid from a flow debug line.
/// Returns (progress, pid) when a moon is active.
fn parse_moon(line: &str) -> Option<(f32, i32)> {
    let mut progress: Option<f32> = None;
    for part in line.split_whitespace() {
        if let Some(v) = part.strip_prefix("moon=") {
            if v != "-" {
                progress = v.parse::<f32>().ok();
            }
        }
    }
    let p = progress?;
    // The driver pid is not in the debug line; find the pane whose moon is set.
    // We use the active tab's active pane as a fallback.
    None::<(f32, i32)>.or_else(|| {
        let _ = p;
        None
    })
}

thread_local! {
    static PANE_MOODS: RefCell<std::collections::HashMap<(usize, i32), tabview::Mood>> =
        RefCell::new(std::collections::HashMap::new());
}

fn mood_rank(m: tabview::Mood) -> u8 {
    match m {
        tabview::Mood::Running { .. } => 4,
        tabview::Mood::Bad => 3,
        tabview::Mood::Bell => 2,
        tabview::Mood::Good => 1,
        tabview::Mood::Idle => 0,
    }
}

fn stronger_mood(a: tabview::Mood, b: tabview::Mood) -> tabview::Mood {
    if mood_rank(b) > mood_rank(a) {
        b
    } else {
        a
    }
}

pub(crate) fn set_pane_mood(state: &Rc<RefCell<State>>, tab_id: usize, pid: i32, mood: tabview::Mood) {
    PANE_MOODS.with(|m| m.borrow_mut().insert((tab_id, pid), mood));
    refresh_tab_mood(state, tab_id);
}

fn refresh_tab_mood(state: &Rc<RefCell<State>>, tab_id: usize) {
    let (sv, pids) = {
        let s = state.borrow();
        let sv = s.strip_view.clone();
        let pids: Vec<i32> = match s.tabs.iter().find(|t| t.id == tab_id) {
            Some(t) => t.panes.terms().iter().map(|t| t.pid()).collect(),
            None => return,
        };
        (sv, pids)
    };
    let mut best = tabview::Mood::Idle;
    PANE_MOODS.with(|m| {
        let map = m.borrow();
        for pid in &pids {
            if let Some(mood) = map.get(&(tab_id, *pid)) {
                best = stronger_mood(best, *mood);
            }
        }
    });
    sv.set_mood(tab_id, best);
}

fn sync_hud_cwd(state: &Rc<RefCell<State>>) {
    let (hud, term) = {
        let s = state.borrow();
        let hud = s.hud.clone();
        let term = active_tab(&s).map(|t| t.panes.active());
        (hud, term)
    };
    let cwd = term.and_then(|t| t.cwd());
    hud.set_cwd(cwd.as_deref());
}

fn find_tab_index(state: &State, id: usize) -> Option<usize> {
    state.tabs.iter().position(|t| t.id == id)
}

/// How much of the window a person sees.
fn window_rest(state: &Rc<RefCell<State>>) -> crate::timers::Rest {
    let s = state.borrow();
    let hidden = match &s.sky {
        Some(sky) => sky.is_suspended(),
        None => s.window.is_suspended(),
    };
    if hidden {
        crate::timers::Rest::Hidden
    } else if s.window.is_active() {
        crate::timers::Rest::Front
    } else {
        crate::timers::Rest::Back
    }
}

fn update_tab_strip(state: &mut State) {
    let wanted = state.cfg.top_row != "tabs" || state.tabs.len() > 1;
    state.strip.set_visible(wanted && !state.zen.get());
}

fn set_active_tab(state: &mut State, id: usize) {
    if find_tab_index(state, id).is_none() {
        return;
    }
    state.active_id = id;
    state.strip_view.set_active(id);
    let name = format!("tab-{}", id);
    state.stack.set_visible_child_name(&name);
}

fn switch_to_tab(state: &Rc<RefCell<State>>, id: usize) {
    {
        let mut st = state.borrow_mut();
        set_active_tab(&mut st, id);
    }
    sync_hud_cwd(state);
}

fn remove_tab(state: &Rc<RefCell<State>>, id: usize, end_shells: bool) {
    logglue::closing(state, id);
    let mut close_window = false;
    {
        let mut st = state.borrow_mut();
        let idx = match find_tab_index(&st, id) {
            Some(i) => i,
            None => return,
        };
        let tab = st.tabs.remove(idx);
        st.strip_view.remove(id);
        let name = format!("tab-{}", id);
        if end_shells {
            for t in tab.panes.terms().iter() {
                t.close();
            }
        }
        if let Some(child) = st.stack.child_by_name(&name) {
            st.stack.remove(&child);
        }
        if st.tabs.is_empty() {
            close_window = true;
        } else {
            if st.active_id == id {
                let new_idx = if idx < st.tabs.len() { idx } else { st.tabs.len() - 1 };
                let new_id = st.tabs[new_idx].id;
                set_active_tab(&mut st, new_id);
            }
            update_tab_strip(&mut st);
        }
    }
    if close_window {
        let w = state.borrow().window.clone();
        w.close();
        return;
    }
    sync_hud_cwd(state);
    sync_focus_margin(state);
}

fn close_tab_by_id(state: &Rc<RefCell<State>>, id: usize) {
    paneglue::remember_closed(state, id);
    remove_tab(state, id, true);
}

fn drop_tab(state: &Rc<RefCell<State>>, id: usize) {
    remove_tab(state, id, false);
}

fn make_term(
    state: &Rc<RefCell<State>>,
    cwd: Option<&str>,
    exec: Option<&str>,
) -> Rc<Term> {
    make_term_restored(state, cwd, exec, None, None, None)
}

fn make_term_restored(
    state: &Rc<RefCell<State>>,
    cwd: Option<&str>,
    exec: Option<&str>,
    pre_text: Option<&str>,
    banner: Option<&str>,
    held: Option<Held>,
) -> Rc<Term> {
    let (theme, engine, cfg) = {
        let st = state.borrow();
        (st.theme, st.engine.clone(), st.cfg.clone())
    };
    let term = Term::new(&cfg, theme, engine);
    term.apply_theme(theme);
    colourglue::dress(state, &term, exec);
    if let Some(text) = pre_text {
        if !text.is_empty() {
            let b = if held.is_some() { "still running" } else { banner.unwrap_or("") };
            term.feed_restored(text, b);
        }
    }
    let adopted = held.is_some_and(|(pid, fd)| term.adopt(pid, fd));
    if !adopted {
        term.spawn(cwd, exec);
    }
    if state.borrow().input_locked.get() {
        term.set_input_enabled(false);
    }
    term
}

fn wire_term(state: &Rc<RefCell<State>>, term: &Rc<Term>) {
    logglue::wire(state, term);
    {
        let st = state.clone();
        let weak_term: Weak<Term> = Rc::downgrade(term);
        let sky = state.borrow().sky.clone();
        let reactive = state.borrow().reactive;
        term.connect_activity(move |act| {
 crate::crash::guard("activity", || {
            if !reactive {
                return;
            }
            if let Some(s) = &sky {
                match act {
                    Activity::Key => {
                        s.add_energy(0.08);
                        if let Some(t) = weak_term.upgrade() {
                            if let Some((x, y)) = t.cursor_norm() {
                                s.ripple(x, y, 1.0);
                            }
                        }
                    }
                    Activity::Output => s.add_energy(0.02),
                    Activity::Bell => s.add_energy(0.12),
                }
            }
            let _ = &st;
        });
});
    }

    {
        let st = state.clone();
        let term_w = Rc::downgrade(term);
        term.connect_exited(move || {
 crate::crash::guard("exited", || {
            let Some(term_c) = term_w.upgrade() else { return; };
            // The shell of a pane that is closed already: the other pane of the tab stays.
            let Some(panes_c) = panes::home_of(&term_c) else {
                return;
            };
            if !panes_c.terms().iter().any(|t| Rc::ptr_eq(t, &term_c)) {
                return;
            }
            if panes_c.len() <= 1 {
                close_tab_by_id(&st, panes_c.tab_id());
            } else {
                paneglue::remember_pane(&st, &panes_c, &term_c);
                panes_c.remove(&term_c);
            }
        });
});
    }

    {
        let st = state.clone();
        term.connect_risk(move |text| {
 crate::crash::guard("risk", || {
            toast(&st, text, 6000);
        });
});
    }

    {
        let st = state.clone();
        term.connect_shell(move |ev| {
 crate::crash::guard("shell", || {
            if let ShellEv::End(_) = ev {
                let s = st.borrow();
                s.cmds_seen.set(s.cmds_seen.get() + 1);
            }
        });
});
    }

    {
        let st = state.clone();
        let term_w = Rc::downgrade(term);
        term.connect_shell(move |ev| {
 crate::crash::guard("shell", || {
            let Some(term_c) = term_w.upgrade() else { return; };
            flow::on_shell(&st, &term_c, ev);
        });
});
    }

    {
        let st = state.clone();
        let term_w = Rc::downgrade(term);
        term.connect_shell(move |ev| {
 crate::crash::guard("shell", || {
            let Some(term_c) = term_w.upgrade() else { return; };
            let pid = term_c.pid();
            match ev {
                ShellEv::Start(rec) => {
                    let st2 = st.clone();
                    let term_w = Rc::downgrade(&term_c);
                    let n = rec.n;
                    crate::timers::timeout_add_local_once(Duration::from_millis(700), move || {
                        if let Some(t) = term_w.upgrade() {
                            if t.log().running().map(|r| r.n) == Some(n) {
                                if let Some(panes_c) = panes::home_of(&t) {
                                    set_pane_mood(
                                        &st2,
                                        panes_c.tab_id(),
                                        pid,
                                        tabview::Mood::Running { frac: None },
                                    );
                                }
                            }
                        }
                    });
                }
                ShellEv::End(rec) => {
                    let Some(panes_c) = panes::home_of(&term_c) else {
                        return;
                    };
                    let tab_id = panes_c.tab_id();
                    let exit = rec.exit.unwrap_or(-1);
                    let (active, window_active, tab_no) = {
                        let s = st.borrow();
                        let active = active_tab(&s).map(|t| t.id == tab_id).unwrap_or(false);
                        let window_active = s.window.is_active();
                        let tab_no = s
                            .tabs
                            .iter()
                            .position(|t| t.id == tab_id)
                            .map(|i| i + 1)
                            .unwrap_or(0);
                        (active, window_active, tab_no)
                    };
                    let mood = if exit == 0 {
                        if rec.ms >= 5000 || !active {
                            tabview::Mood::Good
                        } else {
                            tabview::Mood::Idle
                        }
                    } else if exit == 130 || exit == 143 {
                        tabview::Mood::Idle
                    } else {
                        tabview::Mood::Bad
                    };
                    set_pane_mood(&st, tab_id, pid, mood);
                    if !(active && window_active) && (rec.ms >= 3000 || exit != 0) && tab_no > 0 {
                        let name = command_name(&rec.line);
                        let ok = exit == 0;
                        let text = end_words(tab_no, &name, ok);
                        let window = st.borrow().window.clone();
                        a11y::say(&window, &text, !ok);
                    }
                }
                ShellEv::Prompt => {}
            }
        });
});
    }

    {
        let st = state.clone();
        let term_w = Rc::downgrade(term);
        term.connect_activity(move |act| {
 crate::crash::guard("activity", || {
            if let Activity::Bell = act {
                let Some(term_c) = term_w.upgrade() else { return; };
                let Some(panes_c) = panes::home_of(&term_c) else {
                    return;
                };
                let tab_id = panes_c.tab_id();
                let active = {
                    let s = st.borrow();
                    active_tab(&s).map(|t| t.id == tab_id).unwrap_or(false)
                };
                if !active {
                    set_pane_mood(&st, tab_id, term_c.pid(), tabview::Mood::Bell);
                }
            }
        });
});
    }

    {
        let st = state.clone();
        term.connect_intent(move |name, query| {
 crate::crash::guard("intent", || {
            if name != "shortcuts" {
                return;
            }
            let (w, h, ov, learned) = {
                let s = st.borrow();
                let ov = s.keys_overlay.clone();
                let learned = s.coach.learned();
                (s.window.width(), s.window.height(), ov, learned)
            };
            if !ov.is_open() {
                ov.set_learned(&learned);
                ov.open(w, h);
            }
            ov.set_filter(query);
        });
});
    }

    {
        let term_w = Rc::downgrade(term);
        let focus = gtk4::EventControllerFocus::new();
        focus.connect_enter(move |_| {
 crate::crash::guard("enter", || {
            if let Some(term_c) = term_w.upgrade() {
                if let Some(p) = panes::home_of(&term_c) {
                    p.set_active(&term_c);
                }
            }
        });
});
        term.widget().add_controller(focus);
    }

    copymouse::wire(state, term);
    views::wire_term_pointer(state, term);
    if state.borrow().cfg.sticky {
        extras::wire_sticky(state, term);
    }
    colourglue::wire(state, term);
    proglue::wire(state, term);
}

fn add_tab(
    state: &Rc<RefCell<State>>,
    cwd: Option<&str>,
    exec: Option<&str>,
) -> usize {
    add_tab_restored(state, cwd, exec, None, None, None)
}

/// Room around the text, inside the 10 px that the window has. On Omarchy 14 px in all, as its terminals have.
fn page_margin() -> i32 {
    if omarchy::here() { 4 } else { 10 }
}

fn show_as_tab(state: &Rc<RefCell<State>>, term: &Rc<Term>) -> usize {
    let panes = PaneTree::new(term.clone());

    let id = {
        let mut st = state.borrow_mut();
        let id = st.next_id;
        st.next_id += 1;
        id
    };
    panes.set_tab_id(id);
    let (dim_panes, pane_titles) = {
        let s = state.borrow();
        (s.cfg.dim_panes, s.cfg.pane_titles)
    };
    panes.set_look(dim_panes, pane_titles);

    let page = panes.widget();
    page.add_css_class("term-page");
    let margin = page_margin();
    page.set_margin_top(margin);
    page.set_margin_bottom(margin);
    page.set_margin_start(margin);
    page.set_margin_end(margin);
    page.set_hexpand(true);
    page.set_vexpand(true);

    let page_name = format!("tab-{}", id);

    {
        let mut st = state.borrow_mut();
        st.stack.add_named(&page, Some(&page_name));
        st.tabs.push(Tab {
            id,
            panes: panes.clone(),
            title: "shell".to_string(),
            name: None,
        });
        update_tab_strip(&mut st);
        set_active_tab(&mut st, id);
    }
    {
        let sv = state.borrow().strip_view.clone();
        sv.add(id, "shell");
        sv.set_active(id);
        let ssh_color = if term.ghost().is_remote() {
            Some(state.borrow().theme.accent.to_string())
        } else {
            None
        };
        sv.set_ssh(id, ssh_color.as_deref());
    }
    sync_hud_cwd(state);
    sync_focus_margin(state);

    id
}

fn add_tab_restored(
    state: &Rc<RefCell<State>>,
    cwd: Option<&str>,
    exec: Option<&str>,
    pre_text: Option<&str>,
    banner: Option<&str>,
    held: Option<Held>,
) -> usize {
    let term = make_term_restored(state, cwd, exec, pre_text, banner, held);
    let id = show_as_tab(state, &term);
    wire_term(state, &term);
    id
}

fn with_theme(cfg: &config::Config, name: &str) -> config::Config {
    let mut c = cfg.clone();
    c.theme = name.to_string();
    c
}

fn retheme(state: &Rc<RefCell<State>>, next: &'static Theme, save: bool) {
    let (hud, topbar, sshpick, sky, css, frame, terms, omni, askbar, keys_overlay, stars, settings, lens, font, extras) = {
        let mut st = state.borrow_mut();
        st.theme = next;
        let terms: Vec<Rc<Term>> = st
            .tabs
            .iter()
            .flat_map(|t| t.panes.terms())
            .collect();
        (
            st.hud.clone(),
            st.topbar.clone(),
            st.sshpick.clone(),
            st.sky.clone(),
            st.css.clone(),
            st.frame.clone(),
            terms,
            st.omni.clone(),
            st.askbar.clone(),
            st.keys_overlay.clone(),
            st.stars.clone(),
            st.settings.clone(),
            st.lens.clone(),
            st.cfg.font.clone(),
            st.extras.clone(),
        )
    };
    omarchy::show(next);
    widgets_dark(!omarchy::look(next).is_some_and(|l| l.paper));
    hud.set_theme(next);
    topbar.set_theme(next);
    sshpick.set_accent(next.accent);
    frame.set_accent(next.accent);
    if let Some(s) = &sky {
        // The desktop changes at once, so a followed theme does too: the wheel goes on in the new colours.
        s.set_theme(next, next.name != omarchy::SKY);
    }
    for term in terms {
        term.apply_theme(next);
    }
    apply_css(&css, next);
    omni.set_accent(next.accent);
    askbar.set_accent(next.accent);
    keys_overlay.set_accent(next.accent);
    stars.view.set_colors(next.accent, next.accent);
    settings.set_accent(next.accent);
    lens.set_colors(next.accent, &font);
    kolamglue::recolor(state);
    extras.pop.set_colors(next.accent, next.fg, 13.0);
    extras.grab.set_accent(next.accent);
    {
        let sv = state.borrow().strip_view.clone();
        sv.set_accent(next.accent, next.fg);
    }
    if save {
        let updated = {
            let s = state.borrow();
            Rc::new(with_theme(&s.cfg, next.name))
        };
        state.borrow_mut().cfg = updated;
        config::save_theme(next.name);
    }
    colourglue::set_accent(next.accent);
}

fn next_theme(state: &Rc<RefCell<State>>) {
    let next = {
        let st = state.borrow();
        themes::next(st.theme.name)
    };
    retheme(state, next, true);
}

fn apply_theme_by_name(state: &Rc<RefCell<State>>, name: &str, save: bool) {
    let next = themes::get(name);
    retheme(state, next, save);
}

fn set_theme_by_name(state: &Rc<RefCell<State>>, name: &str) {
    apply_theme_by_name(state, name, true);
}

// ------------------------------------------------------------------ actions

fn action_new_tab(state: &Rc<RefCell<State>>) {
    println!("ACTION new_tab");
    let (cwd, far, keep_profile) = {
        let s = state.borrow();
        match active_tab(&*s) {
            Some(t) => {
                let term = t.panes.active();
                (
                    term.base_dir(),
                    remoteglue::far_line(&term),
                    s.cfg.tab_keeps_profile,
                )
            }
            None => (None, None, false),
        }
    };
    if keep_profile {
        if let Some(term) = active_term(state) {
            colourglue::next_like(&term);
        }
    }
    let id = add_tab(state, cwd.as_deref(), None);
    let new_term = {
        let s = state.borrow();
        s.tabs.iter().find(|t| t.id == id).map(|t| t.panes.active())
    };
    if let Some(term) = new_term {
        remoteglue::carry(far, &term);
    }
    colourglue::sync_sky(state);
}

fn action_close_tab(state: &Rc<RefCell<State>>) {
    println!("ACTION close_tab");
    let (id, terms) = {
        let s = state.borrow();
        let id = s.active_id;
        let terms = match find_tab_index(&s, id) {
            Some(i) => s.tabs[i].panes.terms(),
            None => Vec::new(),
        };
        (id, terms)
    };
    let key = format!("tab:{}", id);
    if !close_guard(state, key, &terms) {
        return;
    }
    close_tab_by_id(state, id);
}

fn action_close_pane(state: &Rc<RefCell<State>>) {
    println!("ACTION close_pane");
    let (panes, term, tab_id) = {
        let s = state.borrow();
        match active_tab(&s) {
            Some(t) => (t.panes.clone(), t.panes.active(), t.id),
            None => return,
        }
    };
    let key = format!("pane:{}", term.pid());
    if !close_guard(state, key, &[term.clone()]) {
        return;
    }
    if panes.len() <= 1 {
        close_tab_by_id(state, tab_id);
    } else {
        paneglue::remember_pane(state, &panes, &term);
        panes.remove(&term);
    }
}

fn action_quit(state: &Rc<RefCell<State>>) {
    println!("ACTION quit");
    let terms = all_terms(state);
    if !close_guard(state, "window".to_string(), &terms) {
        return;
    }
    if owns_session(state) {
        save_session(state);
    }
    state.borrow().close_guard_skip.set(true);
    let w = state.borrow().window.clone();
    w.close();
}

fn action_next_tab(state: &Rc<RefCell<State>>) {
    println!("ACTION next_tab");
    {
        let mut s = state.borrow_mut();
        if !s.tabs.is_empty() {
            let idx = s.tabs.iter().position(|t| t.id == s.active_id).unwrap_or(0);
            let next = (idx + 1) % s.tabs.len();
            let id = s.tabs[next].id;
            set_active_tab(&mut s, id);
        }
    }
    sync_hud_cwd(state);
}

fn action_prev_tab(state: &Rc<RefCell<State>>) {
    println!("ACTION prev_tab");
    {
        let mut s = state.borrow_mut();
        if !s.tabs.is_empty() {
            let idx = s.tabs.iter().position(|t| t.id == s.active_id).unwrap_or(0);
            let prev = if idx == 0 { s.tabs.len() - 1 } else { idx - 1 };
            let id = s.tabs[prev].id;
            set_active_tab(&mut s, id);
        }
    }
    sync_hud_cwd(state);
}

fn action_goto_tab(state: &Rc<RefCell<State>>, n: usize) {
    println!("ACTION goto_tab");
    {
        let mut s = state.borrow_mut();
        if n >= 1 && n <= s.tabs.len() {
            let id = s.tabs[n - 1].id;
            set_active_tab(&mut s, id);
        }
    }
    sync_hud_cwd(state);
}

fn action_copy(state: &Rc<RefCell<State>>) {
    println!("ACTION copy");
    let s = state.borrow();
    if let Some(t) = active_tab(&*s) {
        t.panes.active().copy();
    }
}

fn action_paste(state: &Rc<RefCell<State>>) {
    println!("ACTION paste");
    let s = state.borrow();
    if let Some(t) = active_tab(&*s) {
        t.panes.active().paste();
    }
}

fn action_zoom_in(state: &Rc<RefCell<State>>) {
    println!("ACTION zoom_in");
    let mut s = state.borrow_mut();
    s.font_scale = (s.font_scale + 0.1).clamp(0.5, 3.0);
    if let Some(t) = active_tab(&*s) {
        for term in t.panes.terms() {
            term.zoom(0.1);
        }
    }
}

fn action_zoom_out(state: &Rc<RefCell<State>>) {
    println!("ACTION zoom_out");
    let mut s = state.borrow_mut();
    s.font_scale = (s.font_scale - 0.1).clamp(0.5, 3.0);
    if let Some(t) = active_tab(&*s) {
        for term in t.panes.terms() {
            term.zoom(-0.1);
        }
    }
}

fn action_zoom_reset(state: &Rc<RefCell<State>>) {
    println!("ACTION zoom_reset");
    let mut s = state.borrow_mut();
    let target = s.cfg.font_scale.clamp(0.5, 3.0);
    s.font_scale = target;
    if let Some(t) = active_tab(&*s) {
        for term in t.panes.terms() {
            term.zoom_reset();
        }
    }
}

thread_local! {
    /// The sky before Kolam mode, to go back to.
    static BEFORE_KOLAM: RefCell<Option<String>> = const { RefCell::new(None) };
}

/// The sky to show after Kolam mode is switched off, or on.
/// When the current sky is kolam, go back to the remembered sky if it is
/// not kolam itself, else to ursid. Any other sky switches to kolam.
fn sky_after_kolam(now: &str, before: Option<String>) -> String {
    if is_kolam(now) {
        match before {
            Some(b) if !is_kolam(&b) => b,
            _ => "ursid".to_string(),
        }
    } else if omarchy::live().is_some() {
        omarchy::SKY.to_string()
    } else {
        "kolam".to_string()
    }
}

/// The kolam in its own colours or in those of the desktop theme.
pub(crate) fn is_kolam(sky: &str) -> bool {
    sky == "kolam" || sky == omarchy::SKY
}

/// Kolam mode on, or back to the sky that was there before.
fn action_kolam(state: &Rc<RefCell<State>>) {
    let now = state.borrow().theme.name;
    let before = BEFORE_KOLAM.with(|b| b.borrow_mut().take());
    let next = sky_after_kolam(now, before);
    if !is_kolam(now) {
        BEFORE_KOLAM.with(|b| *b.borrow_mut() = Some(now.to_string()));
    }
    set_theme_by_name(state, &next);
    let text = if is_kolam(&next) { "KOLAM" } else { "KOLAM OFF" };
    toast(state, text, 1600);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args(line: &[&str]) -> Opts {
        parse_args(line.iter().map(|s| s.to_string()))
    }

    #[test]
    fn options_as_launch_scripts_give_them() {
        // omarchy-launch-terminal and xdg-terminal-exec, with the X-TerminalArg* keys of the desktop entry.
        let o = args(&["--working-directory=/tmp/a b", "--app-id=org.omarchy.btop", "--title=B=1", "-e", "sh", "-c", "x --theme y"]);
        assert_eq!(o.cwd.as_deref(), Some("/tmp/a b"));
        assert_eq!(o.app_id.as_deref(), Some("org.omarchy.btop"));
        assert_eq!(o.title.as_deref(), Some("B=1"));
        assert_eq!(o.command, ["sh", "-c", "x --theme y"], "everything after -e belongs to the program");
        assert_eq!(o.theme, None);
        let o = args(&["--class", "a.b", "--theme", "sky", "htop", "--tree"]);
        assert_eq!((o.app_id.as_deref(), o.theme.as_deref()), (Some("a.b"), Some("sky")));
        assert_eq!(o.command, ["htop", "--tree"]);
        assert!(args(&["-e"]).command.is_empty());
        assert_eq!(args(&["--omarchy"]).omarchy.as_deref(), Some(""));
        assert_eq!(args(&["--omarchy", "on"]).omarchy.as_deref(), Some("on"));
    }

    #[test]
    fn workspace_option_takes_both_spellings() {
        assert_eq!(args(&["--workspace", "my work"]).workspace.as_deref(), Some("my work"));
        assert_eq!(args(&["--workspace=my work"]).workspace.as_deref(), Some("my work"));
        assert_eq!(args(&["--workspace="]).workspace, None);
        assert_eq!(args(&["--take", "1234:7"]).take.as_deref(), Some("1234:7"));
        assert_eq!(args(&["--take=1234:7"]).take.as_deref(), Some("1234:7"));
    }

    #[test]
    fn profile_and_colour_options() {
        assert_eq!(args(&["--profile", "Work"]).profile.as_deref(), Some("Work"));
        assert_eq!(args(&["--profile=Work"]).profile.as_deref(), Some("Work"));
        let o = args(&["--import-colours", "a", "b"]);
        assert_eq!(o.import_colours, Some(vec!["a".to_string(), "b".to_string()]));
        assert_eq!(args(&["--import-colours"]).import_colours, Some(Vec::new()));
    }

    #[test]
    fn words_of_a_program_reach_it_unchanged() {
        let words = ["printf", "%s|", "two words", "it's", "$HOME", "a\\nb", ""].map(String::from);
        let out = std::process::Command::new("/bin/sh").args(["-c", &exec_line(&words)]).output().expect("sh");
        assert_eq!(String::from_utf8_lossy(&out.stdout), "two words|it's|$HOME|a\\nb||");
    }

    /// Every key of the table leads to an action that `run_action` knows, or it does nothing. Voice was missing.
    #[test]
    fn the_key_of_voice_works() {
        assert!(is_supported("voice"));
        assert!(!is_supported("no-such-action"));
    }

    #[test]
    fn quick_option_parses() {
        assert!(args(&["--quick"]).quick);
        assert!(!args(&[]).quick);
    }

    #[test]
    fn sky_after_kolam_cases() {
        assert_eq!(sky_after_kolam("kolam", Some("sky".to_string())), "sky");
        assert_eq!(sky_after_kolam("kolam", None), "ursid");
        assert_eq!(sky_after_kolam("kolam", Some("kolam".to_string())), "ursid");
        assert_eq!(sky_after_kolam("sky", Some("ember".to_string())), "kolam");
    }

    #[test]
    fn start_is_over_cases() {
        let ms = Duration::from_millis;
        assert!(!start_is_over(ms(500), None));
        assert!(!start_is_over(ms(500), Some(3)));
        assert!(start_is_over(ms(1000), None));
        assert!(!start_is_over(ms(1000), Some(0)));
        assert!(start_is_over(ms(1000), Some(1)));
        assert!(start_is_over(Duration::from_secs(15), Some(0)));
        assert!(start_is_over(Duration::from_secs(16), Some(0)));
    }

    #[test]
    fn end_words_cases() {
        assert_eq!(end_words(2, "build", false), "Tab 2, build: failed");
        assert_eq!(end_words(2, "build", true), "Tab 2, build: done");
        assert_eq!(command_name("cargo build --release"), "cargo");
        assert_eq!(command_name("  "), "command");
    }

    #[test]
    fn asks_again_cases() {
        assert!(asks_again("RM -RF IS DANGEROUS  \u{00b7}  PRESS AGAIN TO RUN"));
        assert!(asks_again("paste again to go on"));
        assert!(!asks_again("ZEN OFF"));
        assert!(!asks_again("BROADCAST OFF"));
    }

    #[test]
    fn with_theme_matches_reload_diff() {
        let c = config::Config::default();
        let a = with_theme(&c, "aurora");
        let b = with_theme(&c, "aurora");
        assert!(reload::config_diff(&a, &b).is_empty());
        assert_eq!(reload::config_diff(&c, &a), vec!["theme"]);
    }
}

fn action_next_sky(state: &Rc<RefCell<State>>) {
    println!("ACTION next_sky");
    next_theme(state);
}

fn zen_key_text() -> String {
    let mac = crate::os::is_mac();
    keymap::pretty(&keymap::first_key("zen", mac), mac).to_uppercase()
}

fn split_key_text() -> String {
    let mac = crate::os::is_mac();
    keymap::pretty(&keymap::first_key("split-right", mac), mac).to_uppercase()
}

fn action_zen(state: &Rc<RefCell<State>>) {
    println!("ACTION zen");
    let entering = !state.borrow().zen.get();
    if entering {
        {
            let s = state.borrow();
            let shown = s.hud.is_shown();
            s.zen.set(true);
            s.zen_hud_was_on.set(shown);
            s.strip.set_visible(false);
            if shown {
                s.hud.set_shown(false);
            }
        }
        let key = zen_key_text();
        toast(state, &format!("ZEN  \u{00b7}  {} TO LEAVE", key), 3000);
        sync_findbar_margin(state);
        sync_focus_margin(state);
        sync_frame_room(state);
    } else {
        {
            let mut s = state.borrow_mut();
            s.zen.set(false);
            let was_on = s.zen_hud_was_on.get();
            s.zen_hud_was_on.set(false);
            update_tab_strip(&mut *s);
            let hidden_by_focus = s.focus_hud_hidden.get();
            if was_on && !hidden_by_focus {
                s.hud.set_shown(true);
            }
        }
        toast(state, "ZEN OFF", 2000);
        sync_findbar_margin(state);
        sync_focus_margin(state);
        sync_frame_room(state);
    }
}

fn action_broadcast(state: &Rc<RefCell<State>>) {
    println!("ACTION broadcast");
    let (panes, n) = {
        let s = state.borrow();
        match active_tab(&s) {
            Some(t) => (t.panes.clone(), t.panes.len()),
            None => return,
        }
    };
    if n < 2 {
        let key = split_key_text();
        toast(
            state,
            &format!("BROADCAST NEEDS 2 PANES  \u{00b7}  {}", key),
            2500,
        );
        return;
    }
    let on = !panes.broadcast();
    panes.set_broadcast(on);
    if on {
        toast(
            state,
            &format!("\u{25c9} BROADCAST ON  \u{00b7}  {} PANES", n),
            2500,
        );
    } else {
        toast(state, "BROADCAST OFF", 2000);
    }
}

fn action_fullscreen(state: &Rc<RefCell<State>>) {
    println!("ACTION fullscreen");
    let w = state.borrow().window.clone();
    if w.is_fullscreen() {
        w.unfullscreen();
    } else {
        w.fullscreen();
    }
}

fn action_select_all(state: &Rc<RefCell<State>>) {
    println!("ACTION select_all");
    let term = {
        let s = state.borrow();
        active_tab(&*s).map(|t| t.panes.active())
    };
    let Some(term) = term else {
        return;
    };
    let (first, last) = crate::term::rows_total(term.widget());
    if last - first > copymode::LONG_ROWS as f64 {
        textglue::select_everything(state);
    } else {
        term.select_all();
    }
}

fn row_works(id: &str) -> bool {
    is_supported(id)
        || (crate::os::is_mac()
            && matches!(id, "word-move" | "line-move" | "word-delete" | "line-delete"))
}

fn is_supported(id: &str) -> bool {
    matches!(
        id,
        "shortcuts"
            | "palette"
            | "focus-start-15"
            | "focus-start-25"
            | "focus-start-45"
            | "focus-break"
            | "focus-extend"
            | "focus-pause"
            | "focus-stop"
            | "focus-jot"
            | "new-tab"
            | "close-pane"
            | "next-tab"
            | "prev-tab"
            | "goto-tab"
            | "copy"
            | "paste"
            | "select-all"
            | "zoom-in"
            | "zoom-out"
            | "zoom-reset"
            | "next-sky"
            | "fullscreen"
            | "toggle-hud"
            | "zen"
            | "broadcast"
            | "ghost-accept"
            | "ghost-word"
            | "ghost-hide"
            | "plain-english"
            | "resolve"
            | "split-right"
            | "split-down"
            | "next-pane"
            | "prev-pane"
            | "find"
            | "ask-ai"
            | "explain"
            | "ssh"
            | "teach-shell"
            | "new-window"
            | "open-link"
            | "quit"
            | "starmap"
            | "kolam-day"
            | "kolam"
            | "cmd-prev"
            | "cmd-next"
            | "copy-output"
            | "peek"
            | "settings"
            | "grab"
            | "copy-mode"
            | "complete"
            | "postcard"
            | "rename-tab"
            | "voice"
            | "lens"
            | "save-snippet"
            | "update"
            | "colours"
            | "profiles"
    ) || paneglue::is_mine(id)
        || windowglue::is_mine(id)
        || outglue::is_mine(id)
        || logglue::is_mine(id)
        || areas::is_mine(id)
}

// Coach tip after an action. If the action itself raised a toast (zen,
// broadcast, close guard) the tip waits 1.6 s so the two do not fight.
fn coach_after(state: &Rc<RefCell<State>>, id: &str, via: coach::Via) {
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let tip = {
        let mut s = state.borrow_mut();
        let mac = crate::os::is_mac();
        s.coach.on_action(id, via, mac, now)
    };
    let tip = match tip {
        Some(t) => t,
        None => return,
    };
    let busy = {
        let s = state.borrow();
        let cur = s.toast_source.take();
        let busy = cur.is_some();
        s.toast_source.set(cur);
        busy
    };
    if !busy {
        toast(state, &tip, 3500);
        return;
    }
    let (src, st) = {
        let s = state.borrow();
        (s.toast_source.clone(), state.clone())
    };
    if let Some(old) = src.take() {
        old.stop();
    }
    let src_c = src.clone();
    let id = crate::timers::timeout_add_local_once(Duration::from_millis(1600), move || {
        src_c.set(None);
        toast(&st, &tip, 3500);
    });
    src.set(Some(id));
}

fn run_action(
    state: &Rc<RefCell<State>>,
    id: &str,
    digit: Option<usize>,
    via: coach::Via,
) -> bool {
    if let Some(text) = id.strip_prefix("focus-jot:") {
        focus_jot_text(state, text);
        return true;
    }
    if textglue::copy_action(state, id) {
        return true;
    }
    if colourglue::run(state, id) {
        coach_after(state, id, via);
        return true;
    }
    let ran = run_action_inner(state, id, digit);
    if ran {
        coach_after(state, id, via);
    }
    ran
}

fn run_action_inner(
    state: &Rc<RefCell<State>>,
    id: &str,
    digit: Option<usize>,
) -> bool {
    match id {
        "focus-start-15" => {
            focus_action_start(state, 15.0);
            true
        }
        "focus-start-25" => {
            focus_action_start(state, 25.0);
            true
        }
        "focus-start-45" => {
            focus_action_start(state, 45.0);
            true
        }
        "focus-break" => {
            focus_action_break(state);
            true
        }
        "focus-extend" => {
            focus_action_extend(state);
            true
        }
        "focus-pause" => {
            focus_action_pause(state);
            true
        }
        "focus-stop" => {
            focus_action_stop(state);
            true
        }
        "focus-jot" => {
            focus_jot_prompt(state);
            true
        }
        "shortcuts" => {
            let (w, h, ov, learned) = {
                let s = state.borrow();
                let ov = s.keys_overlay.clone();
                let learned = s.coach.learned();
                (s.window.width(), s.window.height(), ov, learned)
            };
            if !ov.is_open() {
                ov.set_learned(&learned);
            }
            ov.toggle(w, h);
            true
        }
        "palette" => {
            let one_bar = state.borrow().cfg.one_bar;
            if one_bar {
                views::toggle_bar(state);
            } else {
                let (w, h, ov, learned) = {
                    let s = state.borrow();
                    let ov = s.keys_overlay.clone();
                    let learned = s.coach.learned();
                    (s.window.width(), s.window.height(), ov, learned)
                };
                if ov.is_open() {
                    ov.close();
                } else {
                    ov.set_learned(&learned);
                    ov.open(w, h);
                    ov.set_filter("");
                }
            }
            true
        }
        "new-tab" => {
            action_new_tab(state);
            true
        }
        "close-pane" => {
            action_close_pane(state);
            true
        }
        "next-tab" => {
            action_next_tab(state);
            true
        }
        "prev-tab" => {
            action_prev_tab(state);
            true
        }
        "goto-tab" => {
            if let Some(n) = digit {
                action_goto_tab(state, n);
            }
            true
        }
        "copy" => {
            action_copy(state);
            true
        }
        "paste" => {
            action_paste(state);
            true
        }
        "select-all" => {
            action_select_all(state);
            true
        }
        "zoom-in" => {
            action_zoom_in(state);
            true
        }
        "zoom-out" => {
            action_zoom_out(state);
            true
        }
        "zoom-reset" => {
            action_zoom_reset(state);
            true
        }
        "next-sky" => {
            action_next_sky(state);
            true
        }
        "fullscreen" => {
            action_fullscreen(state);
            true
        }
        "toggle-hud" => {
            if state.borrow().zen.get() {
                action_zen(state);
            } else {
                let hud = { state.borrow().hud.clone() };
                hud.set_shown(!hud.is_shown());
                sync_findbar_margin(state);
                sync_frame_room(state);
            }
            true
        }
        "zen" => {
            action_zen(state);
            true
        }
        "broadcast" => {
            action_broadcast(state);
            true
        }
        "ghost-accept" => {
            ghost_key(state, "Tab");
            true
        }
        "ghost-word" => {
            ghost_key(state, "CtrlRight");
            true
        }
        "ghost-hide" => {
            ghost_key(state, "Esc");
            true
        }
        "split-right" => {
            action_split(state, true);
            true
        }
        "split-down" => {
            action_split(state, false);
            true
        }
        "next-pane" => {
            action_next_pane(state, 1);
            true
        }
        "prev-pane" => {
            action_next_pane(state, -1);
            true
        }
        "find" => {
            action_find(state);
            true
        }
        "ask-ai" => {
            action_ask_ai(state);
            true
        }
        "explain" => {
            action_explain(state);
            true
        }
        "ssh" => {
            action_ssh(state);
            true
        }
        "teach-shell" => {
            remoteglue::teach(state);
            true
        }
        "new-window" => {
            action_new_window(state);
            true
        }
        "open-link" => {
            action_open_link(state);
            true
        }
        "quit" => {
            action_quit(state);
            true
        }
        "kolam" => {
            action_kolam(state);
            true
        }
        "kolam-day" => {
            kolamglue::toggle(state);
            true
        }
        "starmap" => {
            views::toggle(state);
            true
        }
        "cmd-prev" => {
            action_jump_command(state, -1);
            true
        }
        "cmd-next" => {
            action_jump_command(state, 1);
            true
        }
        "copy-output" => {
            action_copy_output(state);
            true
        }
        "voice" => {
            action_voice(state);
            true
        }
        "peek" => {
            views::peek_action(state);
            true
        }
        "settings" => {
            extras::toggle_settings(state);
            true
        }
        "grab" => {
            extras::grab_start(state);
            true
        }
        "copy-mode" => {
            textglue::copy_start(state);
            true
        }
        "complete" => {
            extras::complete_open(state);
            true
        }
        "postcard" => {
            extras::postcard(state);
            true
        }
        "rename-tab" => {
            let (sv, id) = {
                let s = state.borrow();
                (s.strip_view.clone(), s.active_id)
            };
            sv.rename(id);
            true
        }
        "lens" => {
            extras2::open_lens(state);
            true
        }
        "update" => {
            updateglue::press(state);
            true
        }
        "save-snippet" => {
            extras2::save_snippet(state);
            true
        }
        _ => paneglue::run(state, id)
            || windowglue::run(state, id)
            || outglue::run(state, id)
            || logglue::run(state, id)
            || areas::run(state, id),
    }
}

fn action_jump_command(state: &Rc<RefCell<State>>, dir: i32) {
    println!("ACTION jump_command");
    let term = match active_term(state) {
        Some(t) => t,
        None => return,
    };
    let _ = term.jump_command(dir);
}

fn action_copy_output(state: &Rc<RefCell<State>>) {
    println!("ACTION copy_output");
    let term = match active_term(state) {
        Some(t) => t,
        None => {
            toast(state, "NO OUTPUT TO COPY", 2500);
            return;
        }
    };
    if let Some((first, last)) = term.last_rows() {
        if last - first + 1 > copymode::LONG_ROWS as i64 {
            bulkglue::copy_range(
                state,
                &term,
                gridtext::Pos { row: first, col: 0 },
                gridtext::Pos { row: last, col: 0 },
                gridtext::Shape::Lines,
                false,
                "OUTPUT COPIED",
            );
            return;
        }
    }
    let text = match term.last_output() {
        Some(t) if !t.trim().is_empty() => t,
        _ => {
            toast(state, "NO OUTPUT TO COPY", 2500);
            return;
        }
    };
    let lines = text.lines().count();
    let display = match gdk::Display::default() {
        Some(d) => d,
        None => {
            toast(state, "NO OUTPUT TO COPY", 2500);
            return;
        }
    };
    display.clipboard().set_text(&text);
    let unit = if lines == 1 { "LINE" } else { "LINES" };
    toast(state, &format!("OUTPUT COPIED \u{00b7} {} {}", lines, unit), 2500);
}

fn action_split(state: &Rc<RefCell<State>>, vertical_divider: bool) {
    println!("ACTION split");
    let (panes, cwd, far, old_pane) = {
        let s = state.borrow();
        match active_tab(&s) {
            Some(t) => {
                let term = t.panes.active();
                (t.panes.clone(), term.base_dir(), remoteglue::far_line(&term), term)
            }
            None => return,
        }
    };
    colourglue::next_like(&old_pane);
    let term = make_term(state, cwd.as_deref(), None);
    wire_term(state, &term);
    let new_term = term.clone();
    panes.split(vertical_divider, term);
    remoteglue::carry(far, &new_term);
}

fn action_next_pane(state: &Rc<RefCell<State>>, step: i32) {
    println!("ACTION next_pane");
    let panes = {
        let s = state.borrow();
        active_tab(&s).map(|t| t.panes.clone())
    };
    if let Some(p) = panes {
        p.focus_next(step);
    }
}

fn active_term(state: &Rc<RefCell<State>>) -> Option<Rc<Term>> {
    let s = state.borrow();
    active_tab(&s).map(|t| t.panes.active())
}

fn bump_peek_gen(state: &Rc<RefCell<State>>) {
    peek::trace("gen");
    let g = state.borrow().peek_gen.clone();
    let cur = g.get();
    g.set(cur.wrapping_add(1));
}

enum AiMsg {
    Delta(String),
    Done(Result<String, String>),
}

fn sync_findbar_margin(state: &Rc<RefCell<State>>) {
    let (fb, margin) = {
        let s = state.borrow();
        let fb = s.findbar.clone();
        let panel_visible = s.hud.is_shown() && !s.zen.get() && !s.focus_calm.get();
        let margin = if panel_visible {
            let w = s.hud.widget().width();
            let panel_w = if w > 0 { w } else { 274 };
            26 + panel_w
        } else {
            26
        };
        (fb, margin)
    };
    fb.widget().set_margin_end(margin);
}

fn sync_focus_margin(state: &Rc<RefCell<State>>) {
    let (inset, widgets) = {
        let s = state.borrow();
        let shape = s.focusbar.shape();
        let strip_visible = s.strip.is_visible();
        let inset = if shape == "pill" && strip_visible {
            0
        } else {
            s.focusbar.top_inset()
        };
        let widgets: Vec<gtk4::Widget> = s.tabs.iter().map(|t| t.panes.widget()).collect();
        (inset, widgets)
    };
    for w in widgets {
        w.set_margin_top(page_margin() + inset);
    }
}

fn sync_frame_room(state: &Rc<RefCell<State>>) {
    let (frame, hud, top_handle, panel_shown, zen) = {
        let s = state.borrow();
        (
            s.frame.clone(),
            s.hud.clone(),
            s.top_handle.clone(),
            s.hud.is_shown(),
            s.zen.get(),
        )
    };
    let (start_room, end_room) = frame.room();
    top_handle.set_margin_start(start_room);
    if panel_shown && !zen {
        hud.set_top_room(18);
        top_handle.set_margin_end(0);
    } else {
        hud.set_top_room(0);
        top_handle.set_margin_end(end_room);
    }
}

fn action_find(state: &Rc<RefCell<State>>) {
    println!("ACTION find");
    if textglue::copy_open(state) {
        textglue::copy_script(state, "/");
        return;
    }
    let findbar = state.borrow().findbar.clone();
    if findbar.is_open() {
        let text = findbar.text();
        findbar.open(&text);
        sync_findbar_margin(state);
        return;
    }
    let initial = active_term(state)
        .and_then(|t| t.selection_text())
        .unwrap_or_default();
    findbar.open(&initial);
    sync_findbar_margin(state);
}

fn action_ask_ai(state: &Rc<RefCell<State>>) {
    println!("ACTION ask_ai");
    let askbar = state.borrow().askbar.clone();
    askbar.open_ask();
}

fn action_ssh(state: &Rc<RefCell<State>>) {
    println!("ACTION ssh");
    let data_dir = focus_data_dir();
    let path = std::env::var("VAANAM_SSH_CONFIG")
        .ok()
        .filter(|s| !s.is_empty())
        .map(PathBuf::from);
    let hosts = sshpick::load_hosts(path.as_deref());
    let recent = sshpick::recent_aliases(&data_dir);
    let sorted = sshpick::sorted_hosts(hosts, &recent);
    let picker = state.borrow().sshpick.clone();
    picker.open(sorted);
}

fn new_window_args(cwd: Option<&str>) -> Vec<String> {
    match cwd {
        Some(d) if !d.is_empty() => vec!["--cwd".to_string(), d.to_string()],
        _ => Vec::new(),
    }
}

/// A tab that shows the update at work. The windows and programs that are open go on.
fn action_new_window(state: &Rc<RefCell<State>>) {
    println!("ACTION new_window");
    let cwd = active_term(state).and_then(|t| t.base_dir());
    let exe = match os::exe() {
        Ok(p) => p,
        Err(e) => {
            eprintln!("vaanam-rs: own path: {}", e);
            toast(state, "COULD NOT OPEN A NEW WINDOW", 2500);
            return;
        }
    };
    let dry = std::env::var("VAANAM_NEW_WINDOW_DRY")
        .map(|v| v == "1")
        .unwrap_or(false);
    if dry {
        println!(
            "NEW-WINDOW exe={} cwd={}",
            exe.display(),
            cwd.as_deref().unwrap_or("")
        );
        return;
    }
    let args = new_window_args(cwd.as_deref());
    let mut cmd = std::process::Command::new(&exe);
    cmd.args(&args);
    cmd.env_remove("VAANAM_RESTORE");
    cmd.env("VAANAM_RESTORE", "0");
    cmd.stdin(std::process::Stdio::null());
    cmd.stdout(std::process::Stdio::null());
    cmd.stderr(std::process::Stdio::null());
    match cmd.spawn() {
        Ok(mut child) => {
            std::thread::spawn(move || {
                let _ = child.wait();
            });
        }
        Err(e) => {
            eprintln!("vaanam-rs: spawn new window: {}", e);
            toast(state, "COULD NOT OPEN A NEW WINDOW", 2500);
        }
    }
}

fn action_open_link(state: &Rc<RefCell<State>>) {
    println!("ACTION open_link");
    let term = match active_term(state) {
        Some(t) => t,
        None => {
            toast(state, "NO LINK ON SCREEN", 2500);
            return;
        }
    };
    let url = match term.last_link() {
        Some(u) => u,
        None => {
            toast(state, "NO LINK ON SCREEN", 2500);
            return;
        }
    };
    if url.starts_with("file:") && remoteglue::refuse_far(state, &term) {
        return;
    }
    open_target(state, &url);
}

/// Open a URL or a local path with the desktop launcher.
pub(crate) fn open_target(state: &Rc<RefCell<State>>, target: &str) {
    let dry = std::env::var("VAANAM_OPEN_DRY")
        .map(|v| v == "1")
        .unwrap_or(false);
    if dry {
        println!("OPEN-LINK {}", target);
    } else {
        let window = state.borrow().window.clone();
        let launcher = gtk4::UriLauncher::new(target);
        launcher.launch(Some(&window), gio::Cancellable::NONE, |_| {});
    }
    let short: String = target.chars().take(60).collect();
    toast(state, &format!("OPENED  \u{00b7}  {}", short), 2500);
}

/// Open a local path (from the settings window) with the desktop launcher.
pub(crate) fn action_open_link_path(state: &Rc<RefCell<State>>, path: &str) {
    println!("ACTION open_link");
    let uri = if path.starts_with("file://") {
        path.to_string()
    } else {
        format!("file://{}", path)
    };
    open_target(state, &uri);
}

fn action_explain(state: &Rc<RefCell<State>>) {
    println!("ACTION explain");
    let term = match active_term(state) {
        Some(t) => t,
        None => return,
    };
    let text = match term.selection_text() {
        Some(s) if !s.trim().is_empty() => s,
        _ => term.recent_text(40),
    };
    if text.trim().is_empty() {
        toast(state, "NOTHING TO EXPLAIN", 2500);
        return;
    }
    let askbar = state.borrow().askbar.clone();
    askbar.open_explain();
    let client = state.borrow().ai_client.clone();
    let ctx = ai::AiContext {
        shell: std::env::var("SHELL").unwrap_or_default(),
        cwd: term.cwd().unwrap_or_default(),
        recent: term.recent_text(40),
        mac: crate::os::is_mac(),
    };
    let (tx, rx) = std::sync::mpsc::channel::<AiMsg>();
    let done = Rc::new(Cell::new(false));
    let done_t = done.clone();
    let ask_c = askbar.clone();
    let tx_delta = tx.clone();
    let req = client.explain(
        &text,
        &ctx,
        Box::new(move |piece| {
            let _ = tx_delta.send(AiMsg::Delta(piece.to_string()));
        }),
        Box::new(move |res| {
            let _ = tx.send(AiMsg::Done(res));
        }),
    );
    *state.borrow().ai_request.borrow_mut() = Some(req);
    crate::timers::timeout_add_local(Duration::from_millis(50), move || {
        if !ask_c.is_open() || done_t.get() {
            return glib::ControlFlow::Break;
        }
        while let Ok(msg) = rx.try_recv() {
            match msg {
                AiMsg::Delta(piece) => ask_c.append_text(&piece),
                AiMsg::Done(res) => {
                    done_t.set(true);
                    match res {
                        Ok(_) => ask_c.set_busy(false),
                        Err(e) => ask_c.set_error(&e),
                    }
                    return glib::ControlFlow::Break;
                }
            }
        }
        glib::ControlFlow::Continue
    });
}

fn action_ask_query(state: &Rc<RefCell<State>>, query: &str) {
    let by_voice = state.borrow().voice_ask.replace(false);
    let askbar = state.borrow().askbar.clone();
    askbar.set_busy(true);
    let term = match active_term(state) {
        Some(t) => t,
        None => {
            askbar.set_error("no terminal");
            return;
        }
    };
    let ctx = ai::AiContext {
        shell: std::env::var("SHELL").unwrap_or_default(),
        cwd: term.cwd().unwrap_or_default(),
        recent: term.recent_text(40),
        mac: crate::os::is_mac(),
    };
    let client = state.borrow().ai_client.clone();
    let (tx, rx) = std::sync::mpsc::channel::<AiMsg>();
    let done = Rc::new(Cell::new(false));
    let done_t = done.clone();
    let ask_c = askbar.clone();
    let st = state.clone();
    let req = client.suggest_command(
        query,
        &ctx,
        Box::new(move |res| {
            let _ = tx.send(AiMsg::Done(res));
        }),
    );
    *state.borrow().ai_request.borrow_mut() = Some(req);
    crate::timers::timeout_add_local(Duration::from_millis(50), move || {
        if done_t.get() || (!ask_c.is_open() && !by_voice) {
            return glib::ControlFlow::Break;
        }
        while let Ok(msg) = rx.try_recv() {
            match msg {
                AiMsg::Delta(_) => {}
                AiMsg::Done(res) => {
                    done_t.set(true);
                    if by_voice {
                        voice_answer(&st, res);
                    } else {
                        match res {
                            Ok(cmd) => ask_c.set_command(&cmd),
                            Err(e) => ask_c.set_error(&e),
                        }
                    }
                    return glib::ControlFlow::Break;
                }
            }
        }
        glib::ControlFlow::Continue
    });
}

// ------------------------------------------------------------------ close guard

fn all_terms(state: &Rc<RefCell<State>>) -> Vec<Rc<Term>> {
    let s = state.borrow();
    let mut v = Vec::new();
    for t in s.tabs.iter() {
        v.extend(t.panes.terms());
    }
    v
}

fn running_in(terms: &[Rc<Term>]) -> Vec<String> {
    let mut names = Vec::new();
    for t in terms {
        let pid = t.pid();
        if let Some(name) = crate::os::foreground_name(pid) {
            let base = name.trim_start_matches('-');
            if !base.is_empty()
                && !matches!(base, "zsh" | "bash" | "sh" | "fish" | "dash" | "login")
            {
                names.push(base.to_string());
            } else if crate::os::foreground_pid(pid).is_some_and(|p| p != pid) {
                // A script runs under the name of its shell. The hooks know if a command runs.
                if let Some(name) = t.log().running().and_then(|r| script_name(&r.line)) {
                    names.push(name);
                }
            }
        }
    }
    names
}

/// The name to show for a running line whose program is a shell: `./deploy.sh now` -> `deploy.sh`.
/// None for a plain `bash` or `zsh` typed at the prompt: that is a shell that waits, not a job.
fn script_name(line: &str) -> Option<String> {
    let line = line.trim();
    if line.is_empty() {
        return Some("a script".to_string());
    }
    let shell = |w: &str| matches!(w, "zsh" | "bash" | "sh" | "fish" | "dash" | "login" | "su" | "sudo" | "exec" | "-i" | "-l" | "-s" | "-");
    line.split_whitespace()
        .map(|w| w.rsplit('/').next().unwrap_or(w))
        .find(|w| !w.is_empty() && !shell(w))
        .map(|w| w.to_string())
}

fn command_name(line: &str) -> String {
    let line = line.trim();
    if line.is_empty() {
        return "command".to_string();
    }
    line.split_whitespace()
        .next()
        .unwrap_or("command")
        .to_string()
}

fn end_words(tab_no: usize, name: &str, ok: bool) -> String {
    format!(
        "Tab {}, {}: {}",
        tab_no,
        name,
        if ok { "done" } else { "failed" }
    )
}

fn close_guard_text(names: &[String]) -> String {
    if names.is_empty() {
        return String::new();
    }
    if names.len() == 1 {
        format!(
            "{} IS RUNNING  \u{00b7}  PRESS AGAIN TO CLOSE",
            names[0].to_uppercase()
        )
    } else {
        format!(
            "{} PROGRAMS ARE RUNNING  \u{00b7}  PRESS AGAIN TO CLOSE",
            names.len()
        )
    }
}

fn asks_again(text: &str) -> bool {
    text.contains("AGAIN TO RUN") || text.contains("paste again to go on")
}

fn drop_again_note(state: &Rc<RefCell<State>>) {
    let (label, src) = {
        let s = state.borrow();
        (s.toast_label.clone(), s.toast_source.clone())
    };
    if !label.is_visible() {
        return;
    }
    let text = label.text().to_string();
    if !asks_again(&text) {
        return;
    }
    if let Some(id) = src.take() {
        id.stop();
    }
    label.set_visible(false);
    if let Some(t) = active_term(state) {
        t.forget_paste();
    }
}

fn toast(state: &Rc<RefCell<State>>, text: &str, ms: u64) {
    let (label, src) = {
        let s = state.borrow();
        (s.toast_label.clone(), s.toast_source.clone())
    };
    if let Some(id) = src.take() {
        id.stop();
    }
    label.set_text(text);
    label.set_visible(true);
    state.borrow().voice_pill.set(false);
    let window = state.borrow().window.clone();
    a11y::say(&window, text, text.contains("AGAIN"));
    let src_c = src.clone();
    let label_c = label.clone();
    let id = crate::timers::timeout_add_local_once(Duration::from_millis(ms), move || {
        src_c.set(None);
        label_c.set_visible(false);
    });
    src.set(Some(id));
}

fn close_guard(state: &Rc<RefCell<State>>, key: String, terms: &[Rc<Term>]) -> bool {
    let names = running_in(terms);
    if names.is_empty() {
        return true;
    }
    if !state.borrow().confirm_close {
        return true;
    }
    let now = Instant::now();
    let same = {
        let s = state.borrow();
        let last_key = s.close_guard_key.borrow().clone();
        let last_at = s.close_guard_at.get();
        match (last_key, last_at) {
            (Some(k), Some(t)) => k == key && now.duration_since(t) < Duration::from_secs(3),
            _ => false,
        }
    };
    if same {
        let s = state.borrow();
        *s.close_guard_key.borrow_mut() = None;
        s.close_guard_at.set(None);
        return true;
    }
    {
        let s = state.borrow();
        *s.close_guard_key.borrow_mut() = Some(key);
        s.close_guard_at.set(Some(now));
    }
    let text = close_guard_text(&names);
    toast(state, &text, 3000);
    false
}

// ------------------------------------------------------------------ focus

fn normalize_key(keyval: gdk::Key) -> String {
    use gdk::Key;
    if keyval == Key::Page_Down {
        return "pagedown".to_string();
    }
    if keyval == Key::Page_Up {
        return "pageup".to_string();
    }
    if keyval == Key::Tab || keyval == Key::ISO_Left_Tab {
        return "tab".to_string();
    }
    if keyval == Key::Right {
        return "right".to_string();
    }
    if keyval == Key::Left {
        return "left".to_string();
    }
    if keyval == Key::Up {
        return "up".to_string();
    }
    if keyval == Key::Down {
        return "down".to_string();
    }
    if keyval == Key::End {
        return "end".to_string();
    }
    if let Some(name) = match keyval {
        Key::F1 => Some("f1"),
        Key::F2 => Some("f2"),
        Key::F3 => Some("f3"),
        Key::F4 => Some("f4"),
        Key::F5 => Some("f5"),
        Key::F6 => Some("f6"),
        Key::F7 => Some("f7"),
        Key::F8 => Some("f8"),
        Key::F9 => Some("f9"),
        Key::F10 => Some("f10"),
        Key::F11 => Some("f11"),
        Key::F12 => Some("f12"),
        _ => None,
    } {
        return name.to_string();
    }
    if keyval == Key::plus || keyval == Key::equal || keyval == Key::KP_Add {
        return "+".to_string();
    }
    if keyval == Key::minus || keyval == Key::underscore || keyval == Key::KP_Subtract {
        return "-".to_string();
    }
    if keyval == Key::slash || keyval == Key::question {
        return "/".to_string();
    }
    if keyval == Key::comma || keyval == Key::less {
        return ",".to_string();
    }
    if keyval == Key::period || keyval == Key::greater {
        return ".".to_string();
    }
    if keyval == Key::space {
        return "space".to_string();
    }
    if keyval == Key::Return || keyval == Key::KP_Enter {
        return "enter".to_string();
    }
    if keyval == Key::Escape {
        return "esc".to_string();
    }
    if keyval == Key::BackSpace {
        return "backspace".to_string();
    }
    if keyval == Key::Delete {
        return "delete".to_string();
    }
    if let Some(c) = keyval.to_unicode() {
        return c.to_ascii_lowercase().to_string();
    }
    format!("{:?}", keyval).to_ascii_lowercase()
}

// ------------------------------------------------------------------ ghost keys

/// Run the ghost key path for a named key. Returns true when the key was
/// consumed (the caller should stop propagation).
fn note_typed_active(state: &Rc<RefCell<State>>) {
    let s = state.borrow();
    if let Some(t) = active_tab(&s) {
        t.panes.active().ghost().note_typed();
    }
}

fn is_modifier_key(keyval: gdk::Key) -> bool {
    use gdk::Key;
    matches!(
        keyval,
        Key::Shift_L
            | Key::Shift_R
            | Key::Control_L
            | Key::Control_R
            | Key::Alt_L
            | Key::Alt_R
            | Key::Super_L
            | Key::Super_R
            | Key::Meta_L
            | Key::Meta_R
            | Key::Caps_Lock
            | Key::Shift_Lock
            | Key::ISO_Level3_Shift
            | Key::ISO_Level5_Shift
    )
}

fn ghost_key(state: &Rc<RefCell<State>>, name: &str) -> bool {
    let ghost: Option<Rc<Ghost>> = {
        let s = state.borrow();
        active_tab(&s).map(|t| t.panes.active().ghost().clone())
    };
    let g = match ghost {
        Some(g) => g,
        None => return false,
    };
    match name {
        "CtrlEnter" => g.ctrl_enter(),
        "Tab" => g.accept_all(),
        "Right" | "End" => g.accept_all(),
        "CtrlRight" => g.accept_word(),
        "Esc" => g.dismiss(),
        "Enter" => {
            if g.enter_intent() {
                return true;
            }
            g.note_enter();
            false
        }
        _ => false,
    }
}

/// macOS text keys (os::mac_text_key). True when the key was used. `key` is a name of
/// `normalize_key`. Does nothing and returns false when not on macOS or when the config
/// switch `mac_text_keys` is off.
fn mac_text_key_action(
    state: &Rc<RefCell<State>>,
    key: &str,
    ctrl: bool,
    shift: bool,
    alt: bool,
    cmd: bool,
) -> bool {
    if !crate::os::is_mac() {
        return false;
    }
    let text_keys = state.borrow().cfg.mac_text_keys;
    if !text_keys {
        return false;
    }
    if alt && !ctrl && !shift && !cmd && key == "right" {
        if ghost_key(state, "CtrlRight") {
            return true;
        }
    }
    if let Some(seq) = crate::os::mac_text_key(key, ctrl, shift, alt, cmd) {
        let term = active_term(state);
        if let Some(t) = term {
            t.feed_text(seq);
        }
        return true;
    }
    false
}

// ------------------------------------------------------------------ screenshot

/// Logout, `kill` and Ctrl+C end the window in the normal way: the tabs are saved and the shells end.
/// SIGHUP says that the terminal that started Vaanam closed: that is no reason to end.
/// A signal that the parent told us to ignore (`nohup`) stays ignored.
/// The start is over when a second has passed and the sky has drawn a frame (or there is no sky),
/// and in any case after 15 s: a window that starts hidden draws nothing.
fn start_is_over(passed: Duration, sky_frames: Option<u64>) -> bool {
    if passed >= Duration::from_secs(15) {
        return true;
    }
    if passed < Duration::from_millis(1000) {
        return false;
    }
    match sky_frames {
        None => true,
        Some(f) => f > 0,
    }
}

fn end_well_on_signals(state: &Rc<RefCell<State>>) {
    for sig in [libc::SIGTERM, libc::SIGHUP, libc::SIGINT] {
        // SAFETY: only reads the present action.
        let ignored = unsafe {
            let mut old: libc::sigaction = std::mem::zeroed();
            libc::sigaction(sig, std::ptr::null(), &mut old) == 0 && old.sa_sigaction == libc::SIG_IGN
        };
        if ignored {
            continue;
        }
        let data = Box::into_raw(Box::new(state.clone())).cast::<libc::c_void>();
        // SAFETY: glib calls `on_end_signal` from the main loop; the box lives until the process ends.
        unsafe {
            g_unix_signal_add(sig, if sig == libc::SIGHUP { on_hang_up } else { on_end_signal }, data);
        }
    }
}

extern "C" {
    /// Part of libglib, which GTK links already.
    fn g_unix_signal_add(sig: libc::c_int, f: unsafe extern "C" fn(*mut libc::c_void) -> libc::c_int, data: *mut libc::c_void) -> libc::c_uint;
}

unsafe extern "C" fn on_hang_up(_: *mut libc::c_void) -> libc::c_int {
    1 // stay
}

unsafe extern "C" fn on_end_signal(data: *mut libc::c_void) -> libc::c_int {
    let st = &*data.cast::<Rc<RefCell<State>>>();
    crash::guard("end", || {
        if owns_session(st) {
            save_session(st);
        }
        st.borrow().focus.borrow_mut().save();
    });
    anchor::bye();
    std::process::exit(0)
}

fn main() -> glib::ExitCode {
    startline::begin();
    startline::mark("main");
    os::few_arenas();
    crash::install();
    let words: Vec<String> = std::env::args().skip(1).collect();
    if words.first().map(|s| s.as_str()) == Some("ctl") {
        std::process::exit(ctlcli::run(&words[1..]));
    }
    if words.first().map(|s| s.as_str()) == Some("ssh") {
        let cfg = config::load();
        let mut base: Vec<String> = cfg
            .ssh_command
            .split_whitespace()
            .map(|s| s.to_string())
            .collect();
        if base.is_empty() {
            base.push("ssh".to_string());
        }
        std::process::exit(farhook::run_ssh(&base, &words[1..]));
    }
    let added = os::fix_gui_path();
    if !added.is_empty() {
        eprintln!("vaanam-rs: PATH + {}", added.join(":"));
    }
    let proc_start = Instant::now();
    if let Some((old, new)) = os::clamp_nofile() {
        eprintln!("vaanam-rs: open-file limit {} -> {}", old, new);
    }
    let mut opts = parse_args(std::env::args().skip(1));
    if !opts.command.is_empty() {
        opts.exec = Some(exec_line(&opts.command));
        opts.no_hud = true;
        if opts.cwd.is_none() {
            opts.cwd = std::env::current_dir().ok().and_then(|d| d.to_str().map(str::to_string));
        }
    }

    if opts.help {
        usage();
        return glib::ExitCode::SUCCESS;
    }
    if opts.version {
        println!("vaanam-rs {}", env!("CARGO_PKG_VERSION"));
        return glib::ExitCode::SUCCESS;
    }
    if opts.keys {
        userkeysglue::load(&config::load());
        print!("{}", userkeysglue::as_text());
        let code = if userkeysglue::wrong_count() > 0 { 1 } else { 0 };
        std::process::exit(code);
    }
    if let Some(shell) = opts.completions.clone() {
        match optshell::completions(&shell) {
            Some(text) => {
                optshell::show(&text);
                return glib::ExitCode::SUCCESS;
            }
            None => {
                eprintln!("vaanam: --completions bash, zsh or fish");
                std::process::exit(2);
            }
        }
    }
    if opts.man {
        optshell::show(&optshell::man(env!("CARGO_PKG_VERSION"), ""));
        return glib::ExitCode::SUCCESS;
    }
    if opts.discover {
        let home = match std::env::var("HOME") {
            Ok(v) if !v.is_empty() => PathBuf::from(v),
            _ => {
                eprintln!("vaanam-rs: HOME is not set");
                std::process::exit(1);
            }
        };
        let (out, code) = run_discover(&home, crate::os::is_mac());
        print!("{}", out);
        if code != 0 {
            std::process::exit(code);
        }
        return glib::ExitCode::SUCCESS;
    }
    if opts.list_colours {
        let dir = config_dir_path().join("schemes");
        print!("{}", colourcli::list(&colourglue::load_schemes(&dir)));
        return glib::ExitCode::SUCCESS;
    }
    if opts.list_profiles {
        print!("{}", colourcli::profiles(&config::load().profiles));
        return glib::ExitCode::SUCCESS;
    }
    if let Some(files) = &opts.import_colours {
        let dir = config_dir_path().join("schemes");
        let (out, code) = colourcli::import(files, &dir);
        print!("{}", out);
        if code != 0 {
            std::process::exit(code);
        }
        return glib::ExitCode::SUCCESS;
    }
    if opts.import_terminals {
        let home = match std::env::var("HOME") {
            Ok(v) if !v.is_empty() => PathBuf::from(v),
            _ => {
                eprintln!("vaanam-rs: HOME is not set");
                std::process::exit(1);
            }
        };
        let cfg_dir = config_dir_path();
        let (out, code) = run_import(&home, &cfg_dir, crate::os::is_mac(), opts.force);
        print!("{}", out);
        if code != 0 {
            std::process::exit(code);
        }
        return glib::ExitCode::SUCCESS;
    }
    if let Some(json) = opts.decide.clone() {
        let text = if json == "-" {
            match read_stdin_limited(1024 * 1024) {
                Ok(t) => t,
                Err(e) => {
                    eprintln!("vaanam-rs: {}", e);
                    std::process::exit(1);
                }
            }
        } else {
            json
        };
        let (out, code) = run_decide(&text);
        print!("{}", out);
        if code != 0 {
            std::process::exit(code);
        }
        return glib::ExitCode::SUCCESS;
    }
    if let Some(line) = opts.decide_run.clone() {
        let cwd = std::env::current_dir()
            .map(|p| p.to_string_lossy().to_string())
            .unwrap_or_default();
        let home = std::env::var("HOME").unwrap_or_default();
        let (out, code) = run_decide_run(&line, &cwd, &home);
        print!("{}", out);
        if code != 0 {
            std::process::exit(code);
        }
        return glib::ExitCode::SUCCESS;
    }
    if let Some(line) = opts.fix.clone() {
        let output = if std::io::IsTerminal::is_terminal(&std::io::stdin()) {
            String::new()
        } else {
            match read_stdin_limited(64 * 1024) {
                Ok(t) => t,
                Err(e) => {
                    eprintln!("vaanam-rs: {}", e);
                    std::process::exit(1);
                }
            }
        };
        let cwd = std::env::current_dir()
            .map(|p| p.to_string_lossy().to_string())
            .unwrap_or_default();
        let mut eng = SuggestEngine::new(None, 4000, std::env::var("PATH").ok().as_deref(), None);
        eng.load();
        let commands = eng.known_commands();
        match flow::fix_for(&line, opts.fix_exit, &output, &cwd, &commands) {
            Some(fix) => {
                println!("{}\t{}", fix.command, fix.why);
                return glib::ExitCode::SUCCESS;
            }
            None => {
                println!("-");
                std::process::exit(1);
            }
        }
    }
    if let Some(text) = opts.nl.clone() {
        let router = nl::Router::new();
        match router.resolve(&text) {
            Some(a) => {
                println!(
                    "NL source={} confident={} cmd={}",
                    a.source, a.confident, a.command
                );
            }
            None => println!("NL none"),
        }
        return glib::ExitCode::SUCCESS;
    }

    if let Some(what) = &opts.omarchy {
        std::process::exit(omarchysetup::run(what));
    }
    if let Some(what) = &opts.update {
        std::process::exit(update::run(what));
    }

    let mut cfg = config::load();
    startline::mark("config read");
    if let Some(t) = &opts.theme {
        if !t.is_empty() {
            cfg.theme = t.clone();
        }
    }
    if opts.script.is_some() && std::env::var("VAANAM_CONFIG_DIR").is_err() {
        let tmp = match tmpbox::folder("vaanam-script") {
            Some(p) => p,
            None => {
                let p = std::env::temp_dir().join(format!("vaanam-script-{}", std::process::id()));
                let _ = std::fs::create_dir_all(&p);
                p
            }
        };
        std::env::set_var("VAANAM_CONFIG_DIR", &tmp);
    }
    if opts.quick {
        match quick::call() {
            quick::Call::Done(code) => std::process::exit(code),
            quick::Call::Open => anchor::keep_apart(),
        }
    }
    // Before GTK and before any thread: the anchor is a fork of this process.
    let restore_test = std::env::var("VAANAM_RESTORE").is_ok_and(|v| v == "1");
    let test = opts.script.is_some() || opts.self_test || opts.seconds.is_some() || opts.shot.is_some();
    if cfg.keep_shells && (!test || restore_test) {
        anchor::start();
    }
    anchor::hold_signals();
    startline::mark("anchor ready");

    let cfg = Rc::new(cfg);
    userkeysglue::load(&cfg);
    let theme = themes::get(&cfg.theme);

    // The name that window rules see. A name that GApplication does not take still reaches the window.
    let app_id = opts.app_id.clone().filter(|s| !s.is_empty());
    let valid = app_id.as_deref().filter(|s| gio::Application::id_is_valid(s));
    if let Some(name) = &app_id {
        glib::set_prgname(Some(name.as_str()));
    }
    let app = Application::builder()
        .application_id(valid.unwrap_or(APP_ID))
        .flags(gio::ApplicationFlags::NON_UNIQUE)
        .build();

    let opts = Rc::new(opts);
    let cfg_for_activate = cfg.clone();
    let opts_for_activate = opts.clone();

    app.connect_activate(move |app| {
 crate::crash::guard("activate", || {
        startline::mark("gtk ready");
        calm::set_modes(&cfg_for_activate.reduce_motion, &cfg_for_activate.high_contrast);
        let _ = vteprops::install();
        let (win_w, win_h, win_max) = quickglue::first_size(&cfg_for_activate);
        let win_title = match opts_for_activate.title.as_deref() {
            Some(t) => t,
            None if quick::is_quick() => "Vaanam Quick",
            None => APP_TITLE,
        };
        let win = ApplicationWindow::builder()
            .application(app)
            .title(win_title)
            .default_width(win_w)
            .default_height(win_h)
            .build();
        if win_max {
            win.maximize();
        }

        let overlay = Overlay::new();
        win.set_child(Some(&overlay));

        // A window manager that tiles draws the borders itself: no title bar, buttons or corners of our own.
        let tiled = cfg_for_activate.titlebar != "system"
            && omarchy::tiled_desktop(&std::env::var("XDG_CURRENT_DESKTOP").unwrap_or_default());
        if tiled {
            win.set_decorated(false);
        }
        let frame = frame::Frame::new(&win, &overlay, tiled || cfg_for_activate.titlebar == "system");

        let sky = if opts_for_activate.no_sky {
            None
        } else {
            let s = Sky::new(shader_dir(), &cfg_for_activate);
            s.set_theme(theme, false);
            s.set_turn(cfg_for_activate.kolam_turn as f32);
            a11y::silent(s.widget());
            overlay.set_child(Some(s.widget()));
            Some(s)
        };
        if sky.is_none() {
            let bg = GtkBox::new(Orientation::Vertical, 0);
            bg.set_hexpand(true);
            bg.set_vexpand(true);
            bg.add_css_class("vaanam-flat");
            overlay.set_child(Some(&bg));
        }

        let content = GtkBox::new(Orientation::Vertical, 0);
        content.set_margin_top(10);
        content.set_margin_bottom(10);
        content.set_margin_start(10);
        content.set_margin_end(10);
        content.set_hexpand(true);
        content.set_vexpand(true);

        let strip_view = tabview::TabStrip::new();
        strip_view.widget().set_halign(gtk4::Align::Start);
        strip_view.widget().set_margin_bottom(6);
        let topbar = topbar::TopBar::new(theme);
        topbar.set_tabs(strip_view.widget(), &strip_view.room());

        let stack = Stack::new();
        stack.set_hexpand(true);
        stack.set_vexpand(true);
        stack.set_transition_type(gtk4::StackTransitionType::Crossfade);
        stack.set_transition_duration(120);

        let top_handle = frame.handle(&topbar.widget());
        content.append(&top_handle);
        content.append(&stack);

        let hud = Hud::new(theme);
        hud.set_theme(theme);
        hud.set_shown(
            cfg_for_activate.hud
                && !opts_for_activate.no_hud
                && !opts_for_activate.self_test,
        );

        let daysky = daysky::DaySky::new();
        daysky.set_enabled(cfg_for_activate.sky_stars);
        a11y::silent(daysky.widget());
        overlay.add_overlay(daysky.widget());

        let main_row = GtkBox::new(Orientation::Horizontal, 0);
        main_row.set_hexpand(true);
        main_row.set_vexpand(true);
        main_row.append(&content);
        main_row.append(&hud.widget());
        overlay.add_overlay(&main_row);

        // The window is dark on every desktop, also on a light one; only a followed light theme is light.
        widgets_dark(!omarchy::look(theme).is_some_and(|l| l.paper));
        let css = CssProvider::new();
        apply_css(&css, theme);
        if let Some(display) = gdk::Display::default() {
            gtk4::style_context_add_provider_for_display(
                &display,
                &css,
                gtk4::STYLE_PROVIDER_PRIORITY_APPLICATION,
            );
        }

        startline::mark("window and sky built");
        let history = std::env::var("VAANAM_HISTORY_FILE")
            .ok()
            .filter(|s| !s.is_empty())
            .map(PathBuf::from);
        let eng = SuggestEngine::new(history.as_deref(), 4000, std::env::var("PATH").ok().as_deref(), None);
        let engine = Rc::new(RefCell::new(eng));
        {
            let e = engine.clone();
            crate::timers::timeout_add_local_once(Duration::from_millis(250), move || {
                e.borrow_mut().load();
            });
        }
        startline::mark("history read");

        let keys_overlay = KeysOverlay::new(row_works);
        keys_overlay.set_accent(theme.accent);
        keys_overlay.widget().set_halign(gtk4::Align::Center);
        keys_overlay.widget().set_valign(gtk4::Align::Center);
        keys_overlay.widget().set_visible(false);

        let sshpick = SshPick::new();
        sshpick.set_accent(theme.accent);

        let focusbar = FocusBar::new(theme);
        overlay.add_overlay(&focusbar.widget());

        let omni = omniview::OmniView::new();
        omni.set_accent(theme.accent);
        omni.widget().set_halign(gtk4::Align::Center);
        omni.widget().set_valign(gtk4::Align::Center);
        omni.widget().set_visible(false);
        overlay.add_overlay(omni.widget());

        let settings = settingsview::SettingsView::new();
        settings.set_accent(theme.accent);
        settings.widget().set_halign(gtk4::Align::Center);
        settings.widget().set_valign(gtk4::Align::Center);
        settings.widget().set_visible(false);
        overlay.add_overlay(settings.widget());

        let lens = lensview::LensView::new();
        lens.set_colors(theme.accent, &cfg_for_activate.font);
        lens.widget().set_halign(gtk4::Align::Center);
        lens.widget().set_valign(gtk4::Align::Center);
        lens.widget().set_visible(false);
        overlay.add_overlay(lens.widget());

        let stars = views::Stars::new(theme);
        stars.view.widget().set_halign(gtk4::Align::Fill);
        stars.view.widget().set_valign(gtk4::Align::Fill);
        stars.view.widget().set_visible(false);
        overlay.add_overlay(stars.view.widget());

        let kolam = kolamglue::KolamGlue::new();
        hud.slot().append(&kolam.slot);
        kolam.view.widget().set_halign(gtk4::Align::Center);
        kolam.view.widget().set_valign(gtk4::Align::Center);
        overlay.add_overlay(kolam.view.widget());
        stars.set_fade_widgets(vec![
            main_row.clone().upcast::<gtk4::Widget>(),
            topbar.widget().clone().upcast::<gtk4::Widget>(),
        ]);

        let peek_card = peek::PeekCard::new();
        overlay.add_overlay(peek_card.widget());

        let recap_card = views::RecapCard::new();
        overlay.add_overlay(recap_card.widget());

        let findbar = FindBar::new();
        overlay.add_overlay(&findbar.widget());

        let askbar = AskBar::new();
        askbar.set_accent(theme.accent);
        overlay.add_overlay(&askbar.widget());

        let toast_label = gtk4::Label::new(None);
        toast_label.add_css_class("vaanam-toast");
        a11y::role(&toast_label, gtk4::AccessibleRole::Status);
        toast_label.set_halign(gtk4::Align::Center);
        toast_label.set_valign(gtk4::Align::End);
        toast_label.set_margin_bottom(28);
        toast_label.set_can_target(false);
        toast_label.set_visible(false);
        overlay.add_overlay(&toast_label);

        let focus_jot_entry = gtk4::Entry::new();
        focus_jot_entry.add_css_class("vfb-jot");
        focus_jot_entry.set_placeholder_text(Some("Park a thought, then Enter"));
        a11y::name(&focus_jot_entry, "Park a thought");
        focus_jot_entry.set_size_request(420, -1);
        focus_jot_entry.set_halign(gtk4::Align::Center);
        focus_jot_entry.set_valign(gtk4::Align::Start);
        focus_jot_entry.set_margin_top(60);
        focus_jot_entry.set_visible(false);
        overlay.add_overlay(&focus_jot_entry);

        overlay.add_overlay(keys_overlay.widget());
        overlay.add_overlay(&sshpick.widget());
        overlay.add_overlay(frame.controls());

        startline::mark("panels built");
        let focus_start_instant = Instant::now();
        let focus_clock: Box<dyn Fn() -> f64> =
            Box::new(move || focus_start_instant.elapsed().as_secs_f64());
        let focus_wall: Box<dyn Fn() -> f64> = Box::new(|| {
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_secs_f64())
                .unwrap_or(0.0)
        });
        let focus_session = FocusSession::new(
            Box::new(focus::MapConfig(cfg_for_activate.focus.clone())),
            focus_clock,
            focus_wall,
            focus_data_dir(),
        );
        let focus = Rc::new(RefCell::new(focus_session));
        let focus_tick = Rc::new(Cell::new(false));
        let focus_calm = Rc::new(Cell::new(false));
        let focus_hud_hidden = Rc::new(Cell::new(false));
        let focus_last_input = Rc::new(Cell::new(Instant::now()));

        let input_locked = Rc::new(Cell::new(
            opts_for_activate.script.is_some() || opts_for_activate.self_test,
        ));
        if input_locked.get() {
            println!("vaanam-rs: input locked for the scripted run");
        }

        let env_fn = |k: &str| std::env::var(k).ok();
        let ai_settings = ai::resolve(
            ai::AiSettings {
                enabled: cfg_for_activate.ai.enabled,
                base_url: cfg_for_activate.ai.base_url.clone(),
                model: cfg_for_activate.ai.model.clone(),
                api_key: cfg_for_activate.ai.api_key.clone(),
            },
            &env_fn,
        );
        let ai_on = ai_settings.enabled && !ai_settings.base_url.is_empty();
        let ai_base_for_test = ai_settings.base_url.clone();
        let ai_client = Rc::new(ai::AiClient::new(ai_settings));

        let voice_data_dir = focus_data_dir();
        let voice = if cfg_for_activate.voice.enabled {
            Some(Rc::new(RefCell::new(voice::Voice::new(
                cfg_for_activate.voice.clone(),
                voice_data_dir,
            ))))
        } else {
            None
        };

        // Only a window that saves asks for the session file. VAANAM_RESTORE is for tests.
        let (session_lock, other_window) =
            if session_save_allowed(&opts_for_activate, &cfg_for_activate) && std::env::var("VAANAM_RESTORE").is_err() {
                lock_session(&session_path())
            } else {
                (None, false)
            };
        let state = Rc::new(RefCell::new(State {
            window: win.clone(),
            overlay: overlay.clone(),
            stack,
            strip: topbar.widget(),
            topbar: topbar.clone(),
            strip_view: strip_view.clone(),
            tabs: Vec::new(),
            active_id: 0,
            next_id: 1,
            theme,
            sky: sky.clone(),
            hud: hud.clone(),
            css,
            reactive: cfg_for_activate.reactive,
            font_scale: cfg_for_activate.font_scale,
            engine,
            keys_overlay: keys_overlay.clone(),
            input_locked: input_locked.clone(),
            focus,
            focusbar: focusbar.clone(),
            focus_tick,
            focus_calm,
            focus_hud_hidden,
            focus_last_input,
            focus_jot_entry: focus_jot_entry.clone(),
            zen: Cell::new(false),
            zen_hud_was_on: Cell::new(false),
            confirm_close: cfg_for_activate.confirm_close,
            session_save_ok: Cell::new(session_save_allowed(&opts_for_activate, &cfg_for_activate) && !other_window),
            session_waits: Cell::new(other_window),
            session_lock: RefCell::new(session_lock),
            update: updateglue::Update::new(),
            close_guard_key: RefCell::new(None),
            close_guard_at: Cell::new(None),
            close_guard_skip: Cell::new(false),
            toast_label: toast_label.clone(),
            toast_source: Rc::new(Cell::new(None)),
            findbar: findbar.clone(),
            nav: textglue::TextNav::new(),
            askbar: askbar.clone(),
            ai_client: ai_client.clone(),
            ai_request: RefCell::new(None),
            sshpick: sshpick.clone(),
            coach: coach::Coach::load(&focus_data_dir(), cfg_for_activate.coach),
            cfg: cfg_for_activate.clone(),
            config_monitor: None,
            config_reload_source: Rc::new(Cell::new(None)),
            config_reloads: Cell::new(0),
            config_invalid_toasted: Cell::new(false),
            voice,
            voice_timer: None,
            voice_last: String::new(),
            voice_last_intent: String::new(),
            voice_pill: Cell::new(false),
            voice_level_at: Cell::new(Instant::now()),
            voice_pending: None,
            voice_ask: Cell::new(false),
            voice_tell: Cell::new(None),
            session_restored: Cell::new(false),
            session_last_text: RefCell::new(String::new()),
            session_last_bytes: Cell::new(0),
            cmds_seen: Cell::new(0),
            flow: Rc::new(flow::Flow::new(
                &focus_data_dir(),
                cfg_for_activate.day_stars,
            )),
            stars: stars.clone(),
            omni: omni.clone(),
            peek_card: peek_card.clone(),
            peek_gen: Rc::new(Cell::new(0)),
            recap_card: recap_card.clone(),
            daysky: daysky.clone(),
            kolam: kolam.clone(),
            frame: frame.clone(),
            top_handle: top_handle.clone(),
            settings: settings.clone(),
            lens: lens.clone(),
            extras: extras::Extras::new(),
        }));

        {
            let st = state.clone();
            let sky_c = sky.clone();
            frame.connect_corner(move |radius| {
 crate::crash::guard("corner", || {
                if let Some(s) = &sky_c {
                    s.set_corner(radius);
                }
                let _ = &st;
            });
});
        }
        sync_frame_room(&state);

        {
            let st = state.clone();
            calm::start(move || {
                reload::calm_changed(&st);
            });
        }

        views::wire(&state);
        views::wire_bar(&state);
        colourglue::start(&state, &overlay);
        extras::wire_settings(&state);
        userkeysglue::wire_mouse(&state);
        userkeysglue::greet(&state);
        kolamglue::wire(&state);
        kolamglue::recolor(&state);
        kolamglue::refresh(&state);
        {
            let st = state.clone();
            let st_closed = state.clone();
            let lv = state.borrow().lens.clone();
            lv.connect_copy(move |text, what| {
 crate::crash::guard("copy", || {
                if let Some(display) = gdk::Display::default() {
                    display.clipboard().set_text(text);
                }
                toast(&st, &format!("COPIED  \u{00b7}  {}", what), 2000);
            });
});
            lv.connect_closed(move || {
 crate::crash::guard("closed", || {
                crate::focus_focus_terminal(&st_closed);
            });
});
        }

        {
            let st = state.clone();
            let ds = daysky.clone();
            crate::timers::timeout_add_local_once(Duration::from_millis(50), move || {
                let (items, now, off, home, accent) = {
                    let s = st.borrow();
                    let now = session_now_secs();
                    let off = match glib::DateTime::now_local() {
                        Ok(dt) => dt.utc_offset().as_seconds(),
                        Err(_) => 0,
                    };
                    let home = std::env::var("HOME").unwrap_or_default();
                    let accent = s.theme.accent.to_string();
                    let today = views::work_day_start(now, off);
                    let items = views::items_for_day(today, now, off);
                    (items, now, off, home, accent)
                };
                ds.set(items, now, off, &home, &accent);
            });
        }

        {
            let st = state.clone();
            findbar.connect_changed(move |text, opts| crate::crash::guard("changed", || {
                textglue::find_changed(&st, text, opts)
            }).unwrap_or_default());
        }
        {
            let st = state.clone();
            findbar.connect_step(move |down| crate::crash::guard("step", || {
                textglue::find_step(&st, down)
            }).unwrap_or_default());
        }
        {
            let st = state.clone();
            findbar.connect_enter(move || crate::crash::guard("enter", || {
                textglue::find_enter(&st)
            }).unwrap_or(false));
        }
        {
            let st = state.clone();
            findbar.connect_closed(move || {
 crate::crash::guard("closed", || {
                textglue::find_closed(&st);
                focus_focus_terminal(&st);
            });
});
        }
        {
            let st = state.clone();
            askbar.connect_ask(move |query| {
 crate::crash::guard("ask", || {
                action_ask_query(&st, query);
            });
});
        }
        {
            let st = state.clone();
            askbar.connect_use(move |cmd| {
 crate::crash::guard("use", || {
                let term = active_term(&st);
                if let Some(t) = term {
                    t.set_prompt_text(cmd);
                    let panes = {
                        let s = st.borrow();
                        active_tab(&s).map(|t| t.panes.clone())
                    };
                    if let Some(p) = panes {
                        p.focus_active();
                    }
                }
            });
});
        }
        {
            let st = state.clone();
            askbar.connect_closed(move || {
 crate::crash::guard("closed", || {
                let req = st.borrow().ai_request.borrow_mut().take();
                if let Some(r) = req {
                    r.cancel();
                }
                let panes = {
                    let s = st.borrow();
                    active_tab(&s).map(|t| t.panes.clone())
                };
                if let Some(p) = panes {
                    p.focus_active();
                }
                focus_focus_terminal(&st);
            });
});
        }

        {
            let st = state.clone();
            focus_jot_entry.connect_activate(move |entry| {
 crate::crash::guard("activate", || {
                let text = entry.text().to_string();
                entry.set_text("");
                entry.set_visible(false);
                focus_jot_text(&st, &text);
                focus_focus_terminal(&st);
            });
});
        }
        {
            let st = state.clone();
            let entry_c = focus_jot_entry.clone();
            let key = EventControllerKey::new();
            key.connect_key_pressed(move |_c, keyval, _kc, _mods| crate::crash::guard("key_pressed", || {
                if keyval == gdk::Key::Escape {
                    entry_c.set_text("");
                    entry_c.set_visible(false);
                    focus_focus_terminal(&st);
                    return glib::Propagation::Stop;
                }
                glib::Propagation::Proceed
            }).unwrap_or(glib::Propagation::Proceed));
            focus_jot_entry.add_controller(key);
        }

        {
            let st = state.clone();
            keys_overlay.connect_run(move |id| crate::crash::guard("run", || {
                run_action(&st, id, None, coach::Via::Overlay)
            }).unwrap_or_default());
        }
        {
            let st = state.clone();
            keys_overlay.connect_closed(move || {
 crate::crash::guard("closed", || {
                let panes = {
                    let s = st.borrow();
                    active_tab(&s).map(|t| t.panes.clone())
                };
                if let Some(p) = panes {
                    p.focus_active();
                }
                focus_focus_terminal(&st);
            });
});
        }
        {
            let st = state.clone();
            sshpick.connect_pick(move |alias| {
 crate::crash::guard("pick", || {
                let data_dir = focus_data_dir();
                sshpick::remember(&data_dir, alias);
                let ssh_command = st.borrow().cfg.ssh_command.clone();
                let cmd = match sshpick::ssh_command(&ssh_command, alias) {
                    Some(c) => c,
                    None => {
                        toast(&st, "NOT A VALID HOST NAME", 2500);
                        return;
                    }
                };
                add_tab(&st, None, Some(&cmd));
            });
});
        }
        {
            let st = state.clone();
            sshpick.connect_closed(move || {
 crate::crash::guard("closed", || {
                let panes = {
                    let s = st.borrow();
                    active_tab(&s).map(|t| t.panes.clone())
                };
                if let Some(p) = panes {
                    p.focus_active();
                }
                focus_focus_terminal(&st);
            });
});
        }

        {
            let st = state.clone();
            strip_view.connect_select(move |id| {
 crate::crash::guard("select", || {
                switch_to_tab(&st, id);
            });
});
        }
        {
            let st = state.clone();
            strip_view.connect_close(move |id| {
 crate::crash::guard("close", || {
                let terms = {
                    let s = st.borrow();
                    match find_tab_index(&s, id) {
                        Some(i) => s.tabs[i].panes.terms(),
                        None => Vec::new(),
                    }
                };
                let key = format!("tab:{}", id);
                if !close_guard(&st, key, &terms) {
                    return;
                }
                close_tab_by_id(&st, id);
                coach_after(&st, "close-tab", coach::Via::Click);
            });
});
        }
        {
            let st = state.clone();
            strip_view.connect_new(move || {
 crate::crash::guard("new", || {
                action_new_tab(&st);
            });
});
        }
        {
            let st = state.clone();
            strip_view.connect_moved(move |order| {
 crate::crash::guard("moved", || {
                let mut s = st.borrow_mut();
                let mut old: Vec<Tab> = std::mem::take(&mut s.tabs);
                let mut new_tabs = Vec::with_capacity(old.len());
                for id in order {
                    if let Some(pos) = old.iter().position(|t| t.id == *id) {
                        new_tabs.push(old.remove(pos));
                    }
                }
                new_tabs.append(&mut old);
                s.tabs = new_tabs;
            });
});
        }
        {
            let st = state.clone();
            strip_view.connect_renamed(move |id, name| {
 crate::crash::guard("renamed", || {
                {
                    let mut s = st.borrow_mut();
                    if let Some(t) = s.tabs.iter_mut().find(|t| t.id == id) {
                        t.name = name.map(|s| s.to_string());
                    }
                }
                let panes = {
                    let s = st.borrow();
                    active_tab(&s).map(|t| t.panes.clone())
                };
                if let Some(p) = panes {
                    p.focus_active();
                }
            });
});
        }
        {
            let st = state.clone();
            strip_view.connect_torn(move |id| {
 crate::crash::guard("torn", || {
                windowglue::torn(&st, id);
            });
});
        }
        {
            let st = state.clone();
            strip_view.connect_foreign(move |text| crate::crash::guard("foreign", || {
                windowglue::on_drop(&st, text)
            }).unwrap_or(false));
        }

        {
            let st = state.clone();
            let bar = state.borrow().topbar.clone();
            bar.connect_action(move |id| {
 crate::crash::guard("action", || {
                let _ = run_action(&st, id, None, coach::Via::Click);
            });
});
        }
        if state.borrow().voice.is_some() {
            let bar = state.borrow().topbar.clone();
            bar.set_voice_visible(true);
        }

        let restore_env = std::env::var("VAANAM_RESTORE").ok();
        let restore_forced = match restore_env.as_deref() {
            Some("1") => Some(true),
            Some("0") => Some(false),
            _ => None,
        };
        let no_restore_opts = opts_for_activate.exec.is_some()
            || opts_for_activate.script.is_some()
            || opts_for_activate.self_test
            || opts_for_activate.seconds.is_some()
            || opts_for_activate.shot.is_some()
            || opts_for_activate.cwd.is_some()
            || opts_for_activate.take.is_some()
            || opts_for_activate.workspace.is_some()
            || opts_for_activate.profile.is_some();
        let want_restore = if quick::is_quick() {
            false
        } else {
            match restore_forced {
                Some(v) => v,
                None => cfg_for_activate.restore_session && !no_restore_opts && !other_window,
            }
        };
        let mut restored = false;
        // Shells of a window that died, with their programs. Any normal window may take them.
        outglue::start(cfg_for_activate.session_log_days);
        let mut held = if cfg_for_activate.keep_shells && (want_restore || other_window || quick::is_quick()) { anchor::recover() } else { Vec::new() };
        let alive = held.len();
        let updated = (want_restore || other_window) && update::restarted();
        if want_restore && crash::ended_by_error() && held.is_empty() {
            let st = state.clone();
            crate::timers::timeout_add_local_once(Duration::from_millis(1500), move || {
                let text = "VAANAM ENDED WITH AN ERROR LAST TIME  \u{00b7}  YOUR TABS ARE BACK  \u{00b7}  SEE CRASH.LOG IN ~/.LOCAL/SHARE/VAANAM";
                toast(&st, text, 9000);
            });
        }
        if want_restore {
            if let Some(sess) = session::load(&session_path()) {
                if session::worth_restoring(&sess) || !held.is_empty() {
                    let now = session_now_secs();
                    let mut opened = 0usize;
                    let mut active_id: Option<usize> = None;
                    let mut total_panes = 0usize;
                    for (i, tab) in sess.tabs.iter().enumerate() {
                        if let Some(id) = restore_tab(&state, tab, sess.saved_at, now, sess.pids.get(i).map_or(&[][..], |p| p), &mut held) {
                            total_panes += tab.layout.pane_count();
                            if i == sess.active_tab {
                                active_id = Some(id);
                            }
                            opened += 1;
                        }
                    }
                    if opened > 0 {
                        restored = true;
                        state.borrow().session_restored.set(true);
                        if let Some(id) = active_id {
                            switch_to_tab(&state, id);
                        }
                        if sess.maximized {
                            state.borrow().window.maximize();
                        } else if let (Some(w), Some(h)) = (sess.width, sess.height) {
                            if (320..=10000).contains(&w) && (320..=10000).contains(&h) {
                                state.borrow().window.set_default_size(w, h);
                            }
                        }
                        let text = format!(
                            "RESTORED  \u{00b7}  {} TABS  \u{00b7}  {} PANES",
                            opened, total_panes
                        );
                        toast(&state, &text, 3500);
                    }
                }
            }
        }
        // Shells that the saved session does not know (opened just before the end): a tab for each.
        for h in held {
            restored = true;
            add_tab_restored(&state, None, None, None, None, Some(h));
        }
        if alive > 0 {
            let st = state.clone();
            crate::timers::timeout_add_local_once(Duration::from_millis(1800), move || {
                let what = if alive == 1 { "YOUR SHELL IS STILL RUNNING".to_string() } else { format!("YOUR {} SHELLS ARE STILL RUNNING", alive) };
                let why = if updated { format!("VAANAM {}", env!("CARGO_PKG_VERSION")) } else { "THE LAST WINDOW DIED".to_string() };
                toast(&st, &format!("{}  \u{00b7}  {}", why, what), 8000);
            });
        }
        if let Some(w) = &opts_for_activate.workspace {
            restored = windowglue::open_here(&state, w) || restored;
        }
        if let Some((from, tab)) = opts_for_activate.take.as_deref().and_then(handoff::parse_take) {
            restored = windowglue::pull(&state, from, tab) || restored;
        }
        if !restored {
            let opened = match &opts_for_activate.profile {
                Some(name) => colourglue::open_profile(&state, name),
                None => false,
            };
            if !opened {
                add_tab(
                    &state,
                    opts_for_activate.cwd.as_deref(),
                    opts_for_activate.exec.as_deref(),
                );
            }
        }

        startline::mark("first tab made");
        // The socket must be there before the first shell can ask for it.
        ctlglue::start(&state);
        anchor::end_early();
        if opts_for_activate.take.is_none() && opts_for_activate.workspace.is_none() {
            startsize::start_shell(&state);
        }
        {
            let st = state.clone();
            let started = Instant::now();
            crate::timers::timeout_add_local(Duration::from_millis(250), move || {
                let frames = {
                    let s = st.borrow();
                    s.sky.as_ref().map(|sky| sky.stats().frames)
                };
                if !start_is_over(started.elapsed(), frames) {
                    return glib::ControlFlow::Continue;
                }
                end_well_on_signals(&st);
                glib::ControlFlow::Break
            });
        }
        windowglue::start(&state);
        areas::start(&state);

        if opts_for_activate.script.is_some() {
            let s = state.borrow();
            for t in s.tabs.iter() {
                for term in t.panes.terms() {
                    term.ghost().set_require_focus(false);
                }
            }
        }

        if input_locked.get() {
            let s = state.borrow();
            for t in s.tabs.iter() {
                for term in t.panes.terms() {
                    term.set_input_enabled(false);
                }
            }
        }

        // Key controller in capture phase so the terminal does not consume shortcuts.
        let key = EventControllerKey::new();
        key.set_propagation_phase(gtk4::PropagationPhase::Capture);
        {
            let st = state.clone();
            key.connect_key_pressed(move |_controller, keyval, _keycode, mods| crate::crash::guard("key_pressed", || {
                if st.borrow().input_locked.get() {
                    return glib::Propagation::Stop;
                }
                {
                    let card = st.borrow().recap_card.clone();
                    if card.is_shown() {
                        card.hide();
                    }
                }
                if matches!(keyval, gdk::Key::Return | gdk::Key::KP_Enter | gdk::Key::ISO_Enter)
                    && ctlglue::holds_enter(&st)
                {
                    return glib::Propagation::Stop;
                }
                if keyval != gdk::Key::Return && keyval != gdk::Key::KP_Enter {
                    if let Some(t) = active_term(&st) {
                        t.clear_risk();
                    }
                }
                if keyval == gdk::Key::Escape
                    || (keyval == gdk::Key::c
                        && mods.contains(gdk::ModifierType::CONTROL_MASK)
                        && !mods.contains(gdk::ModifierType::SHIFT_MASK)
                        && !mods.contains(gdk::ModifierType::ALT_MASK)
                        && !mods.contains(gdk::ModifierType::SUPER_MASK)
                        && !mods.contains(gdk::ModifierType::META_MASK))
                {
                    drop_again_note(&st);
                }
                let jot_entry = st.borrow().focus_jot_entry.clone();
                if gtk4::prelude::WidgetExt::is_visible(&jot_entry) {
                    return glib::Propagation::Proceed;
                }
                if windowglue::naming() {
                    return glib::Propagation::Proceed;
                }
                focus_note_input(&st);
                let ctrl = mods.contains(gdk::ModifierType::CONTROL_MASK);
                let shift = mods.contains(gdk::ModifierType::SHIFT_MASK);
                let alt = mods.contains(gdk::ModifierType::ALT_MASK);
                let cmd = mods.contains(gdk::ModifierType::SUPER_MASK)
                    || mods.contains(gdk::ModifierType::META_MASK);
                let mac = crate::os::is_mac();
                let text_keys = st.borrow().cfg.mac_text_keys;

                // Voice cancel on Esc while listening or thinking.
                if keyval == gdk::Key::Escape {
                    if voice_cancel_if_active(&st) {
                        return glib::Propagation::Stop;
                    }
                }

                // A file card is open: Esc closes it and does not go to the shell; other keys close it too.
                {
                    let card = st.borrow().peek_card.clone();
                    if card.is_open() && !matches!(keyval, gdk::Key::Control_L | gdk::Key::Control_R | gdk::Key::Shift_L
                        | gdk::Key::Shift_R | gdk::Key::Alt_L | gdk::Key::Alt_R | gdk::Key::Super_L | gdk::Key::Super_R
                        | gdk::Key::Meta_L | gdk::Key::Meta_R)
                        && !(ctrl || cmd)
                    {
                        card.hide_because("key");
                        bump_peek_gen(&st);
                        if keyval == gdk::Key::Escape {
                            return glib::Propagation::Stop;
                        }
                    }
                }

                // Star map open: send keys to it first; close on Esc.
                if views::is_open(&st) {
                    let key_name = normalize_key(keyval);
                    let mut shift_eff = shift;
                    if key_name == "+" || key_name == "-" {
                        shift_eff = false;
                    }
                    if let Some(id) = keymap::action_for(
                        ctrl,
                        shift_eff,
                        alt,
                        cmd,
                        &key_name,
                        mac,
                        &is_supported,
                    ) {
                        if id == "starmap" {
                            views::close(&st);
                            return glib::Propagation::Stop;
                        }
                    }
                    if let Some(name) = views::key_name(keyval) {
                        let _ = views::send_key(&st, &name);
                    }
                    return glib::Propagation::Stop;
                }

                // Kolam of the day open: the same rule.
                {
                    let kv = st.borrow().kolam.view.clone();
                    if kv.is_open() {
                        let same = keymap::action_for(ctrl, shift, alt, cmd, &normalize_key(keyval), mac, &is_supported)
                            == Some("kolam-day");
                        if same {
                            kolamglue::toggle(&st);
                        } else if let Some(name) = keyval.name() {
                            let _ = kolamglue::key(&st, &name);
                        }
                        return glib::Propagation::Stop;
                    }
                }

                if let Some(p) = areas::card_key(&st, keyval, ctrl, shift, alt, cmd) {
                    return p;
                }

                // Settings open: Esc closes, the shortcut closes, everything else goes to it.
                {
                    let sv = st.borrow().settings.clone();
                    if sv.is_open() {
                        if !is_modifier_key(keyval) && userkeysglue::settings_press(&st, keyval, ctrl, shift, alt, cmd) {
                            return glib::Propagation::Stop;
                        }
                        if keyval == gdk::Key::Escape {
                            sv.key("Esc");
                            return glib::Propagation::Stop;
                        }
                        let key_name = normalize_key(keyval);
                        let mut shift_eff = shift;
                        if key_name == "+" || key_name == "-" {
                            shift_eff = false;
                        }
                        if let Some(id) = keymap::action_for(
                            ctrl,
                            shift_eff,
                            alt,
                            cmd,
                            &key_name,
                            mac,
                            &is_supported,
                        ) {
                            if id == "settings" {
                                sv.close();
                                return glib::Propagation::Stop;
                            }
                        }
                        return glib::Propagation::Proceed;
                    }
                }

                // Lens open: Esc closes, the shortcut closes, everything else goes to it.
                {
                    let lv = st.borrow().lens.clone();
                    if lv.is_open() {
                        if keyval == gdk::Key::Escape {
                            lv.key("Esc");
                            return glib::Propagation::Stop;
                        }
                        let key_name = normalize_key(keyval);
                        let mut shift_eff = shift;
                        if key_name == "+" || key_name == "-" {
                            shift_eff = false;
                        }
                        if let Some(id) = keymap::action_for(
                            ctrl,
                            shift_eff,
                            alt,
                            cmd,
                            &key_name,
                            mac,
                            &is_supported,
                        ) {
                            if id == "lens" {
                                lv.close();
                                return glib::Propagation::Stop;
                            }
                        }
                        return glib::Propagation::Proceed;
                    }
                }

                // Letter labels open: keys go to the grab layer.
                {
                    let ex = st.borrow().extras.clone();
                    if ex.grab.is_open() {
                        // Alt+letter opens the hit, a plain letter copies it.
                        if !(alt && extras::grab_open_key(&st, keyval)) {
                            let _ = extras::grab_key(&st, keyval, shift);
                        }
                        return glib::Propagation::Stop;
                    }
                }

                if keyval == gdk::Key::Escape && !ctrl && !alt && !shift && !cmd && bulkglue::esc(&st) {
                    return glib::Propagation::Stop;
                }

                // Completion list open: keys go to the list.
                {
                    let ex = st.borrow().extras.clone();
                    if ex.pop.is_open() {
                        if extras::complete_key(&st, keyval, ctrl, alt, shift, cmd) {
                            return glib::Propagation::Stop;
                        }
                    }
                }

                // Overlay open: Esc closes, everything else goes to the entry.
                {
                    let ov = st.borrow().keys_overlay.clone();
                    if ov.is_open() {
                        if keyval == gdk::Key::Escape {
                            ov.close();
                            return glib::Propagation::Stop;
                        }
                        return glib::Propagation::Proceed;
                    }
                }

                // Find bar open: let its entry handle keys, but keep the find shortcut.
                {
                    let fb = st.borrow().findbar.clone();
                    if fb.is_open() {
                        let mac = keymap::is_mac();
                        let is_find = keymap::action_for(ctrl, shift, alt, cmd, &normalize_key(keyval), mac, &is_supported) == Some("find");
                        if is_find {
                            action_find(&st);
                            return glib::Propagation::Stop;
                        }
                        return glib::Propagation::Proceed;
                    }
                }

                // Copy mode: the program gets no key.
                if textglue::copy_open(&st) {
                    if textglue::copy_key(&st, keyval, ctrl, shift, alt, cmd) {
                        return glib::Propagation::Stop;
                    }
                }

                // Ask card open: let its entry handle keys.
                {
                    let ab = st.borrow().askbar.clone();
                    if ab.is_open() {
                        return glib::Propagation::Proceed;
                    }
                }

                // SSH picker open: let its entry handle keys.
                {
                    let sp = st.borrow().sshpick.clone();
                    if sp.is_open() {
                        return glib::Propagation::Proceed;
                    }
                }

                // One bar open: let its entry handle keys.
                {
                    let omni = st.borrow().omni.clone();
                    if omni.is_open() {
                        return glib::Propagation::Proceed;
                    }
                }

                // Colours or profiles picker open: let its entry handle keys.
                if colourglue::is_open() {
                    return glib::Propagation::Proceed;
                }

                if let Some(p) = areas::key(&st, keyval, ctrl, shift, alt, cmd) {
                    return p;
                }

                // Keys that the user changed, own entries and the prefix key.
                match userkeysglue::key(&st, keyval, ctrl, shift, alt, cmd) {
                    userkeysglue::Use::Done => return glib::Propagation::Stop,
                    userkeysglue::Use::Shell => return glib::Propagation::Proceed,
                    userkeysglue::Use::Go => {}
                }

                // Ctrl+Enter, on a Mac Cmd+Enter: take the answer. Before the plain Enter, which would run the line.
                if (keyval == gdk::Key::Return || keyval == gdk::Key::KP_Enter)
                    && crate::os::takes_answer(crate::os::is_mac(), ctrl, shift, alt, cmd)
                {
                    let taken = ghost_key(&st, "CtrlEnter");
                    return if taken || cmd { glib::Propagation::Stop } else { glib::Propagation::Proceed };
                }

                // Ghost keys first, for the active tab.
                if !ctrl && !shift && !alt {
                    if keyval == gdk::Key::Tab || keyval == gdk::Key::ISO_Left_Tab {
                        if ghost_key(&st, "Tab") {
                            return glib::Propagation::Stop;
                        }
                        note_typed_active(&st);
                        return glib::Propagation::Proceed;
                    }
                    // Cmd+Right goes on to the Mac text keys (end of the line).
                    if !cmd && (keyval == gdk::Key::Right || keyval == gdk::Key::End) {
                        if ghost_key(&st, "Right") {
                            return glib::Propagation::Stop;
                        }
                        note_typed_active(&st);
                        return glib::Propagation::Proceed;
                    }
                    if keyval == gdk::Key::Escape {
                        let vi = active_term(&st).is_some_and(|t| t.ghost().is_vi());
                        if ghost_key(&st, "Esc") && !vi {
                            return glib::Propagation::Stop;
                        }
                        note_typed_active(&st);
                        return glib::Propagation::Proceed;
                    }
                    if keyval == gdk::Key::Return || keyval == gdk::Key::KP_Enter {
                        let (line, term) = {
                            let s = st.borrow();
                            match active_tab(&s) {
                                Some(t) => {
                                    let term = t.panes.active();
                                    let line = term.ghost().typed();
                                    (line, Some(term))
                                }
                                None => (None, None),
                            }
                        };
                        if !cmd {
                            if let (Some(line), Some(term)) = (&line, &term) {
                                if !line.is_empty() && term.check_risk(line) {
                                    return glib::Propagation::Stop;
                                }
                            }
                        }
                        let consumed = ghost_key(&st, "Enter");
                        if !consumed {
                            if let Some(line) = line {
                                if !line.is_empty() {
                                    let s = st.borrow();
                                    if let Some(t) = active_tab(&s) {
                                        let cwd = t.panes.active().cwd();
                                        s.focus.borrow_mut().note_command(&line, cwd.as_deref());
                                    }
                                }
                            }
                        }
                        return glib::Propagation::Proceed;
                    }
                }
                if ctrl && !shift && !alt && keyval == gdk::Key::Right {
                    if ghost_key(&st, "CtrlRight") {
                        return glib::Propagation::Stop;
                    }
                    note_typed_active(&st);
                    return glib::Propagation::Proceed;
                }
                if crate::os::is_mac()
                    && shift
                    && !ctrl
                    && !alt
                    && !cmd
                    && (keyval == gdk::Key::Return || keyval == gdk::Key::KP_Enter)
                {
                    if ghost_key(&st, "CtrlEnter") {
                        return glib::Propagation::Stop;
                    }
                }

                // macOS text keys: Option/Cmd with arrows and Backspace (os::mac_text_key).
                {
                    let name = normalize_key(keyval);
                    if mac_text_key_action(&st, &name, ctrl, shift, alt, cmd) {
                        return glib::Propagation::Stop;
                    }
                }

                if omarchyglue::key(&st, keyval, ctrl, shift, alt, cmd) {
                    return glib::Propagation::Stop;
                }
                if omarchyglue::for_the_program(&st, keyval, ctrl, shift, alt, cmd) {
                    note_typed_active(&st);
                    return glib::Propagation::Proceed;
                }

                // Alt+Arrow pane navigation.
                if crate::os::pane_nav_mods(mac, text_keys, ctrl, shift, alt, cmd) {
                    let dir = match keyval {
                        gdk::Key::Left => Some(Dir::Left),
                        gdk::Key::Right => Some(Dir::Right),
                        gdk::Key::Up => Some(Dir::Up),
                        gdk::Key::Down => Some(Dir::Down),
                        _ => None,
                    };
                    if let Some(d) = dir {
                        let panes = {
                            let s = st.borrow();
                            active_tab(&s).map(|t| t.panes.clone())
                        };
                        if let Some(p) = panes {
                            p.focus_dir(d);
                        }
                        return glib::Propagation::Stop;
                    }
                }

                // Table lookup.
                let key_name = normalize_key(keyval);
                let mut shift_eff = shift;
                if key_name == "+" || key_name == "-" {
                    shift_eff = false;
                }
                let digit = if key_name.len() == 1 && key_name.as_bytes()[0].is_ascii_digit() {
                    key_name.parse::<usize>().ok()
                } else {
                    None
                };
                if let Some(id) =
                    keymap::action_for(ctrl, shift_eff, alt, cmd, &key_name, mac, &is_supported)
                {
                    run_action(&st, id, digit, coach::Via::Key);
                    return glib::Propagation::Stop;
                }

                if !is_modifier_key(keyval) {
                    note_typed_active(&st);
                }
                glib::Propagation::Proceed
            }).unwrap_or(glib::Propagation::Proceed));
        }
        win.add_controller(key);

        // Pointer motion for parallax.
        let motion = EventControllerMotion::new();
        {
            let sky = sky.clone();
            let area = sky.as_ref().map(|s| s.widget().clone());
            motion.connect_motion(move |_c, x, y| {
 crate::crash::guard("motion", || {
                if let (Some(s), Some(a)) = (&sky, &area) {
                    let w = a.width().max(1) as f32;
                    let h = a.height().max(1) as f32;
                    s.set_pointer((x as f32 / w).clamp(0.0, 1.0), (y as f32 / h).clamp(0.0, 1.0));
                }
            });
});
        }
        win.add_controller(motion);

        // Window focus -> sky active state.
        {
            let sky = sky.clone();
            let st = state.clone();
            win.connect_is_active_notify(move |w| {
 crate::crash::guard("is_active_notify", || {
                let active = w.is_active();
                if let Some(s) = &sky {
                    s.set_active(active);
                }
                {
                    let s = st.borrow();
                    s.focus.borrow_mut().note_window(active);
                }
                if active {
                    focus_terminal_if_free(&st);
                }
                let rest = window_rest(&st);
                crate::timers::set_rest(rest);
            });
});
        }

        // Window suspended -> rest state.
        {
            let st = state.clone();
            win.connect_suspended_notify(move |_w| {
 crate::crash::guard("suspended_notify", || {
                let st2 = st.clone();
                crate::timers::idle_add_local_once(move || {
                    let rest = window_rest(&st2);
                    crate::timers::set_rest(rest);
                });
            });
});
        }

        // Fullscreen changes move the frame room.
        {
            let st = state.clone();
            win.connect_notify_local(Some("fullscreen"), move |_w, _| {
 crate::crash::guard("notify_local", || {
                sync_frame_room(&st);
            });
});
        }

        // Cursor position to the shader, 20 times a second while focused.
        {
            let st = state.clone();
            crate::timers::paced(crate::timers::Pace { front: 50, back: 0, hidden: 0 }, move || {
                let (focused, sky, cursor) = {
                    let s = st.borrow();
                    let focused = s.window.is_active();
                    let sky = s.sky.clone();
                    let cursor = active_tab(&s).and_then(|t| t.panes.active().cursor_norm());
                    (focused, sky, cursor)
                };
                if let Some(s) = sky {
                    if focused {
                        if let Some((x, y)) = cursor {
                            s.set_cursor(x, y, true);
                        } else {
                            s.set_cursor(0.0, 0.0, false);
                        }
                    } else {
                        s.set_cursor(0.0, 0.0, false);
                    }
                }
                glib::ControlFlow::Continue
            });
        }

        // Keep the HUD folder in sync while the panel is visible.
        {
            let st = state.clone();
            let hidden_ms = if crate::os::is_mac() { 1000 } else { 0 };
            crate::timers::paced(crate::timers::Pace { front: 1000, back: 1000, hidden: hidden_ms }, move || {
                if crate::os::is_mac() {
                    let st2 = st.clone();
                    crate::timers::idle_add_local_once(move || {
                        crate::timers::set_rest(window_rest(&st2));
                    });
                }
                let (hud, term) = {
                    let s = st.borrow();
                    let hidden = match &s.sky {
                        Some(sky) => sky.is_suspended(),
                        None => s.window.is_suspended(),
                    };
                    s.hud.set_rest(hidden);
                    if !s.hud.is_shown() || hidden {
                        return glib::ControlFlow::Continue;
                    }
                    (s.hud.clone(), active_tab(&s).map(|t| t.panes.active()))
                };
                let cwd = term.and_then(|t| t.cwd());
                hud.set_cwd(cwd.as_deref());
                glib::ControlFlow::Continue
            });
        }

        // Reading light: measure the active tab once a second, for changes that no output tells.
        {
            let st = state.clone();
            crate::timers::paced(crate::timers::Pace { front: 1000, back: 1000, hidden: 0 }, move || {
                readlight::measure_and_apply(&st);
                glib::ControlFlow::Continue
            });
        }
        {
            let st2 = state.clone();
            crate::timers::paced(crate::timers::Pace { front: 200, back: 500, hidden: 0 }, move || {
                let (sky, hud, zen, shown, overlay) = {
                    let s = st2.borrow();
                    (
                        s.sky.clone(),
                        s.hud.clone(),
                        s.zen.get(),
                        s.window.is_visible(),
                        s.overlay.clone(),
                    )
                };
                if !shown {
                    return glib::ControlFlow::Continue;
                }
                if let Some(s) = sky {
                    let rect = if zen { None } else { hud.panel_rect(&overlay) };
                    s.set_panel_glass(rect);
                }
                glib::ControlFlow::Continue
            });
        }

        // Refresh tab titles.
        {
            let st = state.clone();
            let name_window = tiled && opts_for_activate.title.is_none();
            crate::timers::paced(crate::timers::Pace { front: 500, back: 1000, hidden: 2000 }, move || {
                let (sv, updates) = {
                    let mut s = st.borrow_mut();
                    let sv = s.strip_view.clone();
                    let mut updates = Vec::new();
                    for t in s.tabs.iter_mut() {
                        let title = t.panes.active().title();
                        if title != t.title {
                            t.title = title.clone();
                            updates.push((t.id, title));
                        }
                    }
                    (sv, updates)
                };
                for (id, title) in updates {
                    sv.set_title(id, &title);
                }
                paneglue::tick(&st);
                if name_window {
                    omarchyglue::name_window(&st);
                }
                let moon = {
                    let line = flow::debug_line(&st);
                    parse_moon(&line)
                };
                if let Some(p) = moon {
                    let tab_id = {
                        let s = st.borrow();
                        s.tabs
                            .iter()
                            .find(|t| t.panes.terms().iter().any(|term| term.pid() == p.1))
                            .map(|t| t.id)
                    };
                    if let Some(tid) = tab_id {
                        set_pane_mood(&st, tid, p.1, tabview::Mood::Running { frac: Some(p.0) });
                    }
                }
                glib::ControlFlow::Continue
            });
        }

        // Close the small views when the window is resized.
        {
            let st = state.clone();
            let last = Rc::new(Cell::new((0i32, 0i32)));
            win.connect_default_width_notify(move |w| {
 crate::crash::guard("default_width_notify", || {
                let size = (w.width(), w.height());
                if last.get() != size {
                    last.set(size);
                    let ex = st.borrow().extras.clone();
                    if ex.pop.is_open() {
                        ex.pop.hide();
                    }
                    if ex.grab.is_open() {
                        ex.grab.hide();
                    }
                }
            });
});
        }

        // First-frame report.
        if let Some(s) = sky.clone() {
            let started = Instant::now();
            crate::timers::timeout_add_local(Duration::from_millis(5), move || {
                let stats = s.stats();
                if stats.frames > 0 {
                    startline::mark("first frame of the sky seen");
                    println!("FIRST-FRAME {}", proc_start.elapsed().as_millis());
                    return glib::ControlFlow::Break;
                }
                if started.elapsed() >= Duration::from_secs(10) {
                    println!("FIRST-FRAME none");
                    return glib::ControlFlow::Break;
                }
                glib::ControlFlow::Continue
            });
        }

        // Optional screenshot: whole window content via WidgetPaintable.
        if let Some(path) = opts_for_activate.shot.clone() {
            let overlay_shot = overlay.clone();
            let win_shot = win.clone();
            let shot_at = opts_for_activate.shot_at;
            crate::timers::timeout_add_local(Duration::from_secs_f64(shot_at), move || {
                take_shot(&overlay_shot, &win_shot, &path);
                glib::ControlFlow::Break
            });
        }

        // Self-test of all shaders.
        if opts_for_activate.self_test {
            let sky = sky.clone();
            crate::timers::timeout_add_local(Duration::from_millis(500), move || {
                let results = match &sky {
                    Some(s) => s.compile_all(),
                    None => Vec::new(),
                };
                let total = results.len();
                let mut ok = 0usize;
                for (name, res) in results {
                    match res {
                        Ok(()) => {
                            ok += 1;
                            println!("SHADER {} OK", name);
                        }
                        Err(e) => {
                            let first = e.lines().next().unwrap_or("");
                            println!("SHADER {} FAIL {}", name, first);
                        }
                    }
                }
                println!("SELFTEST {}/{}", ok, total);
                println!("GHOST engine OK {} commands", SuggestEngine::table_len());
                println!("KEYS table OK {} rows", keymap::all().len());
                println!(
                    "NL OK {} recipes {} patterns",
                    nl::recipe_count(),
                    nl::pattern_count()
                );
                println!("{}", nl::Router::new().model_line());
                let ai_line = if ai_on {
                    let host = ai_base_for_test
                        .split("://")
                        .nth(1)
                        .unwrap_or(&ai_base_for_test)
                        .split('/')
                        .next()
                        .unwrap_or("");
                    format!("AI on {}", host)
                } else {
                    "AI off".to_string()
                };
                println!("{}", ai_line);
                let code = if ok == total && total > 0 { 0 } else { 1 };
                routermodel::shutdown();
                std::process::exit(code);
            });
        }

        // Scripted run: steps executed on a glib timeout after the first frame.
        if let Some(script) = opts_for_activate.script.clone() {
            let st_script = state.clone();
            let started = Instant::now();
            crate::timers::timeout_add_local(Duration::from_millis(5), move || {
                let ready = match &st_script.borrow().sky {
                    Some(s) => s.stats().frames > 0,
                    None => true,
                };
                if ready {
                    run_script(&script, st_script.clone());
                    return glib::ControlFlow::Break;
                }
                if started.elapsed() >= Duration::from_millis(1500) {
                    eprintln!("vaanam-rs: script starts without a sky frame");
                    run_script(&script, st_script.clone());
                    return glib::ControlFlow::Break;
                }
                glib::ControlFlow::Continue
            });
        }

        // Timed run: wall-clock glib timeout, independent of frame ticks.
        if let Some(secs) = opts_for_activate.seconds {
            let sky = sky.clone();
            crate::timers::timeout_add_local(Duration::from_secs_f64(secs), move || {
                let (frames, ticks) = match &sky {
                    Some(s) => {
                        let st = s.stats();
                        (st.frames, st.ticks)
                    }
                    None => (0, 0),
                };
                let fps = if secs > 0.0 { frames as f64 / secs } else { 0.0 };
                let cpu = if secs > 0.0 {
                    sky::cpu_seconds() / secs * 100.0
                } else {
                    0.0
                };
                println!(
                    "FRAMES {} SECONDS {:.1} FPS {:.1} TICKS {} CPU {:.1}",
                    frames, secs, fps, ticks, cpu
                );
                routermodel::shutdown();
                std::process::exit(0);
            });
        }

        if tiled {
            win.set_size_request(120, 60);
        } else {
            win.set_size_request(480, 300);
        }
        startline::mark("wired");
        win.present();
        startline::mark("window shown");

        {
            let st = state.clone();
            crate::timers::idle_add_local_once(move || {
                focus_terminal_if_free(&st);
            });
        }
        {
            let st = state.clone();
            crate::timers::timeout_add_local_once(Duration::from_millis(150), move || {
                focus_terminal_if_free(&st);
            });
        }

        if let Some(s) = &sky {
            s.play_intro();
        }

        if crate::os::is_mac() {
            let st = state.clone();
            appmenu::install(
                app,
                &win,
                &is_supported,
                true,
                move |id| {
                    let _ = run_action(&st, id, None, coach::Via::Click);
                },
            );
            win.set_show_menubar(false);
        }

        // Config file monitor.
        {
            let watch = std::env::var("VAANAM_CONFIG_WATCH").unwrap_or_default();
            if watch != "off" {
                let dir = config_dir_path();
                let _ = std::fs::create_dir_all(&dir);
                if watch != "look" {
                    let path = dir.join("config.json");
                    let file = gio::File::for_path(&path);
                    match file.monitor_file(gio::FileMonitorFlags::WATCH_MOVES, gio::Cancellable::NONE) {
                        Ok(mon) => {
                            let st = state.clone();
                            mon.connect_changed(move |_m, _f, _o, _e| {
 crate::crash::guard("changed", || {
                                schedule_config_reload(&st);
                            });
});
                            state.borrow_mut().config_monitor = Some(mon);
                        }
                        Err(e) => eprintln!("vaanam-rs: config monitor: {}", e),
                    }
                }
                let st = state.clone();
                filewatch::watch(
                    vec![dir.join("config.json"), dir.join("local.json")],
                    move || schedule_config_reload(&st),
                );
            }
        }

        // Periodic session save.
        if state.borrow().session_save_ok.get() || other_window {
            schedule_session_timer(&state);
        }

        meteorglue::start(&state);
        updateglue::start(&state, (opts_for_activate.script.is_some() && std::env::var("VAANAM_TEST_UPDATE").is_err()) || opts_for_activate.self_test || opts_for_activate.seconds.is_some() || opts_for_activate.shot.is_some());
        omarchyglue::start(&state);

        // First-run hint.
        {
            let first_run_env = std::env::var("VAANAM_FIRST_RUN").ok();
            let forced = first_run_env.as_deref() == Some("1");
            let quiet = opts_for_activate.script.is_some()
                || opts_for_activate.exec.is_some()
                || opts_for_activate.self_test
                || opts_for_activate.seconds.is_some()
                || opts_for_activate.shot.is_some();
            let marker = first_run_marker();
            let marker_exists = marker.is_file();
            let should_hint = if forced {
                true
            } else {
                !quiet && !config_file_exists() && !marker_exists
            };
            if should_hint {
                schedule_first_run_hint(&state);
            }
        }

        {
            let st = state.clone();
            win.connect_close_request(move |_| crate::crash::guard("close_request", || {
                if st.borrow().close_guard_skip.get() {
                    st.borrow().close_guard_skip.set(false);
                    let s = st.borrow();
                    s.focus.borrow_mut().save();
                    anchor::bye();
                    return glib::Propagation::Proceed;
                }
                let terms = all_terms(&st);
                if !close_guard(&st, "window".to_string(), &terms) {
                    return glib::Propagation::Stop;
                }
                if owns_session(&st) {
                    save_session(&st);
                }
                st.borrow().session_lock.borrow_mut().take(); // the next start may restore
                anchor::bye();
                let s = st.borrow();
                s.focus.borrow_mut().save();
                glib::Propagation::Proceed
            }).unwrap_or(glib::Propagation::Proceed));
        }
    });
});

    app.connect_shutdown(|_| {
        anchor::bye();
        routermodel::shutdown();
    });

    app.run_with_args::<&str>(&[])
}
