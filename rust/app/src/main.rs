// Port of vaanam/app.py, vaanam/window.py and the stage-1 window wiring.
// Vaanam in Rust, stage 1: tabs, living skies, theme switch, config, reactive backdrop.

mod ai;
mod askbar;
mod coach;
mod config;
mod decide;
mod findbar;
mod focus;
mod focusbar;
mod ghost;
mod hud;
mod importer;
mod intents;
mod os;
mod keymap;
mod keys_overlay;
mod macwin;
mod nl;
mod panes;
mod routermap;
mod routermodel;
mod sky;
mod sshpick;
mod suggest;
mod sysinfo;
mod term;
mod themes;
mod topbar;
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

use std::cell::{Cell, RefCell};
use std::path::PathBuf;
use std::rc::{Rc, Weak};
use std::time::{Duration, Instant};

use gtk4::glib;
use gtk4::prelude::*;
use gtk4::{gdk, gio, Application, ApplicationWindow, Box as GtkBox, Button, CssProvider, EventControllerKey, EventControllerMotion, Orientation, Overlay, Stack};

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

const APP_ID: &str = "net.hd.VaanamRs";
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
}

fn parse_args() -> Opts {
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
    };
    let mut it = std::env::args().skip(1);
    while let Some(a) = it.next() {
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
            "--version" => o.version = true,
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
            other => eprintln!("vaanam-rs: unknown option: {}", other),
        }
    }
    o
}

fn usage() {
    println!("vaanam-rs [--theme NAME] [--exec CMD] [--cwd DIR] [--no-sky] [--no-hud] [--seconds N]");
    println!("          [--shot PATH] [--shot-at S] [--self-test] [--script STEPS]");
    println!("          [--nl TEXT] [--discover] [--import-terminals [--force]]");
    println!("          [--decide JSON|-] [--decide-run LINE] [--fix LINE [--exit N]]");
    println!("          [--version] [--help]");
    println!("script steps: newtab closetab next prev goto:N sky sky:NAME zoom+ zoom- zoom0");
    println!("              type:TEXT keys:TEXT press:KEY nl? ghost panes? topbar? text? lines?");
    println!("              shot:PATH hud? focus? state keys? toast? shortcuts find:TEXT find? cmds?");
    println!("              ask:TEXT ask? ssh ssh:TEXT ssh? explain filter:TEXT act:ID");
    println!("              actvia:HOW:ID coach? combo:TEXT risk? session? save quit wait:MS");
    println!("              moment:meteor[:S] moment:ember[:S] moment:moon:V|off moments?");
    println!("              moment:freeze moment:thaw flow? offer?");
    println!("              stars stars? stars:key:KEY stars:filter:TEXT");
    println!("              bar bar? bar:key:KEY bar:TEXT");
    println!("              jump:-1 jump:1 badges? lastout?");
    println!("              menu? drop:PATH[|PATH...] paste:TEXT peek peek:PATH peek?");
}

fn shader_dir() -> PathBuf {
    if let Ok(v) = std::env::var("VAANAM_SHADERS") {
        if !v.is_empty() {
            return PathBuf::from(v);
        }
    }
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            let p1 = dir.join("../share/vaanam/shaders");
            if p1.is_dir() {
                return p1;
            }
            let p2 = dir.join("../vaanam/shaders");
            if p2.is_dir() {
                return p2;
            }
        }
    }
    PathBuf::from(concat!(env!("CARGO_MANIFEST_DIR"), "/../../vaanam/shaders"))
}

struct Tab {
    id: usize,
    panes: Rc<PaneTree>,
    tab_box: GtkBox,
    title_button: Button,
    title: String,
}

struct State {
    window: ApplicationWindow,
    overlay: Overlay,
    stack: Stack,
    strip: GtkBox,
    topbar: Rc<topbar::TopBar>,
    tabs_box: GtkBox,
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
    session_save_ok: bool,
    close_guard_key: RefCell<Option<String>>,
    close_guard_at: Cell<Option<Instant>>,
    close_guard_skip: Cell<bool>,
    toast_label: gtk4::Label,
    toast_source: Rc<Cell<Option<glib::SourceId>>>,
    findbar: Rc<FindBar>,
    find_term: RefCell<Option<Rc<Term>>>,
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
}

fn apply_css(provider: &CssProvider, theme: &Theme) {
    let accent = theme.accent;
    let css = format!(
        r#"
window {{ background-color: transparent; }}
.term-page {{ background: transparent; }}
.tabstrip {{
    background-color: rgba(8, 10, 20, 0.55);
    border-radius: 10px;
    padding: 4px 6px;
}}
.tab {{
    background: transparent;
    border-radius: 8px;
    padding: 2px 4px;
}}
.tab.active-tab {{
    box-shadow: inset 0 -2px 0 {accent};
}}
.tab-title {{
    background: transparent;
    border: none;
    box-shadow: none;
    color: #dfe6f5;
    font-size: 12px;
    padding: 4px 8px;
}}
.tab-close {{
    background: transparent;
    border: none;
    box-shadow: none;
    color: #9fb4ff;
    font-size: 12px;
    padding: 2px 6px;
}}
.tab-close:hover {{ color: #ffffff; }}
.plus-button {{
    background: transparent;
    border: none;
    box-shadow: none;
    color: #dfe6f5;
    font-size: 14px;
    padding: 4px 8px;
}}
vte-terminal {{
    background-color: transparent;
    background-image: none;
}}
.vaanam-keys {{ background-color: rgba(8, 11, 20, 0.92); border-radius: 18px; border: 1px solid rgba(255,255,255,0.10); padding: 16px 20px; }}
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
"#
    );
    provider.load_from_string(&css);
}

fn active_tab(state: &State) -> Option<&Tab> {
    state.tabs.iter().find(|t| t.id == state.active_id)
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

fn update_tab_strip(state: &mut State) {
    state.strip.set_visible(!state.zen.get());
}

fn set_active_tab(state: &mut State, id: usize) {
    if find_tab_index(state, id).is_none() {
        return;
    }
    state.active_id = id;
    for t in state.tabs.iter() {
        if t.id == id {
            t.tab_box.add_css_class("active-tab");
        } else {
            t.tab_box.remove_css_class("active-tab");
        }
    }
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

fn close_tab_by_id(state: &Rc<RefCell<State>>, id: usize) {
    let mut close_window = false;
    {
        let mut st = state.borrow_mut();
        let idx = match find_tab_index(&st, id) {
            Some(i) => i,
            None => return,
        };
        let tab = st.tabs.remove(idx);
        st.tabs_box.remove(&tab.tab_box);
        let name = format!("tab-{}", id);
        let _ = &tab;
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

fn make_term(
    state: &Rc<RefCell<State>>,
    cwd: Option<&str>,
    exec: Option<&str>,
) -> Rc<Term> {
    make_term_restored(state, cwd, exec, None, None)
}

fn make_term_restored(
    state: &Rc<RefCell<State>>,
    cwd: Option<&str>,
    exec: Option<&str>,
    pre_text: Option<&str>,
    banner: Option<&str>,
) -> Rc<Term> {
    let (theme, engine, cfg) = {
        let st = state.borrow();
        (st.theme, st.engine.clone(), st.cfg.clone())
    };
    let term = Term::new(&cfg, theme, engine);
    term.apply_theme(theme);
    if let Some(text) = pre_text {
        if !text.is_empty() {
            let b = banner.unwrap_or("");
            term.feed_restored(text, b);
        }
    }
    term.spawn(cwd, exec);
    if state.borrow().input_locked.get() {
        term.set_input_enabled(false);
    }
    term
}

fn wire_term(
    state: &Rc<RefCell<State>>,
    term: &Rc<Term>,
    tab_id: usize,
    panes: &Rc<PaneTree>,
) {
    {
        let st = state.clone();
        let weak_term: Weak<Term> = Rc::downgrade(term);
        let sky = state.borrow().sky.clone();
        let reactive = state.borrow().reactive;
        term.connect_activity(move |act| {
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
    }

    {
        let st = state.clone();
        let panes_c = panes.clone();
        let term_c = term.clone();
        term.connect_exited(move || {
            if panes_c.len() <= 1 {
                close_tab_by_id(&st, tab_id);
            } else {
                panes_c.remove(&term_c);
            }
        });
    }

    {
        let st = state.clone();
        term.connect_risk(move |text| {
            toast(&st, text, 6000);
        });
    }

    {
        let st = state.clone();
        term.connect_shell(move |ev| {
            if let ShellEv::End(_) = ev {
                let s = st.borrow();
                s.cmds_seen.set(s.cmds_seen.get() + 1);
            }
        });
    }

    {
        let st = state.clone();
        let term_c = term.clone();
        term.connect_shell(move |ev| {
            flow::on_shell(&st, &term_c, ev);
        });
    }

    {
        let st = state.clone();
        term.connect_intent(move |name, query| {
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
    }

    {
        let panes_c = panes.clone();
        let term_c = term.clone();
        let focus = gtk4::EventControllerFocus::new();
        focus.connect_enter(move |_| {
            panes_c.set_active(&term_c);
        });
        term.widget().add_controller(focus);
    }

    views::wire_term_pointer(state, term);
}

fn add_tab(
    state: &Rc<RefCell<State>>,
    cwd: Option<&str>,
    exec: Option<&str>,
) -> usize {
    add_tab_restored(state, cwd, exec, None, None)
}

fn add_tab_restored(
    state: &Rc<RefCell<State>>,
    cwd: Option<&str>,
    exec: Option<&str>,
    pre_text: Option<&str>,
    banner: Option<&str>,
) -> usize {
    let term = make_term_restored(state, cwd, exec, pre_text, banner);
    let panes = PaneTree::new(term.clone());

    let id = {
        let mut st = state.borrow_mut();
        let id = st.next_id;
        st.next_id += 1;
        id
    };

    let tab_box = GtkBox::new(Orientation::Horizontal, 0);
    tab_box.add_css_class("tab");

    let title_button = Button::with_label("shell");
    title_button.add_css_class("tab-title");
    title_button.set_has_frame(false);
    title_button.set_focus_on_click(false);
    title_button.set_focusable(false);

    let close_button = Button::with_label("x");
    close_button.add_css_class("tab-close");
    close_button.set_has_frame(false);
    close_button.set_focus_on_click(false);
    close_button.set_focusable(false);

    tab_box.append(&title_button);
    tab_box.append(&close_button);

    let page = panes.widget();
    page.add_css_class("term-page");
    page.set_margin_top(10);
    page.set_margin_bottom(10);
    page.set_margin_start(10);
    page.set_margin_end(10);
    page.set_hexpand(true);
    page.set_vexpand(true);

    let page_name = format!("tab-{}", id);

    {
        let mut st = state.borrow_mut();
        st.stack.add_named(&page, Some(&page_name));
        st.tabs_box.append(&tab_box);
        st.tabs.push(Tab {
            id,
            panes: panes.clone(),
            tab_box: tab_box.clone(),
            title_button: title_button.clone(),
            title: "shell".to_string(),
        });
        update_tab_strip(&mut st);
        set_active_tab(&mut st, id);
    }
    sync_hud_cwd(state);
    sync_focus_margin(state);

    {
        let st = state.clone();
        title_button.connect_clicked(move |_| {
            switch_to_tab(&st, id);
        });
    }
    {
        let st = state.clone();
        close_button.connect_clicked(move |_| {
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
    }

    wire_term(state, &term, id, &panes);

    id
}

fn next_theme(state: &Rc<RefCell<State>>) {
    let mut st = state.borrow_mut();
    let next = themes::next(st.theme.name);
    st.theme = next;
    st.hud.set_theme(next);
    st.topbar.set_theme(next);
    st.sshpick.set_accent(next.accent);
    if let Some(s) = &st.sky {
        s.set_theme(next, true);
    }
    for t in st.tabs.iter() {
        for term in t.panes.terms() {
            term.apply_theme(next);
        }
    }
    apply_css(&st.css, next);
    config::save_theme(next.name);
}

fn apply_theme_by_name(state: &Rc<RefCell<State>>, name: &str, save: bool) {
    let next = themes::get(name);
    let mut st = state.borrow_mut();
    st.theme = next;
    st.hud.set_theme(next);
    st.topbar.set_theme(next);
    st.sshpick.set_accent(next.accent);
    if let Some(s) = &st.sky {
        s.set_theme(next, true);
    }
    for t in st.tabs.iter() {
        for term in t.panes.terms() {
            term.apply_theme(next);
        }
    }
    apply_css(&st.css, next);
    if save {
        config::save_theme(next.name);
    }
}

fn set_theme_by_name(state: &Rc<RefCell<State>>, name: &str) {
    apply_theme_by_name(state, name, true);
}

// ------------------------------------------------------------------ actions

fn action_new_tab(state: &Rc<RefCell<State>>) {
    println!("ACTION new_tab");
    let cwd = {
        let s = state.borrow();
        active_tab(&*s).and_then(|t| t.panes.active().cwd())
    };
    add_tab(state, cwd.as_deref(), None);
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
        panes.remove(&term);
    }
}

fn action_quit(state: &Rc<RefCell<State>>) {
    println!("ACTION quit");
    let terms = all_terms(state);
    if !close_guard(state, "window".to_string(), &terms) {
        return;
    }
    if state.borrow().session_save_ok {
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
    let s = state.borrow();
    if let Some(t) = active_tab(&*s) {
        t.panes.active().select_all();
    }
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
            | "new-window"
            | "open-link"
            | "quit"
            | "starmap"
            | "cmd-prev"
            | "cmd-next"
            | "copy-output"
            | "peek"
    )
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
        old.remove();
    }
    let src_c = src.clone();
    let id = glib::timeout_add_local_once(Duration::from_millis(1600), move || {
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
        _ => false,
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

fn action_voice(state: &Rc<RefCell<State>>) {
    println!("ACTION voice");
    let voice = {
        let s = state.borrow();
        s.voice.clone()
    };
    let v = match voice {
        Some(v) => v,
        None => {
            toast(state, "VOICE IS OFF", 3000);
            return;
        }
    };
    let avail = v.borrow().available();
    if let Err(e) = avail {
        toast(state, &e, 6000);
        return;
    }
    let res = v.borrow_mut().toggle();
    if let Err(e) = res {
        toast(state, &e, 6000);
        return;
    }
    let is_idle = v.borrow().state() == "idle";
    if !is_idle {
        ensure_voice_timer(state);
    }
}

fn ensure_voice_timer(state: &Rc<RefCell<State>>) {
    if state.borrow().voice_timer.is_some() {
        return;
    }
    let st = state.clone();
    let id = glib::timeout_add_local(Duration::from_millis(50), move || {
        let (events, is_idle) = {
            let s = st.borrow();
            let voice = match &s.voice {
                Some(v) => v.clone(),
                None => return glib::ControlFlow::Break,
            };
            let mut v = voice.borrow_mut();
            let events = v.poll();
            let is_idle = v.state() == "idle";
            (events, is_idle)
        };
        for ev in events {
            handle_voice_event(&st, ev);
        }
        if is_idle {
            st.borrow_mut().voice_timer = None;
            return glib::ControlFlow::Break;
        }
        glib::ControlFlow::Continue
    });
    state.borrow_mut().voice_timer = Some(id);
}

fn voice_pill(state: &Rc<RefCell<State>>, text: &str) {
    let (label, src) = {
        let s = state.borrow();
        (s.toast_label.clone(), s.toast_source.clone())
    };
    if let Some(id) = src.take() {
        id.remove();
    }
    label.set_text(text);
    label.set_visible(true);
    state.borrow().voice_pill.set(true);
}

fn voice_pill_clear(state: &Rc<RefCell<State>>) {
    if !state.borrow().voice_pill.get() {
        return;
    }
    state.borrow().voice_pill.set(false);
    let label = state.borrow().toast_label.clone();
    label.set_visible(false);
}

fn voice_cancel_if_active(state: &Rc<RefCell<State>>) -> bool {
    let voice = {
        let s = state.borrow();
        s.voice.clone()
    };
    let v = match voice {
        Some(v) => v,
        None => return false,
    };
    let state_name = v.borrow().state().to_string();
    if state_name != "listening" && state_name != "thinking" {
        return false;
    }
    v.borrow_mut().cancel();
    true
}

fn level_bars(x: f32) -> &'static str {
    let v = if x.is_nan() { 0.0 } else { x.clamp(0.0, 1.0) };
    let n = (v * 8.0).round() as usize;
    let n = n.min(8);
    match n {
        0 => "",
        1 => "\u{2581}",
        2 => "\u{2581}\u{2582}",
        3 => "\u{2581}\u{2582}\u{2583}",
        4 => "\u{2581}\u{2582}\u{2583}\u{2584}",
        5 => "\u{2581}\u{2582}\u{2583}\u{2584}\u{2585}",
        6 => "\u{2581}\u{2582}\u{2583}\u{2584}\u{2585}\u{2586}",
        7 => "\u{2581}\u{2582}\u{2583}\u{2584}\u{2585}\u{2586}\u{2587}",
        _ => "\u{2581}\u{2582}\u{2583}\u{2584}\u{2585}\u{2586}\u{2587}\u{2588}",
    }
}

fn handle_voice_event(state: &Rc<RefCell<State>>, ev: voice::VoiceEvent) {
    match ev {
        voice::VoiceEvent::State(s) => match s {
            "listening" => {
                let mac = crate::os::is_mac();
                let key = keymap::pretty(&keymap::first_key("voice", mac), mac);
                let text = format!(
                    "\u{25cf} LISTENING  \u{00b7}  {} TO STOP  \u{00b7}  ESC TO CANCEL",
                    key
                );
                voice_pill(state, &text);
            }
            "thinking" => {
                voice_pill(state, "\u{2026} THINKING");
            }
            "speaking" => {}
            "idle" => {
                voice_pill_clear(state);
            }
            _ => {}
        },
        voice::VoiceEvent::Level(x) => {
            let listening = {
                let s = state.borrow();
                match &s.voice {
                    Some(v) => v.borrow().state() == "listening",
                    None => false,
                }
            };
            if !listening {
                return;
            }
            let now = Instant::now();
            let last = state.borrow().voice_level_at.get();
            if now.duration_since(last) < Duration::from_millis(100) {
                return;
            }
            state.borrow().voice_level_at.set(now);
            let mac = crate::os::is_mac();
            let key = keymap::pretty(&keymap::first_key("voice", mac), mac);
            let bars = level_bars(x);
            let text = format!(
                "\u{25cf} LISTENING {}  \u{00b7}  {} TO STOP  \u{00b7}  ESC TO CANCEL",
                bars, key
            );
            voice_pill(state, &text);
        }
        voice::VoiceEvent::Error(text) => {
            toast(state, &text, 5000);
        }
        voice::VoiceEvent::Text(sentence) => {
            handle_spoken(state, &sentence);
        }
    }
}

fn valid_host(h: &str) -> bool {
    if h.is_empty() || h.len() > 253 {
        return false;
    }
    h.chars()
        .all(|c| c.is_ascii_alphanumeric() || c == '.' || c == '_' || c == '-')
}

fn ssh_hosts() -> Vec<String> {
    let data_dir = focus_data_dir();
    let path = std::env::var("VAANAM_SSH_CONFIG")
        .ok()
        .filter(|s| !s.is_empty())
        .map(PathBuf::from);
    let hosts = sshpick::load_hosts(path.as_deref());
    let recent = sshpick::recent_aliases(&data_dir);
    let sorted = sshpick::sorted_hosts(hosts, &recent);
    sorted.into_iter().map(|h| h.alias).collect()
}

fn type_into_terminal(state: &Rc<RefCell<State>>, text: &str) {
    let s = state.borrow();
    if let Some(t) = active_tab(&s) {
        t.panes.active().set_prompt_text(text);
    }
}

fn speak_answer(state: &Rc<RefCell<State>>, text: &str) {
    let (voice, speak) = {
        let s = state.borrow();
        (s.voice.clone(), s.cfg.voice.speak)
    };
    if !speak {
        return;
    }
    if let Some(v) = voice {
        v.borrow_mut().speak(text);
    }
}

fn handle_focus_intent(
    state: &Rc<RefCell<State>>,
    cmd: &str,
    minutes: Option<u32>,
    text: Option<&str>,
) {
    match cmd {
        "start" => {
            let m = minutes.map(|v| v as f64).unwrap_or(25.0);
            focus_action_start(state, m);
            toast(state, "VOICE \u{00b7} FOCUS START", 2500);
            speak_answer(state, "focus started");
        }
        "break" => {
            focus_action_break(state);
            toast(state, "VOICE \u{00b7} BREAK", 2500);
            speak_answer(state, "break");
        }
        "stop" => {
            focus_action_stop(state);
            toast(state, "VOICE \u{00b7} FOCUS STOP", 2500);
            speak_answer(state, "focus stopped");
        }
        "skip" => {
            focus_action_break(state);
            toast(state, "VOICE \u{00b7} SKIP BREAK", 2500);
            speak_answer(state, "back to work");
        }
        "where" => {
            let line = focus_where_line(state);
            toast(state, &line, 4000);
            speak_answer(state, "where you were");
        }
        "next" => {
            focus_action_start(state, 15.0);
            toast(state, "VOICE \u{00b7} NEXT STEP", 2500);
            speak_answer(state, "next step");
        }
        "jot" => {
            if let Some(t) = text {
                focus_jot_text(state, t);
                toast(state, "VOICE \u{00b7} PARKED", 2500);
                speak_answer(state, "parked");
            }
        }
        _ => {
            toast(state, &format!("NOT UNDERSTOOD \u{00b7} \"{}\"", cmd), 3000);
        }
    }
}

fn handle_fallback(state: &Rc<RefCell<State>>, sentence: &str) {
    let trimmed = sentence.trim();
    if trimmed.is_empty() {
        toast(state, "I HEARD NOTHING", 2500);
        return;
    }
    let router = nl::Router::new();
    if let Some(a) = router.resolve(trimmed) {
        if a.confident && !a.command.is_empty() {
            type_into_terminal(state, &a.command);
            toast(state, &format!("VOICE \u{00b7} {}", a.command), 2500);
            return;
        }
    }
    let ai_on = {
        let s = state.borrow();
        s.ai_client.enabled()
    };
    if ai_on {
        action_ask_query(state, trimmed);
    } else {
        toast(state, &format!("NOT UNDERSTOOD \u{00b7} \"{}\"", trimmed), 3000);
    }
}

#[derive(Debug, Clone, PartialEq)]
enum SpokenPlan {
    RunAction(String),
    SetTheme(String),
    NextTheme,
    OpenSsh(String),
    TypeLine(String),
    Focus { cmd: String, minutes: Option<u32>, text: Option<String> },
    Fallback(String),
    Nothing,
}

fn spoken_plan(intent: &intents::Intent, known_action: bool) -> SpokenPlan {
    match intent {
        intents::Intent::None => SpokenPlan::Nothing,
        intents::Intent::Action(id) => {
            if known_action {
                SpokenPlan::RunAction(id.clone())
            } else {
                SpokenPlan::Fallback(id.clone())
            }
        }
        intents::Intent::Theme(name) => {
            if name == "next" {
                SpokenPlan::NextTheme
            } else {
                SpokenPlan::SetTheme(name.clone())
            }
        }
        intents::Intent::Ssh(host) => SpokenPlan::OpenSsh(host.clone()),
        intents::Intent::Ping(target) => {
            if target == "all" {
                SpokenPlan::Fallback("ping all".to_string())
            } else if valid_host(target) {
                SpokenPlan::TypeLine(format!("ping -c 4 {}", target))
            } else {
                SpokenPlan::Fallback(target.clone())
            }
        }
        intents::Intent::Focus { cmd, minutes, text } => match cmd.as_str() {
            "start" | "break" | "stop" | "skip" | "where" | "next" | "jot" => {
                SpokenPlan::Focus {
                    cmd: cmd.clone(),
                    minutes: *minutes,
                    text: text.clone(),
                }
            }
            _ => SpokenPlan::Fallback(cmd.clone()),
        },
        intents::Intent::Unknown(s) => SpokenPlan::Fallback(s.clone()),
    }
}

fn handle_spoken(state: &Rc<RefCell<State>>, sentence: &str) {
    let clusters: Vec<(String, Vec<String>)> = Vec::new();
    let hosts = ssh_hosts();
    let themes: Vec<String> = themes::ORDER.iter().map(|s| s.to_string()).collect();
    let intent = intents::parse(sentence, &clusters, &hosts, &themes);
    {
        let mut s = state.borrow_mut();
        s.voice_last = sentence.to_string();
        s.voice_last_intent = format!("{:?}", intent);
    }
    let known = match &intent {
        intents::Intent::Action(id) => keymap::get(id).is_some(),
        _ => false,
    };
    let plan = spoken_plan(&intent, known);
    match plan {
        SpokenPlan::RunAction(id) => {
            run_action(state, &id, None, coach::Via::Typed);
            let label = keymap::get(&id).map(|sc| sc.label.clone()).unwrap_or_default();
            toast(state, &format!("VOICE \u{00b7} {}", label), 2500);
            speak_answer(state, &label);
        }
        SpokenPlan::SetTheme(name) => {
            set_theme_by_name(state, &name);
            toast(state, &format!("VOICE \u{00b7} {} SKY", name.to_uppercase()), 2500);
            speak_answer(state, &format!("{} sky", name));
        }
        SpokenPlan::NextTheme => {
            run_action(state, "next-sky", None, coach::Via::Typed);
            toast(state, "VOICE \u{00b7} NEXT SKY", 2500);
            speak_answer(state, "next sky");
        }
        SpokenPlan::OpenSsh(host) => {
            let sp = state.borrow().sshpick.clone();
            if !sp.is_open() {
                action_ssh(state);
            }
            sp.set_filter(&host);
            toast(state, &format!("VOICE \u{00b7} SSH {}", host), 2500);
            speak_answer(state, &format!("ssh {}", host));
        }
        SpokenPlan::TypeLine(line) => {
            type_into_terminal(state, &line);
            toast(state, &format!("VOICE \u{00b7} {}", line), 2500);
        }
        SpokenPlan::Focus { cmd, minutes, text } => {
            handle_focus_intent(state, &cmd, minutes, text.as_deref());
        }
        SpokenPlan::Fallback(s) => {
            if s == "ping all" {
                toast(state, "PING ALL NEEDS CLUSTERS \u{00b7} NOT IN THIS BUILD", 3000);
            } else {
                handle_fallback(state, &s);
            }
        }
        SpokenPlan::Nothing => {
            toast(state, "I HEARD NOTHING", 2500);
        }
    }
}

fn action_split(state: &Rc<RefCell<State>>, vertical_divider: bool) {
    println!("ACTION split");
    let (panes, cwd) = {
        let s = state.borrow();
        match active_tab(&s) {
            Some(t) => (t.panes.clone(), t.panes.active().cwd()),
            None => return,
        }
    };
    let term = make_term(state, cwd.as_deref(), None);
    let tab_id = {
        let s = state.borrow();
        s.active_id
    };
    wire_term(state, &term, tab_id, &panes);
    panes.split(vertical_divider, term);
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
        w.set_margin_top(10 + inset);
    }
}

fn action_find(state: &Rc<RefCell<State>>) {
    println!("ACTION find");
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

fn action_new_window(state: &Rc<RefCell<State>>) {
    println!("ACTION new_window");
    let cwd = active_term(state).and_then(|t| t.cwd());
    let exe = match std::env::current_exe() {
        Ok(p) => p,
        Err(e) => {
            eprintln!("vaanam-rs: current_exe: {}", e);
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
    let url = match active_term(state).and_then(|t| t.last_link()) {
        Some(u) => u,
        None => {
            toast(state, "NO LINK ON SCREEN", 2500);
            return;
        }
    };
    let dry = std::env::var("VAANAM_OPEN_DRY")
        .map(|v| v == "1")
        .unwrap_or(false);
    if dry {
        println!("OPEN-LINK {}", url);
    } else {
        let window = state.borrow().window.clone();
        let launcher = gtk4::UriLauncher::new(&url);
        launcher.launch(Some(&window), gio::Cancellable::NONE, |_| {});
    }
    let short: String = url.chars().take(60).collect();
    toast(state, &format!("OPENED  \u{00b7}  {}", short), 2500);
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
    glib::timeout_add_local(Duration::from_millis(50), move || {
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
    let req = client.suggest_command(
        query,
        &ctx,
        Box::new(move |res| {
            let _ = tx.send(AiMsg::Done(res));
        }),
    );
    *state.borrow().ai_request.borrow_mut() = Some(req);
    glib::timeout_add_local(Duration::from_millis(50), move || {
        if !ask_c.is_open() || done_t.get() {
            return glib::ControlFlow::Break;
        }
        while let Ok(msg) = rx.try_recv() {
            match msg {
                AiMsg::Delta(_) => {}
                AiMsg::Done(res) => {
                    done_t.set(true);
                    match res {
                        Ok(cmd) => ask_c.set_command(&cmd),
                        Err(e) => ask_c.set_error(&e),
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
            }
        }
    }
    names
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

fn toast(state: &Rc<RefCell<State>>, text: &str, ms: u64) {
    let (label, src) = {
        let s = state.borrow();
        (s.toast_label.clone(), s.toast_source.clone())
    };
    if let Some(id) = src.take() {
        id.remove();
    }
    label.set_text(text);
    label.set_visible(true);
    state.borrow().voice_pill.set(false);
    let src_c = src.clone();
    let label_c = label.clone();
    let id = glib::timeout_add_local_once(Duration::from_millis(ms), move || {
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

fn focus_data_dir() -> PathBuf {
    let base = match std::env::var("XDG_DATA_HOME") {
        Ok(v) if !v.is_empty() => PathBuf::from(v),
        _ => {
            let home = std::env::var("HOME").unwrap_or_else(|_| "/".to_string());
            PathBuf::from(home).join(".local").join("share")
        }
    };
    base.join("vaanam")
}

fn config_dir_path() -> PathBuf {
    if let Ok(v) = std::env::var("VAANAM_CONFIG_DIR") {
        if !v.is_empty() {
            return PathBuf::from(v);
        }
    }
    if let Ok(v) = std::env::var("XDG_CONFIG_HOME") {
        if !v.is_empty() {
            return PathBuf::from(v).join("vaanam");
        }
    }
    let home = std::env::var("HOME").unwrap_or_else(|_| "/".to_string());
    PathBuf::from(home).join(".config").join("vaanam")
}

fn session_path() -> PathBuf {
    config_dir_path().join("session.json")
}

fn first_run_marker() -> PathBuf {
    config_dir_path().join(".first-run-done")
}

fn config_file_exists() -> bool {
    config_dir_path().join("config.json").is_file()
}

fn session_save_allowed(opts: &Opts, cfg: &config::Config) -> bool {
    match std::env::var("VAANAM_RESTORE").ok().as_deref() {
        Some("1") => true,
        Some("0") => false,
        _ => {
            let blocking = opts.exec.is_some()
                || opts.script.is_some()
                || opts.self_test
                || opts.seconds.is_some()
                || opts.shot.is_some()
                || opts.cwd.is_some();
            cfg.restore_session && !blocking
        }
    }
}

fn session_now_secs() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

fn fill_pane_scrollback(
    layout: &mut session::Layout,
    texts: &[Option<String>],
    idx: &mut usize,
) {
    match layout {
        session::Layout::Pane { scrollback, .. } => {
            if let Some(t) = texts.get(*idx) {
                *scrollback = t.clone();
            }
            *idx += 1;
        }
        session::Layout::Split { first, second, .. } => {
            fill_pane_scrollback(first, texts, idx);
            fill_pane_scrollback(second, texts, idx);
        }
    }
}

fn build_session(state: &Rc<RefCell<State>>) -> session::Session {
    let (tabs, active_tab, width, height, maximized, theme, font_scale, restore_sb, restore_lines) = {
        let s = state.borrow();
        let restore_sb = s.cfg.restore_scrollback;
        let restore_lines = s.cfg.restore_lines;
        let mut tabs: Vec<session::TabState> = Vec::new();
        for t in s.tabs.iter() {
            let mut layout = t.panes.layout();
            let texts: Vec<Option<String>> = if restore_sb {
                t.panes
                    .terms()
                    .iter()
                    .map(|term| {
                        let raw = term.history_text(restore_lines);
                        if raw.trim().is_empty() {
                            None
                        } else {
                            let cleaned = session::strip_restored(&raw);
                            let trimmed =
                                session::trim_scrollback(&cleaned, restore_lines, 65536);
                            if trimmed.is_empty() {
                                None
                            } else {
                                Some(session::redact_scrollback(&trimmed))
                            }
                        }
                    })
                    .collect()
            } else {
                Vec::new()
            };
            let mut idx = 0usize;
            fill_pane_scrollback(&mut layout, &texts, &mut idx);
            let active_pane = t.panes.active_index();
            tabs.push(session::TabState {
                layout,
                active_pane,
            });
        }
        let active_tab = s
            .tabs
            .iter()
            .position(|t| t.id == s.active_id)
            .unwrap_or(0);
        let width = s.window.default_width();
        let height = s.window.default_height();
        let maximized = s.window.is_maximized();
        let theme = s.theme.name.to_string();
        let font_scale = s.font_scale;
        (
            tabs,
            active_tab,
            width,
            height,
            maximized,
            theme,
            font_scale,
            restore_sb,
            restore_lines,
        )
    };
    let _ = (restore_sb, restore_lines);
    session::Session {
        version: 2,
        tabs,
        active_tab,
        width: Some(width),
        height: Some(height),
        maximized,
        theme: Some(theme),
        font_scale: Some(font_scale),
        saved_at: session_now_secs(),
    }
}

fn save_session(state: &Rc<RefCell<State>>) {
    let sess = build_session(state);
    let text = session::to_json(&sess);
    let path = session_path();
    if let Some(dir) = path.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    match session::save_atomic(&path, &text) {
        Ok(()) => {
            let bytes = text.len();
            let s = state.borrow();
            *s.session_last_text.borrow_mut() = text;
            s.session_last_bytes.set(bytes);
        }
        Err(e) => {
            eprintln!("vaanam-rs: save session: {}", e);
        }
    }
}

fn session_text_without_saved_at(text: &str) -> String {
    match serde_json::from_str::<serde_json::Value>(text) {
        Ok(mut v) => {
            if let Some(obj) = v.as_object_mut() {
                obj.remove("saved_at");
            }
            serde_json::to_string(&v).unwrap_or_else(|_| text.to_string())
        }
        Err(_) => text.to_string(),
    }
}

fn session_changed(state: &Rc<RefCell<State>>) -> bool {
    let sess = build_session(state);
    let text = session::to_json(&sess);
    let new_cmp = session_text_without_saved_at(&text);
    let s = state.borrow();
    let last = s.session_last_text.borrow();
    if last.is_empty() {
        return true;
    }
    session_text_without_saved_at(&last) != new_cmp
}

fn session_timer_tick(state: &Rc<RefCell<State>>) {
    if !state.borrow().session_save_ok {
        return;
    }
    if !session_changed(state) {
        return;
    }
    save_session(state);
}

fn schedule_session_timer(state: &Rc<RefCell<State>>) {
    let st = state.clone();
    glib::timeout_add_local(Duration::from_secs(60), move || {
        session_timer_tick(&st);
        glib::ControlFlow::Continue
    });
}

fn pane_texts_from_layout(layout: &session::Layout) -> Vec<Option<String>> {
    let mut out = Vec::new();
    collect_pane_texts(layout, &mut out);
    out
}

fn collect_pane_texts(layout: &session::Layout, out: &mut Vec<Option<String>>) {
    match layout {
        session::Layout::Pane { scrollback, .. } => out.push(scrollback.clone()),
        session::Layout::Split { first, second, .. } => {
            collect_pane_texts(first, out);
            collect_pane_texts(second, out);
        }
    }
}

fn pane_cwds_from_layout(layout: &session::Layout) -> Vec<Option<String>> {
    let mut out = Vec::new();
    collect_pane_cwds(layout, &mut out);
    out
}

fn collect_pane_cwds(layout: &session::Layout, out: &mut Vec<Option<String>>) {
    match layout {
        session::Layout::Pane { cwd, .. } => out.push(cwd.clone()),
        session::Layout::Split { first, second, .. } => {
            collect_pane_cwds(first, out);
            collect_pane_cwds(second, out);
        }
    }
}

fn restore_tab(
    state: &Rc<RefCell<State>>,
    tab: &session::TabState,
    saved_at: i64,
    now: i64,
) -> Option<usize> {
    let steps = tab.layout.build_steps();
    let cwds = pane_cwds_from_layout(&tab.layout);
    let texts = pane_texts_from_layout(&tab.layout);
    let restore_sb = state.borrow().cfg.restore_scrollback;
    let banner = session::restore_banner(saved_at, now);
    let first_cwd = cwds
        .first()
        .and_then(|c| c.clone())
        .filter(|d| std::path::Path::new(d).is_dir());
    let first_text = if restore_sb {
        texts.first().and_then(|t| t.clone())
    } else {
        None
    };
    let tab_id = add_tab_restored(
        state,
        first_cwd.as_deref(),
        None,
        first_text.as_deref(),
        Some(&banner),
    );
    let panes = {
        let s = state.borrow();
        match find_tab_index(&s, tab_id) {
            Some(i) => s.tabs[i].panes.clone(),
            None => return Some(tab_id),
        }
    };
    for (step_i, (idx, vertical, ratio)) in steps.iter().enumerate() {
        let pane_index = step_i + 1;
        let cwd = cwds
            .get(pane_index)
            .and_then(|c| c.clone())
            .filter(|d| std::path::Path::new(d).is_dir());
        let text = if restore_sb {
            texts.get(pane_index).and_then(|t| t.clone())
        } else {
            None
        };
        let term = make_term_restored(
            state,
            cwd.as_deref(),
            None,
            text.as_deref(),
            Some(&banner),
        );
        wire_term(state, &term, tab_id, &panes);
        panes.split_at(*idx, *vertical, term, *ratio);
    }
    panes.set_active_index(tab.active_pane);
    Some(tab_id)
}

fn first_run_hint_text() -> String {
    if crate::os::is_mac() {
        "\u{2318}/  \u{00b7}  SHORTCUTS      \u{2318}K  \u{00b7}  EVERYTHING ELSE".to_string()
    } else {
        "F1  \u{00b7}  SHORTCUTS      CTRL+SHIFT+P  \u{00b7}  EVERYTHING ELSE".to_string()
    }
}

fn schedule_first_run_hint(state: &Rc<RefCell<State>>) {
    let st = state.clone();
    glib::timeout_add_local_once(Duration::from_millis(2500), move || {
        let text = first_run_hint_text();
        toast(&st, &text, 2500);
        let marker = first_run_marker();
        if let Some(dir) = marker.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        let _ = std::fs::write(&marker, b"");
        let st2 = st.clone();
        glib::timeout_add_local_once(Duration::from_millis(4500), move || {
            let text2 = first_run_hint_text();
            toast(&st2, &text2, 2500);
        });
    });
}

fn focus_cfg_f64(cfg: &config::Config, key: &str, default: f64) -> f64 {
    match cfg.focus.get(key) {
        Some(serde_json::Value::Number(n)) => n.as_f64().unwrap_or(default),
        Some(serde_json::Value::String(s)) => s.parse().unwrap_or(default),
        _ => default,
    }
}

fn focus_cfg_bool(cfg: &config::Config, key: &str, default: bool) -> bool {
    match cfg.focus.get(key) {
        Some(serde_json::Value::Bool(b)) => *b,
        Some(serde_json::Value::Number(n)) => n.as_i64().map(|v| v != 0).unwrap_or(default),
        _ => default,
    }
}

fn focus_interval_ms(cfg: &config::Config) -> u64 {
    let scale = focus_cfg_f64(cfg, "focus.time_scale", 1.0);
    let scale = if scale.is_finite() && scale > 1.0 {
        scale
    } else {
        1.0
    };
    let ms = (1000.0 / scale).round() as u64;
    ms.max(20)
}

fn focus_update_bar(state: &Rc<RefCell<State>>) {
    let snap = {
        let s = state.borrow();
        let sess = s.focus.borrow();
        sess.snapshot()
    };
    let bar = state.borrow().focusbar.clone();
    bar.update(&snap);
    sync_focus_margin(state);
}

fn focus_focus_terminal(state: &Rc<RefCell<State>>) {
    let panes = {
        let s = state.borrow();
        active_tab(&s).map(|t| t.panes.clone())
    };
    if let Some(p) = panes {
        p.focus_active();
    }
}

/// Give the keyboard to the active terminal unless an entry or an open
/// overlay (bar, star map, key list, find bar, ask bar, ssh picker) owns it.
fn focus_terminal_if_free(state: &Rc<RefCell<State>>) {
    let (win, open) = {
        let s = state.borrow();
        let open = s.keys_overlay.is_open()
            || s.findbar.is_open()
            || s.askbar.is_open()
            || s.sshpick.is_open()
            || s.omni.is_open()
            || s.stars.view.is_open();
        (s.window.clone(), open)
    };
    if open {
        return;
    }
    if let Some(w) = gtk4::prelude::GtkWindowExt::focus(&win) {
        if w.is::<gtk4::Entry>() || w.is::<gtk4::TextView>() {
            return;
        }
    }
    focus_focus_terminal(state);
}

fn focus_calm_on(state: &Rc<RefCell<State>>) {
    let cfg = state.borrow().cfg.clone();
    if !focus_cfg_bool(&cfg, "focus.calm", true) {
        return;
    }
    state.borrow().focus_calm.set(true);
    if !focus_cfg_bool(&cfg, "focus.hide_hud", true) {
        return;
    }
    let (hud, shown) = {
        let s = state.borrow();
        (s.hud.clone(), s.hud.is_shown())
    };
    if shown {
        hud.set_shown(false);
        state.borrow().focus_hud_hidden.set(true);
        sync_findbar_margin(state);
    }
}

fn focus_calm_off(state: &Rc<RefCell<State>>) {
    state.borrow().focus_calm.set(false);
    let hidden = state.borrow().focus_hud_hidden.get();
    if hidden {
        state.borrow().focus_hud_hidden.set(false);
        let hud = state.borrow().hud.clone();
        hud.set_shown(true);
        sync_findbar_margin(state);
    }
}

fn focus_where_line(state: &Rc<RefCell<State>>) -> String {
    let info = {
        let s = state.borrow();
        let sess = s.focus.borrow();
        sess.where_was_i()
    };
    let mut parts: Vec<String> = Vec::new();
    let step = info.get("step").and_then(|v| v.as_str()).unwrap_or("");
    let goal = info.get("goal").and_then(|v| v.as_str()).unwrap_or("");
    if !step.is_empty() {
        parts.push(format!("You were on: {}.", step));
    } else if !goal.is_empty() {
        parts.push(format!("You were on: {}.", goal));
    }
    let cmd = info
        .get("last_command")
        .and_then(|v| v.as_str())
        .unwrap_or("");
    if !cmd.is_empty() {
        let ago = info.get("ago_s").and_then(|v| v.as_i64()).unwrap_or(0);
        let mins = ago / 60;
        if mins < 1 {
            parts.push(format!("Last command: {} (just now).", cmd));
        } else {
            parts.push(format!("Last command: {} ({} min ago).", cmd, mins));
        }
    }
    if parts.is_empty() {
        "Nothing to go back to yet.".to_string()
    } else {
        parts.join(" ")
    }
}

fn focus_handle_event(state: &Rc<RefCell<State>>, ev: &focus::Event) {
    match ev.name.as_str() {
        "sprint-done" => {
            let bar = state.borrow().focusbar.clone();
            bar.celebrate();
        }
        "break-start" => {}
        "hyperfocus" => {
            let mins = ev.data.get("minutes").and_then(|v| v.as_i64()).unwrap_or(0);
            let text = format!(
                "{} minutes without a real break. Stand up now. The code will wait.",
                mins
            );
            let bar = state.borrow().focusbar.clone();
            bar.flash_text(&text, 4.0);
        }
        "welcome-back" => {
            let line = focus_where_line(state);
            if !line.is_empty() {
                let bar = state.borrow().focusbar.clone();
                bar.flash_text(&line, 4.0);
            }
        }
        _ => {}
    }
}

fn focus_ensure_tick(state: &Rc<RefCell<State>>) {
    if state.borrow().focus_tick.get() {
        return;
    }
    state.borrow().focus_tick.set(true);
    let st = state.clone();
    let cfg = state.borrow().cfg.clone();
    let interval = focus_interval_ms(&cfg);
    glib::timeout_add_local(Duration::from_millis(interval), move || {
        let (events, snap, is_off) = {
            let s = st.borrow();
            let mut sess = s.focus.borrow_mut();
            let events = sess.tick();
            let snap = sess.snapshot();
            let is_off = sess.state() == "off";
            (events, snap, is_off)
        };
        for ev in &events {
            focus_handle_event(&st, ev);
        }
        {
            let bar = st.borrow().focusbar.clone();
            bar.update(&snap);
        }
        sync_focus_margin(&st);
        if is_off {
            st.borrow().focus_tick.set(false);
            return glib::ControlFlow::Break;
        }
        glib::ControlFlow::Continue
    });
}

fn focus_action_start(state: &Rc<RefCell<State>>, minutes: f64) {
    let state_name = {
        let s = state.borrow();
        let sess = s.focus.borrow();
        sess.state().to_string()
    };
    if minutes == 15.0 && state_name == "sprint" {
        let next = {
            let s = state.borrow();
            let mut sess = s.focus.borrow_mut();
            let _ = sess.check_next();
            sess.current_step().map(|(_, _, t)| t)
        };
        let text = next.unwrap_or_else(|| "step done".to_string());
        let bar = state.borrow().focusbar.clone();
        bar.flash_text(&text, 4.0);
        focus_update_bar(state);
        return;
    }
    if minutes == 15.0 && state_name == "break" {
        {
            let s = state.borrow();
            s.focus.borrow_mut().skip_break();
        }
        focus_update_bar(state);
        return;
    }
    {
        let s = state.borrow();
        s.focus.borrow_mut().start(None, Some(minutes));
    }
    focus_calm_on(state);
    focus_ensure_tick(state);
    focus_update_bar(state);
}

fn focus_action_break(state: &Rc<RefCell<State>>) {
    let state_name = {
        let s = state.borrow();
        let sess = s.focus.borrow();
        sess.state().to_string()
    };
    match state_name.as_str() {
        "sprint" => {
            let s = state.borrow();
            s.focus.borrow_mut().take_break(None);
        }
        "break" => {
            let s = state.borrow();
            s.focus.borrow_mut().skip_break();
        }
        _ => {}
    }
    focus_update_bar(state);
}

fn focus_action_extend(state: &Rc<RefCell<State>>) {
    {
        let s = state.borrow();
        s.focus.borrow_mut().extend(5.0);
    }
    focus_update_bar(state);
}

fn focus_action_pause(state: &Rc<RefCell<State>>) {
    let state_name = {
        let s = state.borrow();
        let sess = s.focus.borrow();
        sess.state().to_string()
    };
    {
        let s = state.borrow();
        let mut sess = s.focus.borrow_mut();
        if state_name == "paused" {
            sess.resume();
        } else {
            sess.pause("user");
        }
    }
    focus_update_bar(state);
}

fn focus_action_stop(state: &Rc<RefCell<State>>) {
    {
        let s = state.borrow();
        s.focus.borrow_mut().stop();
    }
    focus_calm_off(state);
    focus_update_bar(state);
}

fn focus_jot_text(state: &Rc<RefCell<State>>, text: &str) {
    let path = {
        let s = state.borrow();
        let mut sess = s.focus.borrow_mut();
        sess.jot(text)
    };
    if !path.is_empty() {
        let bar = state.borrow().focusbar.clone();
        bar.flash_text("parked", 4.0);
    }
}

fn focus_jot_prompt(state: &Rc<RefCell<State>>) {
    let entry = state.borrow().focus_jot_entry.clone();
    entry.set_text("");
    entry.set_visible(true);
    entry.grab_focus();
}

fn focus_note_input(state: &Rc<RefCell<State>>) {
    let now = Instant::now();
    let last = state.borrow().focus_last_input.get();
    if now.duration_since(last) < Duration::from_secs(1) {
        return;
    }
    state.borrow().focus_last_input.set(now);
    {
        let s = state.borrow();
        s.focus.borrow_mut().note_input();
    }
    focus_update_bar(state);
}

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
    if keyval == Key::F1 {
        return "f1".to_string();
    }
    if keyval == Key::F11 {
        return "f11".to_string();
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

fn take_shot(overlay: &Overlay, win: &ApplicationWindow, path: &std::path::Path) {
    let w = overlay.width().max(1) as f64;
    let h = overlay.height().max(1) as f64;
    let paintable = gtk4::WidgetPaintable::new(Some(overlay));
    let snapshot = gtk4::Snapshot::new();
    paintable.snapshot(&snapshot, w, h);
    let node = match snapshot.to_node() {
        Some(n) => n,
        None => {
            eprintln!("vaanam-rs: snapshot produced no node");
            return;
        }
    };
    let native = match win.native() {
        Some(n) => n,
        None => {
            eprintln!("vaanam-rs: window has no native surface");
            return;
        }
    };
    let renderer = match native.renderer() {
        Some(r) => r,
        None => {
            eprintln!("vaanam-rs: window has no renderer");
            return;
        }
    };
    let texture = renderer.render_texture(&node, None);
    match texture.save_to_png(path) {
        Ok(()) => println!("SHOT {}", path.display()),
        Err(e) => eprintln!("vaanam-rs: save png {}: {}", path.display(), e),
    }
}

// ------------------------------------------------------------------ script

fn print_state(state: &Rc<RefCell<State>>) {
    let s = state.borrow();
    let tabs = s.tabs.len();
    let active = s
        .tabs
        .iter()
        .position(|t| t.id == s.active_id)
        .map(|i| i + 1)
        .unwrap_or(0);
    let theme = s.theme.name;
    let titles: Vec<String> = s.tabs.iter().map(|t| t.title.clone()).collect();
    let titles_str = titles.join("|");
    let font_scale = s.font_scale;
    let strip_visible = s.strip.is_visible();
    let cwd = active_tab(&s)
        .and_then(|t| t.panes.active().cwd())
        .unwrap_or_default();
    let panes = active_tab(&s).map(|t| t.panes.len()).unwrap_or(0);
    let zen = s.zen.get();
    let mac_text_keys = s.cfg.mac_text_keys;
    println!(
        "STATE tabs={} active={} theme={} titles={} font_scale={:.2} strip_visible={} cwd={} panes={} zen={} mac_text_keys={}",
        tabs, active, theme, titles_str, font_scale, strip_visible, cwd, panes, zen, mac_text_keys
    );
}

fn run_script_step(
    step: &str,
    state: &Rc<RefCell<State>>,
) -> bool {
    let step = step.trim();
    if step.is_empty() {
        return false;
    }
    if step == "newtab" {
        action_new_tab(state);
    } else if step == "closetab" {
        action_close_tab(state);
    } else if step == "next" {
        action_next_tab(state);
    } else if step == "prev" {
        action_prev_tab(state);
    } else if let Some(n) = step.strip_prefix("goto:") {
        match n.parse::<usize>() {
            Ok(v) => action_goto_tab(state, v),
            Err(_) => println!("SCRIPT bad step {}", step),
        }
    } else if step == "sky" {
        action_next_sky(state);
    } else if let Some(name) = step.strip_prefix("sky:") {
        if name.is_empty() {
            println!("SCRIPT bad step {}", step);
        } else {
            set_theme_by_name(state, name);
        }
    } else if let Some(rest) = step.strip_prefix("moment:") {
        let sky = state.borrow().sky.clone();
        let sky = match sky {
            Some(s) => s,
            None => {
                println!("MOMENTS no sky");
                return false;
            }
        };
        if rest == "meteor" || rest.starts_with("meteor:") {
            let strength = rest
                .strip_prefix("meteor:")
                .and_then(|v| v.parse::<f32>().ok())
                .unwrap_or(1.0);
            sky.meteor(strength);
        } else if rest == "ember" || rest.starts_with("ember:") {
            let strength = rest
                .strip_prefix("ember:")
                .and_then(|v| v.parse::<f32>().ok())
                .unwrap_or(1.0);
            sky.ember(strength);
        } else if let Some(v) = rest.strip_prefix("moon:") {
            if v == "off" {
                sky.set_progress(None);
            } else {
                match v.parse::<f32>() {
                    Ok(n) => sky.set_progress(Some(n)),
                    Err(_) => println!("SCRIPT bad step {}", step),
                }
            }
        } else if rest == "freeze" {
            sky.freeze_moments(true);
            println!("MOMENTS frozen=true");
        } else if rest == "thaw" {
            sky.freeze_moments(false);
            println!("MOMENTS frozen=false");
        } else {
            println!("SCRIPT bad step {}", step);
        }
    } else if step == "moments?" {
        let sky = state.borrow().sky.clone();
        match sky {
            Some(s) => println!("MOMENTS {}", s.moments_line()),
            None => println!("MOMENTS no sky"),
        }
    } else if step == "zoom+" {
        action_zoom_in(state);
    } else if step == "zoom-" {
        action_zoom_out(state);
    } else if step == "zoom0" {
        action_zoom_reset(state);
    } else if let Some(text) = step.strip_prefix("type:") {
        let s = state.borrow();
        if let Some(t) = active_tab(&*s) {
            let term = t.panes.active();
            term.feed_text(&format!("{}\n", text));
            let cwd = term.cwd();
            s.focus.borrow_mut().note_command(text, cwd.as_deref());
        }
    } else if let Some(text) = step.strip_prefix("keys:") {
        let s = state.borrow();
        if let Some(t) = active_tab(&*s) {
            let term = t.panes.active();
            term.ghost().note_typed();
            term.feed_text(text);
        }
    } else if let Some(name) = step.strip_prefix("press:") {
        if name == "Esc" && voice_cancel_if_active(state) {
            return false;
        }
        let fb = state.borrow().findbar.clone();
        let ab = state.borrow().askbar.clone();
        let ov = state.borrow().keys_overlay.clone();
        let sp = state.borrow().sshpick.clone();
        if sp.is_open() && matches!(name, "Down" | "Up" | "Enter" | "Esc") {
            match name {
                "Down" => sp.move_selection(1),
                "Up" => sp.move_selection(-1),
                "Enter" => {
                    sp.activate_selected();
                }
                "Esc" => sp.close(),
                _ => {}
            }
        } else if fb.is_open() && (name == "Enter" || name == "Esc") {
            if name == "Enter" {
                fb.step(false);
            } else {
                fb.close();
            }
        } else if ab.is_open() && (name == "Enter" || name == "Esc") {
            if name == "Enter" {
                ab.press_enter();
            } else {
                ab.close();
            }
        } else if ov.is_open() && matches!(name, "Down" | "Up" | "Enter" | "Esc") {
            match name {
                "Down" => ov.move_selection(1),
                "Up" => ov.move_selection(-1),
                "Enter" => {
                    ov.activate_selected();
                }
                "Esc" => ov.close(),
                _ => {}
            }
        } else if name == "CtrlU" {
            let s = state.borrow();
            if let Some(t) = active_tab(&*s) {
                t.panes.active().feed_text("\x15");
            }
        } else if name == "Down" || name == "Up" {
            let s = state.borrow();
            if let Some(t) = active_tab(&*s) {
                let seq = if name == "Down" { "\x1b[B" } else { "\x1b[A" };
                t.panes.active().feed_text(seq);
            }
        } else {
            let typed_before = if name == "Enter" {
                let s = state.borrow();
                active_tab(&s).and_then(|t| t.panes.active().ghost().typed())
            } else {
                None
            };
            if name == "Enter" {
                let held = {
                    let s = state.borrow();
                    match active_tab(&s) {
                        Some(t) => {
                            let term = t.panes.active();
                            match &typed_before {
                                Some(line) if !line.is_empty() => term.check_risk(line),
                                _ => false,
                            }
                        }
                        None => false,
                    }
                };
                if held {
                    return false;
                }
            }
            let consumed = ghost_key(state, name);
            if name == "Enter" {
                let s = state.borrow();
                if let Some(t) = active_tab(&*s) {
                    let term = t.panes.active();
                    term.feed_text("\n");
                    if !consumed {
                        if let Some(line) = typed_before {
                            if !line.is_empty() {
                                let cwd = term.cwd();
                                s.focus.borrow_mut().note_command(&line, cwd.as_deref());
                            }
                        }
                    }
                }
            }
            let _ = consumed;
        }
    } else if let Some(combo) = step.strip_prefix("textkey:") {
        let mut ctrl = false;
        let mut shift = false;
        let mut alt = false;
        let mut cmd = false;
        let mut key: Option<&str> = None;
        let mut bad = combo.is_empty();
        if !bad {
            let parts: Vec<&str> = combo.split('+').collect();
            for (i, p) in parts.iter().enumerate() {
                let last = i + 1 == parts.len();
                if last {
                    if p.is_empty() {
                        bad = true;
                    } else {
                        key = Some(p);
                    }
                } else {
                    match *p {
                        "ctrl" => ctrl = true,
                        "shift" => shift = true,
                        "alt" => alt = true,
                        "cmd" => cmd = true,
                        _ => bad = true,
                    }
                }
            }
        }
        let handled = match key {
            Some(k) if !bad => mac_text_key_action(state, k, ctrl, shift, alt, cmd),
            _ => false,
        };
        println!("TEXTKEY {} handled={}", combo, handled);
    } else if step == "risk?" {
        let (held, last) = {
            let s = state.borrow();
            let mut held = 0usize;
            let mut last = String::new();
            for t in s.tabs.iter() {
                for term in t.panes.terms() {
                    let (n, rule) = term.risk_debug();
                    held += n;
                    if !rule.is_empty() {
                        last = rule;
                    }
                }
            }
            (held, last)
        };
        let last_s = if last.is_empty() { "-".to_string() } else { last };
        println!("RISK held={} last={}", held, last_s);
    } else if step == "nl?" {
        let (shown, kind, cmd, source) = {
            let s = state.borrow();
            match active_tab(&s) {
                Some(t) => {
                    let term = t.panes.active();
                    let g = term.ghost();
                    let vis = g.shows_plain_english();
                    let (kind, cmd, source) = g.nl_debug();
                    (vis, kind, cmd, source)
                }
                None => (false, "none".to_string(), String::new(), String::new()),
            }
        };
        let cmd_s = if cmd.is_empty() { "-".to_string() } else { cmd };
        let src_s = if source.is_empty() { "-".to_string() } else { source };
        println!(
            "NL shown={} kind={} cmd={} source={}",
            shown, kind, cmd_s, src_s
        );
    } else if step == "ghost" {
        let (visible, typed, suffix) = {
            let s = state.borrow();
            match active_tab(&s) {
                Some(t) => {
                    let term = t.panes.active();
                    let g = term.ghost();
                    let vis = g.visible_suffix().is_some();
                    let typed = g.typed().unwrap_or_default();
                    let suffix = g.visible_suffix().unwrap_or_default();
                    (vis, typed, suffix)
                }
                None => (false, String::new(), String::new()),
            }
        };
        let typed_s = if typed.is_empty() { "-".to_string() } else { typed };
        let suffix_s = if suffix.is_empty() { "-".to_string() } else { suffix };
        let dbg = {
            let s = state.borrow();
            match active_tab(&s) {
                Some(t) => t.panes.active().ghost().debug_line(),
                None => "why=no-prompt fg=- prompt=- keyed=false".to_string(),
            }
        };
        println!(
            "GHOST visible={} typed={} suffix={} {}",
            visible, typed_s, suffix_s, dbg
        );
    } else if step == "panes?" {
        let s = state.borrow();
        if let Some(t) = active_tab(&s) {
            println!("{}", t.panes.dump());
        }
    } else if step == "topbar?" {
        let line = state.borrow().topbar.state_line();
        println!("{}", line);
    } else if step == "text?" {
        let s = state.borrow();
        if let Some(t) = active_tab(&s) {
            let terms = t.panes.terms();
            for (i, term) in terms.iter().enumerate() {
                let text = term.recent_text(200);
                let last = text
                    .lines()
                    .rev()
                    .find(|l| !l.trim().is_empty())
                    .unwrap_or("")
                    .trim()
                    .to_string();
                println!("TEXT pane={} {}", i + 1, last);
            }
        }
    } else if step == "lines?" {
        let s = state.borrow();
        if let Some(t) = active_tab(&s) {
            let terms = t.panes.terms();
            for (i, term) in terms.iter().enumerate() {
                let text = term.history_text(200);
                let lines: Vec<&str> = text
                    .lines()
                    .map(|l| l.trim_end())
                    .filter(|l| !l.trim().is_empty())
                    .collect();
                println!("LINES pane={} n={}", i + 1, lines.len());
                let start = lines.len().saturating_sub(12);
                for l in &lines[start..] {
                    println!("| {}", l);
                }
            }
        }
    } else if let Some(path) = step.strip_prefix("shot:") {
        let s = state.borrow();
        take_shot(&s.overlay, &s.window, std::path::Path::new(path));
    } else if step == "hud?" {
        let hud = { state.borrow().hud.clone() };
        println!("{}", hud.dump());
    } else if step == "focus?" {
        let (state_name, remaining, goal, step_i, step_n, sprints, hud_shown, bar_dump) = {
            let s = state.borrow();
            let sess = s.focus.borrow();
            let snap = sess.snapshot();
            let hud_shown = s.hud.is_shown();
            let bar_dump = s.focusbar.dump();
            (
                snap.state.clone(),
                snap.remaining_s,
                snap.goal.clone(),
                snap.step_index,
                snap.step_total,
                snap.sprints_today,
                hud_shown,
                bar_dump,
            )
        };
        println!(
            "FOCUS state={} remaining={} goal=\"{}\" step={}/{} sprints_today={} hud={} | {}",
            state_name, remaining, goal, step_i, step_n, sprints, hud_shown, bar_dump
        );
    } else if step == "state" {
        print_state(state);
    } else if step == "flow?" {
        println!("{}", flow::debug_line(state));
    } else if step == "bar" {
        views::toggle_bar(state);
    } else if let Some(rest) = step.strip_prefix("bar:key:") {
        let _ = views::bar_key(state, rest);
    } else if let Some(text) = step.strip_prefix("bar:") {
        views::bar_set_query(state, text);
    } else if step == "bar?" {
        println!("BAR {}", views::bar_state_line(state));
    } else if step == "stars" {
        views::toggle(state);
    } else if step == "stars?" {
        println!("STARS {}", views::state_line(state));
    } else if let Some(rest) = step.strip_prefix("stars:key:") {
        let _ = views::send_key(state, rest);
    } else if let Some(text) = step.strip_prefix("stars:filter:") {
        views::set_filter(state, text);
    } else if let Some(dir_s) = step.strip_prefix("jump:") {
        let dir = match dir_s.parse::<i32>() {
            Ok(v) if v == -1 || v == 1 => v,
            _ => {
                println!("SCRIPT bad step {}", step);
                return false;
            }
        };
        let (ok, top) = {
            let s = state.borrow();
            match active_tab(&s) {
                Some(t) => {
                    let term = t.panes.active();
                    let ok = term.jump_command(dir);
                    let top = term
                        .widget()
                        .vadjustment()
                        .map(|a| a.value().floor() as i64)
                        .unwrap_or(0);
                    (ok, top)
                }
                None => (false, 0),
            }
        };
        println!("JUMP ok={} top={}", ok, top);
    } else if step == "badges?" {
        let line = {
            let s = state.borrow();
            match active_tab(&s) {
                Some(t) => t.panes.active().badges_state_line(),
                None => "BADGES total=0 shown=0 [] mark=none".to_string(),
            }
        };
        println!("{}", line);
    } else if step == "lastout?" {
        let text = {
            let s = state.borrow();
            match active_tab(&s) {
                Some(t) => t.panes.active().last_output(),
                None => None,
            }
        };
        match text {
            Some(t) => {
                let lines: Vec<&str> = t.lines().collect();
                println!("OUTPUT lines={}", lines.len());
                for l in lines.iter().take(3) {
                    println!("| {}", l);
                }
            }
            None => println!("OUTPUT lines=0"),
        }
    } else if step == "menu?" {
        let specs = appmenu::specs(&is_supported);
        let dump = appmenu::dump(&specs);
        println!("MENU {}", dump);
    } else if let Some(rest) = step.strip_prefix("drop:") {
        let paths: Vec<(String, bool)> = rest
            .split('|')
            .filter(|s| !s.is_empty())
            .map(|s| (s.to_string(), std::path::Path::new(s).is_dir()))
            .collect();
        let text = {
            let s = state.borrow();
            match active_tab(&s) {
                Some(t) => {
                    let term = t.panes.active();
                    let g = term.ghost();
                    let line = match g.typed() {
                        Some(v) if !v.is_empty() => Some(v),
                        _ => {
                            if g.prompt_text().is_some() {
                                Some(String::new())
                            } else {
                                None
                            }
                        }
                    };
                    dropin::text_for(&paths, line.as_deref())
                }
                None => String::new(),
            }
        };
        println!("DROP {}", text);
        if let Some(t) = active_term(state) {
            views::drop_paths(state, &t, &paths);
        }
    } else if let Some(rest) = step.strip_prefix("hover:") {
        let mut parts = rest.splitn(2, ',');
        let xs = parts.next().unwrap_or("");
        let ys = parts.next().unwrap_or("");
        match (xs.parse::<f64>(), ys.parse::<f64>()) {
            (Ok(x), Ok(y)) => {
                let path = views::hover_at(state, x, y);
                match path {
                    Some(p) => println!("HOVER {}", p),
                    None => println!("HOVER -"),
                }
            }
            _ => println!("SCRIPT bad step {}", step),
        }
    } else if let Some(text) = step.strip_prefix("paste:") {
        let text = text.replace("\\n", "\n");
        let res = {
            let s = state.borrow();
            match active_tab(&s) {
                Some(t) => t.panes.active().paste_check(&text),
                None => Err("no terminal".to_string()),
            }
        };
        match res {
            Ok(()) => println!("PASTE sent"),
            Err(msg) => println!("PASTE held: {}", msg),
        }
    } else if step == "peek" {
        bump_peek_gen(state);
        views::peek_action(state);
    } else if let Some(path) = step.strip_prefix("peek:") {
        bump_peek_gen(state);
        views::peek_path(state, path);
    } else if step == "peek?" {
        let line = {
            let s = state.borrow();
            s.peek_card.state_line()
        };
        println!("PEEK {}", line);
    } else if step == "recap?" {
        let line = {
            let s = state.borrow();
            s.recap_card.state_line()
        };
        println!("RECAP {}", line);
    } else if step == "daysky?" {
        let line = {
            let s = state.borrow();
            s.daysky.state_line()
        };
        println!("{}", line);
    } else if step == "offer?" {
        let s = state.borrow();
        let offer = active_tab(&s).and_then(|t| t.panes.active().ghost().offer());
        match offer {
            Some(o) => println!(
                "OFFER {} hint={} fix={}",
                o.command, o.hint, o.fix
            ),
            None => println!("OFFER -"),
        }
    } else if step == "cmds?" {
        let s = state.borrow();
        if let Some(t) = active_tab(&s) {
            let term = t.panes.active();
            let lg = term.log();
            let active = lg.active();
            let n = lg.recs().len();
            let running = lg
                .running()
                .map(|r| r.line.clone())
                .unwrap_or_else(|| "-".to_string());
            let last_rec = lg.last();
            let last = last_rec
                .map(|r| r.line.clone())
                .unwrap_or_else(|| "-".to_string());
            let exit = last_rec
                .and_then(|r| r.exit)
                .map(|e| e.to_string())
                .unwrap_or_else(|| "-".to_string());
            let ms = last_rec.map(|r| r.ms).unwrap_or(-1);
            let rows = last_rec
                .and_then(|r| match (r.prompt_row, r.end_row) {
                    (Some(p), Some(e)) => Some(format!("{}..{}", p, e)),
                    _ => None,
                })
                .unwrap_or_else(|| "-".to_string());
            println!(
                "CMDS active={} n={} running={} last={} exit={} ms={} rows={}",
                active, n, running, last, exit, ms, rows
            );
            let recs = lg.recs();
            let start = recs.len().saturating_sub(5);
            for r in &recs[start..] {
                let row = r
                    .prompt_row
                    .map(|p| p.to_string())
                    .unwrap_or_else(|| "-".to_string());
                let ex = r
                    .exit
                    .map(|e| e.to_string())
                    .unwrap_or_else(|| "-".to_string());
                println!("| {} exit={} row={} {}", r.n, ex, row, r.line);
            }
        } else {
            println!("CMDS active=false n=0 running=- last=- exit=- ms=-1 rows=-");
        }
    } else if step == "keys?" {
        let s = state.borrow();
        let ov = s.keys_overlay.clone();
        let open = ov.is_open();
        let ids = ov.visible_ids();
        let first = ids.first().cloned().unwrap_or_default();
        let sel = ov.selected_id().unwrap_or_else(|| "-".to_string());
        let learned = ov.learned_count();
        println!(
            "KEYS open={} rows={} first={} sel={} learned={}",
            open, ids.len(), first, sel, learned
        );
    } else if step == "toast?" {
        let s = state.borrow();
        let shown = s.toast_label.is_visible();
        let text = s.toast_label.text().to_string();
        println!("TOAST shown={} text=\"{}\"", shown, text);
    } else if step == "shortcuts" {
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
    } else if let Some(text) = step.strip_prefix("find:") {
        let fb = state.borrow().findbar.clone();
        fb.open(text);
        sync_findbar_margin(state);
    } else if step == "find?" {
        let fb = state.borrow().findbar.clone();
        println!("{}", fb.dump());
    } else if let Some(text) = step.strip_prefix("ask:") {
        let ab = state.borrow().askbar.clone();
        ab.open_ask();
        ab.submit(text);
    } else if step == "ask?" {
        let ab = state.borrow().askbar.clone();
        println!("{}", ab.dump());
    } else if step == "ssh" {
        action_ssh(state);
    } else if let Some(text) = step.strip_prefix("ssh:") {
        let sp = state.borrow().sshpick.clone();
        if !sp.is_open() {
            action_ssh(state);
        }
        sp.set_filter(text);
    } else if step == "ssh?" {
        let sp = state.borrow().sshpick.clone();
        println!("{}", sp.dump());
    } else if step == "explain" {
        action_explain(state);
    } else if let Some(text) = step.strip_prefix("filter:") {
        let ov = state.borrow().keys_overlay.clone();
        ov.set_filter(text);
    } else if let Some(id) = step.strip_prefix("act:") {
        run_action(state, id, None, coach::Via::Script);
    } else if let Some(rest) = step.strip_prefix("actvia:") {
        let mut parts = rest.splitn(2, ':');
        let how = parts.next().unwrap_or("");
        let id = parts.next().unwrap_or("");
        let via = match how {
            "overlay" => Some(coach::Via::Overlay),
            "click" => Some(coach::Via::Click),
            "key" => Some(coach::Via::Key),
            "typed" => Some(coach::Via::Typed),
            "script" => Some(coach::Via::Script),
            _ => None,
        };
        match via {
            Some(v) if !id.is_empty() => {
                run_action(state, id, None, v);
            }
            _ => println!("SCRIPT bad step {}", step),
        }
    } else if step == "coach?" {
        let line = {
            let s = state.borrow();
            s.coach.dump()
        };
        println!("{}", line);
    } else if let Some(text) = step.strip_prefix("combo:") {
        let mac = keymap::is_mac();
        let result = match keymap::parse_combo(text) {
            Some(c) => {
                let mut shift = c.shift;
                if c.key == "+" || c.key == "-" {
                    shift = false;
                }
                let digit = if c.key.len() == 1 && c.key.as_bytes()[0].is_ascii_digit() {
                    c.key.parse::<usize>().ok()
                } else {
                    None
                };
                match keymap::action_for(c.ctrl, shift, c.alt, c.cmd, &c.key, mac, &is_supported) {
                    Some(id) => {
                        run_action(state, id, digit, coach::Via::Script);
                        Some(id)
                    }
                    None => None,
                }
            }
            None => None,
        };
        match result {
            Some(id) => println!("COMBO {} -> {}", text, id),
            None => println!("COMBO {} -> none", text),
        }
    } else if step == "reload" {
        reload_config(state);
    } else if step == "cfg?" {
        let s = state.borrow();
        let cfg = s.cfg.clone();
        let reloads = s.config_reloads.get();
        println!(
            "CFG font={} scale={:.2} scrollback={} cursor={} blink={} theme={} reloads={}",
            cfg.font,
            cfg.font_scale,
            cfg.scrollback,
            cfg.cursor_shape,
            cfg.cursor_blink,
            cfg.theme,
            reloads
        );
    } else if let Some(text) = step.strip_prefix("say:") {
        handle_spoken(state, text);
    } else if step == "voice?" {
        let (enabled, available, state_name, last, intent) = {
            let s = state.borrow();
            let enabled = s.cfg.voice.enabled;
            let (available, state_name) = match &s.voice {
                Some(v) => {
                    let v = v.borrow();
                    (v.available().is_ok(), v.state().to_string())
                }
                None => (false, "idle".to_string()),
            };
            let last = if s.voice_last.is_empty() {
                "-".to_string()
            } else {
                s.voice_last.clone()
            };
            let intent = if s.voice_last_intent.is_empty() {
                "-".to_string()
            } else {
                s.voice_last_intent.clone()
            };
            (enabled, available, state_name, last, intent)
        };
        println!(
            "VOICE enabled={} available={} state={} last={} intent={}",
            enabled, available, state_name, last, intent
        );
    } else if step == "session?" {
        let (restored, tabs, panes, save_ok, last_bytes) = {
            let s = state.borrow();
            let restored = s.session_restored.get();
            let tabs = s.tabs.len();
            let panes: Vec<String> = s
                .tabs
                .iter()
                .map(|t| t.panes.len().to_string())
                .collect();
            let save_ok = s.session_save_ok;
            let last_bytes = s.session_last_bytes.get();
            (restored, tabs, panes.join(","), save_ok, last_bytes)
        };
        println!(
            "SESSION restored={} tabs={} panes={} save_ok={} last_bytes={}",
            restored, tabs, panes, save_ok, last_bytes
        );
    } else if step == "save" {
        if state.borrow().session_save_ok {
            save_session(state);
            println!("SAVE ok");
        } else {
            println!("SAVE off");
        }
    } else if step == "quit" {
        if state.borrow().session_save_ok {
            save_session(state);
        }
        return true;
    } else {
        println!("SCRIPT bad step {}", step);
    }
    false
}

fn schedule_script(
    steps: Rc<Vec<String>>,
    idx: Rc<RefCell<usize>>,
    state: Rc<RefCell<State>>,
    delay_ms: u64,
) {
    glib::timeout_add_local(Duration::from_millis(delay_ms), move || {
        let i = *idx.borrow();
        if i >= steps.len() {
            std::process::exit(0);
        }
        let step = steps[i].clone();
        *idx.borrow_mut() = i + 1;

        let mut next_delay = 600u64;
        if let Some(ms_str) = step.strip_prefix("wait:") {
            match ms_str.parse::<u64>() {
                Ok(ms) => next_delay = ms,
                Err(_) => println!("SCRIPT bad step {}", step),
            }
        } else {
            let quit = run_script_step(&step, &state);
            if quit {
                std::process::exit(0);
            }
        }

        if *idx.borrow() >= steps.len() {
            std::process::exit(0);
        }
        schedule_script(steps.clone(), idx.clone(), state.clone(), next_delay);
        glib::ControlFlow::Break
    });
}

fn run_discover(home: &std::path::Path, mac: bool) -> (String, i32) {
    let found = importer::discover(home, mac);
    let merged = importer::merge(&found);
    (importer::report(&found, &merged), 0)
}

fn import_source_for(found: &[importer::Found], key: &str) -> String {
    for f in found {
        let has = match key {
            "font" => f.font.is_some(),
            "font_scale" => f.font_size.is_some(),
            "scrollback" => f.scrollback.is_some(),
            "cursor_shape" => f.cursor_shape.is_some(),
            "cursor_blink" => f.cursor_blink.is_some(),
            "shell" => f.shell.is_some(),
            "opacity" => f.opacity.is_some(),
            _ => false,
        };
        if has {
            return f.source.clone();
        }
    }
    "unknown".to_string()
}

fn value_display(v: &serde_json::Value) -> String {
    match v {
        serde_json::Value::String(s) => s.clone(),
        other => other.to_string(),
    }
}

fn make_private(path: &std::path::Path) {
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

fn run_import(
    home: &std::path::Path,
    cfg_dir: &std::path::Path,
    mac: bool,
    force: bool,
) -> (String, i32) {
    let found = importer::discover(home, mac);
    let merged = importer::merge(&found);
    let patch = importer::to_config_patch(&merged);
    let empty = patch
        .as_object()
        .map(|m| m.is_empty())
        .unwrap_or(true);
    if empty {
        return ("nothing found\n".to_string(), 0);
    }
    let path = cfg_dir.join("config.json");
    let old_exists = path.is_file();
    let old_text = std::fs::read_to_string(&path).unwrap_or_default();
    let (new_text, applied, kept) = importer::apply_patch(&old_text, &patch, force);
    let mut out = String::new();
    for key in &applied {
        let val = patch
            .get(key)
            .map(value_display)
            .unwrap_or_default();
        let src = import_source_for(&found, key);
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

fn run_decide(json: &str) -> (String, i32) {
    (format!("{}\n", decide::decide_json(json)), 0)
}

fn run_decide_run(line: &str, cwd: &str, home: &str) -> (String, i32) {
    let d = decide::decide_run(line, cwd, home, false);
    match d.verdict {
        decide::Verdict::Allow => ("allow\n".to_string(), 0),
        _ => (format!("confirm {}: {}\n", d.rule, d.reason), 3),
    }
}

fn read_stdin_limited(max: usize) -> Result<String, String> {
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

fn config_text_ok(text: &str) -> bool {
    match serde_json::from_str::<serde_json::Value>(text) {
        Ok(v) => v.is_object(),
        Err(_) => false,
    }
}

fn config_diff(old: &config::Config, new: &config::Config) -> Vec<&'static str> {
    let mut out = Vec::new();
    if old.theme != new.theme { out.push("theme"); }
    if old.font != new.font { out.push("font"); }
    if old.font_scale != new.font_scale { out.push("font_scale"); }
    if old.fps != new.fps { out.push("fps"); }
    if old.idle_fps != new.idle_fps { out.push("idle_fps"); }
    if old.calm_fps != new.calm_fps { out.push("calm_fps"); }
    if old.calm_after != new.calm_after { out.push("calm_after"); }
    if old.still_after != new.still_after { out.push("still_after"); }
    if old.render_scale != new.render_scale { out.push("render_scale"); }
    if old.sky_max_pixels != new.sky_max_pixels { out.push("sky_max_pixels"); }
    if old.dim != new.dim { out.push("dim"); }
    if old.opacity != new.opacity { out.push("opacity"); }
    if old.reactive != new.reactive { out.push("reactive"); }
    if old.hud != new.hud { out.push("hud"); }
    if old.confirm_close != new.confirm_close { out.push("confirm_close"); }
    if old.confirm_risky != new.confirm_risky { out.push("confirm_risky"); }
    if old.scrollback != new.scrollback { out.push("scrollback"); }
    if old.shell != new.shell { out.push("shell"); }
    if old.cursor_shape != new.cursor_shape { out.push("cursor_shape"); }
    if old.cursor_blink != new.cursor_blink { out.push("cursor_blink"); }
    if old.width != new.width { out.push("window.width"); }
    if old.height != new.height { out.push("window.height"); }
    if old.sky_time != new.sky_time { out.push("sky_time"); }
    if old.focus != new.focus { out.push("focus"); }
    if old.ai.enabled != new.ai.enabled { out.push("ai.enabled"); }
    if old.ai.base_url != new.ai.base_url { out.push("ai.base_url"); }
    if old.ai.model != new.ai.model { out.push("ai.model"); }
    if old.ai.api_key != new.ai.api_key { out.push("ai.api_key"); }
    if old.ssh_command != new.ssh_command { out.push("ssh.command"); }
    if old.restore_session != new.restore_session { out.push("restore_session"); }
    if old.restore_scrollback != new.restore_scrollback { out.push("restore_scrollback"); }
    if old.shell_integration != new.shell_integration { out.push("shell_integration"); }
    if old.mac_text_keys != new.mac_text_keys { out.push("mac_text_keys"); }
    if old.restore_lines != new.restore_lines { out.push("restore_lines"); }
    if old.coach != new.coach { out.push("coach"); }
    if old.sky_moments != new.sky_moments { out.push("sky_moments"); }
    if old.day_stars != new.day_stars { out.push("day_stars"); }
    if old.next_step != new.next_step { out.push("next_step"); }
    if old.fix_it != new.fix_it { out.push("fix_it"); }
    if old.one_bar != new.one_bar { out.push("one_bar"); }
    if old.badges != new.badges { out.push("badges"); }
    if old.paste_guard != new.paste_guard { out.push("paste_guard"); }
    if old.peek != new.peek { out.push("peek"); }
    if old.recap != new.recap { out.push("recap"); }
    if old.sky_stars != new.sky_stars { out.push("sky_stars"); }
    out
}

fn schedule_config_reload(state: &Rc<RefCell<State>>) {
    let src = state.borrow().config_reload_source.clone();
    if let Some(old) = src.take() {
        old.remove();
    }
    let st = state.clone();
    let src_c = src.clone();
    let id = glib::timeout_add_local_once(Duration::from_millis(300), move || {
        src_c.set(None);
        reload_config(&st);
    });
    src.set(Some(id));
}

fn reload_config(state: &Rc<RefCell<State>>) {
    let path = config_dir_path().join("config.json");
    if path.is_file() {
        match std::fs::read_to_string(&path) {
            Ok(text) => {
                if !config_text_ok(&text) {
                    let already = state.borrow().config_invalid_toasted.get();
                    if !already {
                        state.borrow().config_invalid_toasted.set(true);
                        toast(state, "CONFIG NOT VALID \u{00b7} KEPT THE OLD ONE", 2500);
                    }
                    return;
                }
                state.borrow().config_invalid_toasted.set(false);
            }
            Err(e) => {
                eprintln!("vaanam-rs: read config: {}", e);
                return;
            }
        }
    } else {
        state.borrow().config_invalid_toasted.set(false);
    }
    let new = config::load();
    let old = state.borrow().cfg.clone();
    let changed = config_diff(&old, &new);
    if changed.is_empty() {
        return;
    }
    let new_rc = Rc::new(new);
    state.borrow_mut().cfg = new_rc.clone();
    if changed.contains(&"font_scale") {
        let scale = new_rc.font_scale.clamp(0.5, 3.0);
        state.borrow_mut().font_scale = scale;
    }
    let count = state.borrow().config_reloads.get() + 1;
    state.borrow().config_reloads.set(count);
    let terms = all_terms(state);
    for t in &terms {
        t.apply_config(&new_rc);
    }
    if changed.contains(&"theme") {
        apply_theme_by_name(state, &new_rc.theme, false);
    }
    if changed.contains(&"hud") {
        let hud = state.borrow().hud.clone();
        hud.set_shown(new_rc.hud);
        sync_findbar_margin(state);
    }
    if changed.contains(&"confirm_close") {
        state.borrow_mut().confirm_close = new_rc.confirm_close;
    }
    if changed.contains(&"sky_stars") {
        let ds = state.borrow().daysky.clone();
        ds.set_enabled(new_rc.sky_stars);
    }
    if let Some(sky) = state.borrow().sky.clone() {
        if changed.contains(&"fps") { sky.set_fps(new_rc.fps); }
        if changed.contains(&"calm_fps") { sky.set_calm_fps(new_rc.calm_fps); }
        if changed.contains(&"calm_after") { sky.set_calm_after(new_rc.calm_after); }
        if changed.contains(&"still_after") { sky.set_still_after(new_rc.still_after); }
        if changed.contains(&"dim") { sky.set_dim(new_rc.dim); }
        if changed.contains(&"reactive") { sky.set_reactive(new_rc.reactive); }
    }
    let live = [
        "theme", "font", "font_scale", "scrollback", "cursor_shape", "cursor_blink",
        "hud", "fps", "calm_fps", "calm_after", "still_after", "dim", "reactive",
        "confirm_close", "restore_scrollback", "shell_integration", "restore_lines",
        "mac_text_keys", "sky_moments", "day_stars", "next_step", "fix_it",
        "one_bar", "badges", "paste_guard", "peek", "recap", "sky_stars",
    ];
    let restart: Vec<&str> = changed
        .iter()
        .filter(|k| !live.contains(k))
        .cloned()
        .collect();
    if restart.is_empty() {
        toast(state, "CONFIG RELOADED", 2000);
    } else {
        let keys = restart.join(", ");
        toast(
            state,
            &format!("CONFIG RELOADED \u{00b7} RESTART FOR: {}", keys),
            2500,
        );
    }
}

fn run_script(
    script: &str,
    state: Rc<RefCell<State>>,
) {
    let steps: Vec<String> = script
        .split(';')
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .collect();
    if steps.is_empty() {
        std::process::exit(0);
    }
    let steps = Rc::new(steps);
    let idx = Rc::new(RefCell::new(0usize));
    schedule_script(steps, idx, state, 600);
}

#[cfg(test)]
mod cli_tests {
    use super::{run_decide_run, run_import};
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
    use super::new_window_args;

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
        assert!(super::config_text_ok(r#"{"theme":"sky"}"#));
        assert!(super::config_text_ok("{}"));
    }

    #[test]
    fn config_text_ok_rejects_bad() {
        assert!(!super::config_text_ok("{not json"));
        assert!(!super::config_text_ok(""));
        assert!(!super::config_text_ok("[1,2]"));
        assert!(!super::config_text_ok("123"));
    }

    #[test]
    fn config_diff_none() {
        let a = crate::config::Config::default();
        let b = crate::config::Config::default();
        assert!(super::config_diff(&a, &b).is_empty());
    }

    #[test]
    fn config_diff_one_key() {
        let a = crate::config::Config::default();
        let mut b = crate::config::Config::default();
        b.theme = "ember".to_string();
        assert_eq!(super::config_diff(&a, &b), vec!["theme"]);
    }

    #[test]
    fn config_diff_several_keys() {
        let a = crate::config::Config::default();
        let mut b = crate::config::Config::default();
        b.theme = "ember".to_string();
        b.fps = 60;
        b.font = "Mono".to_string();
        let mut got = super::config_diff(&a, &b);
        got.sort();
        assert_eq!(got, vec!["font", "fps", "theme"]);
    }

    #[test]
    fn level_bars_range() {
        assert_eq!(super::level_bars(0.0), "");
        assert_eq!(super::level_bars(1.0).chars().count(), 8);
        assert_eq!(super::level_bars(0.5).chars().count(), 4);
        assert_eq!(super::level_bars(-1.0), "");
        assert_eq!(super::level_bars(2.0).chars().count(), 8);
        assert_eq!(super::level_bars(f32::NAN), "");
    }

    #[test]
    fn session_text_without_saved_at_ignores_timestamp() {
        let a = r#"{"version":2,"saved_at":100,"tabs":[]}"#;
        let b = r#"{"version":2,"saved_at":999,"tabs":[]}"#;
        assert_eq!(
            super::session_text_without_saved_at(a),
            super::session_text_without_saved_at(b)
        );
    }

    #[test]
    fn session_text_without_saved_at_detects_change() {
        let a = r#"{"version":2,"saved_at":100,"tabs":[]}"#;
        let b = r#"{"version":2,"saved_at":100,"tabs":[1]}"#;
        assert_ne!(
            super::session_text_without_saved_at(a),
            super::session_text_without_saved_at(b)
        );
    }

    #[test]
    fn session_text_without_saved_at_bad_json() {
        assert_eq!(
            super::session_text_without_saved_at("not json"),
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
        let cwds = super::pane_cwds_from_layout(&l);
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
        let texts = super::pane_texts_from_layout(&l);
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
        super::fill_pane_scrollback(&mut l, &texts, &mut idx);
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
        use super::SpokenPlan;
        use crate::intents::Intent;
        assert_eq!(
            super::spoken_plan(&Intent::None, false),
            SpokenPlan::Nothing
        );
        assert_eq!(
            super::spoken_plan(&Intent::Action("split-right".into()), true),
            SpokenPlan::RunAction("split-right".into())
        );
        assert_eq!(
            super::spoken_plan(&Intent::Action("nope".into()), false),
            SpokenPlan::Fallback("nope".into())
        );
        assert_eq!(
            super::spoken_plan(&Intent::Theme("ember".into()), false),
            SpokenPlan::SetTheme("ember".into())
        );
        assert_eq!(
            super::spoken_plan(&Intent::Theme("next".into()), false),
            SpokenPlan::NextTheme
        );
        assert_eq!(
            super::spoken_plan(&Intent::Ssh("nas".into()), false),
            SpokenPlan::OpenSsh("nas".into())
        );
        assert_eq!(
            super::spoken_plan(&Intent::Ping("nas".into()), false),
            SpokenPlan::TypeLine("ping -c 4 nas".into())
        );
        assert_eq!(
            super::spoken_plan(&Intent::Ping("all".into()), false),
            SpokenPlan::Fallback("ping all".into())
        );
        assert_eq!(
            super::spoken_plan(&Intent::Ping("bad host!".into()), false),
            SpokenPlan::Fallback("bad host!".into())
        );
        assert_eq!(
            super::spoken_plan(
                &Intent::Focus { cmd: "start".into(), minutes: Some(25), text: None },
                false
            ),
            SpokenPlan::Focus { cmd: "start".into(), minutes: Some(25), text: None }
        );
        assert_eq!(
            super::spoken_plan(
                &Intent::Focus { cmd: "bogus".into(), minutes: None, text: None },
                false
            ),
            SpokenPlan::Fallback("bogus".into())
        );
        assert_eq!(
            super::spoken_plan(&Intent::Unknown("hello".into()), false),
            SpokenPlan::Fallback("hello".into())
        );
    }
}

fn main() -> glib::ExitCode {
    let added = os::fix_gui_path();
    if !added.is_empty() {
        eprintln!("vaanam-rs: PATH + {}", added.join(":"));
    }
    let proc_start = Instant::now();
    if let Some((old, new)) = os::clamp_nofile() {
        eprintln!("vaanam-rs: open-file limit {} -> {}", old, new);
    }
    let opts = parse_args();

    if opts.help {
        usage();
        return glib::ExitCode::SUCCESS;
    }
    if opts.version {
        println!("vaanam-rs {}", env!("CARGO_PKG_VERSION"));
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
        let mut eng = SuggestEngine::new(None, 4000, None, None);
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

    let mut cfg = config::load();
    if let Some(t) = &opts.theme {
        if !t.is_empty() {
            cfg.theme = t.clone();
        }
    }
    if opts.script.is_some() && std::env::var("VAANAM_CONFIG_DIR").is_err() {
        let tmp = std::env::temp_dir().join(format!("vaanam-script-{}", std::process::id()));
        let _ = std::fs::create_dir_all(&tmp);
        std::env::set_var("VAANAM_CONFIG_DIR", &tmp);
    }
    let cfg = Rc::new(cfg);
    let theme = themes::get(&cfg.theme);

    let app = Application::builder()
        .application_id(APP_ID)
        .flags(gio::ApplicationFlags::NON_UNIQUE)
        .build();

    let opts = Rc::new(opts);
    let cfg_for_activate = cfg.clone();
    let opts_for_activate = opts.clone();

    app.connect_activate(move |app| {
        let _ = vteprops::install();
        let win = ApplicationWindow::builder()
            .application(app)
            .title(APP_TITLE)
            .default_width(cfg_for_activate.width)
            .default_height(cfg_for_activate.height)
            .build();

        let overlay = Overlay::new();
        win.set_child(Some(&overlay));

        let sky = if opts_for_activate.no_sky {
            None
        } else {
            let s = Sky::new(shader_dir(), &cfg_for_activate);
            s.set_theme(theme, false);
            overlay.set_child(Some(s.widget()));
            Some(s)
        };

        if sky.is_none() {
            let bg = GtkBox::new(Orientation::Vertical, 0);
            bg.set_hexpand(true);
            bg.set_vexpand(true);
            overlay.set_child(Some(&bg));
        }

        let content = GtkBox::new(Orientation::Vertical, 0);
        content.set_margin_top(10);
        content.set_margin_bottom(10);
        content.set_margin_start(10);
        content.set_margin_end(10);
        content.set_hexpand(true);
        content.set_vexpand(true);

        let strip = GtkBox::new(Orientation::Horizontal, 4);
        strip.add_css_class("tabstrip");
        strip.set_halign(gtk4::Align::Start);
        strip.set_margin_bottom(6);

        let tabs_box = GtkBox::new(Orientation::Horizontal, 2);
        let plus_button = Button::with_label("+");
        plus_button.add_css_class("plus-button");
        plus_button.set_has_frame(false);
        plus_button.set_focus_on_click(false);
        plus_button.set_focusable(false);
        strip.append(&tabs_box);
        strip.append(&plus_button);
        let topbar = topbar::TopBar::new(theme);
        topbar.set_left(&strip);

        let stack = Stack::new();
        stack.set_hexpand(true);
        stack.set_vexpand(true);
        stack.set_transition_type(gtk4::StackTransitionType::Crossfade);
        stack.set_transition_duration(120);

        content.append(&topbar.widget());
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
        overlay.add_overlay(daysky.widget());

        let main_row = GtkBox::new(Orientation::Horizontal, 0);
        main_row.set_hexpand(true);
        main_row.set_vexpand(true);
        main_row.append(&content);
        main_row.append(&hud.widget());
        overlay.add_overlay(&main_row);

        let css = CssProvider::new();
        apply_css(&css, theme);
        if let Some(display) = gdk::Display::default() {
            gtk4::style_context_add_provider_for_display(
                &display,
                &css,
                gtk4::STYLE_PROVIDER_PRIORITY_APPLICATION,
            );
        }

        let history = std::env::var("VAANAM_HISTORY_FILE")
            .ok()
            .filter(|s| !s.is_empty())
            .map(PathBuf::from);
        let mut eng = SuggestEngine::new(history.as_deref(), 4000, None, None);
        eng.load();
        let engine = Rc::new(RefCell::new(eng));

        let keys_overlay = KeysOverlay::new(is_supported);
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

        let stars = views::Stars::new(theme);
        stars.view.widget().set_halign(gtk4::Align::Fill);
        stars.view.widget().set_valign(gtk4::Align::Fill);
        stars.view.widget().set_visible(false);
        overlay.add_overlay(stars.view.widget());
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
        toast_label.set_halign(gtk4::Align::Center);
        toast_label.set_valign(gtk4::Align::End);
        toast_label.set_margin_bottom(28);
        toast_label.set_can_target(false);
        toast_label.set_visible(false);
        overlay.add_overlay(&toast_label);

        let focus_jot_entry = gtk4::Entry::new();
        focus_jot_entry.add_css_class("vfb-jot");
        focus_jot_entry.set_placeholder_text(Some("Park a thought, then Enter"));
        focus_jot_entry.set_size_request(420, -1);
        focus_jot_entry.set_halign(gtk4::Align::Center);
        focus_jot_entry.set_valign(gtk4::Align::Start);
        focus_jot_entry.set_margin_top(60);
        focus_jot_entry.set_visible(false);
        overlay.add_overlay(&focus_jot_entry);

        overlay.add_overlay(keys_overlay.widget());
        overlay.add_overlay(&sshpick.widget());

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

        let state = Rc::new(RefCell::new(State {
            window: win.clone(),
            overlay: overlay.clone(),
            stack,
            strip: topbar.widget(),
            topbar: topbar.clone(),
            tabs_box,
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
            session_save_ok: session_save_allowed(&opts_for_activate, &cfg_for_activate),
            close_guard_key: RefCell::new(None),
            close_guard_at: Cell::new(None),
            close_guard_skip: Cell::new(false),
            toast_label: toast_label.clone(),
            toast_source: Rc::new(Cell::new(None)),
            findbar: findbar.clone(),
            find_term: RefCell::new(None),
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
        }));

        views::wire(&state);
        views::wire_bar(&state);

        {
            let st = state.clone();
            let ds = daysky.clone();
            glib::timeout_add_local_once(Duration::from_millis(50), move || {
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
            findbar.connect_changed(move |text| {
                let term = active_term(&st);
                if let Some(t) = term {
                    *st.borrow().find_term.borrow_mut() = Some(t.clone());
                    let ok = t.search_set(text);
                    if !ok {
                        return false;
                    }
                    if text.is_empty() {
                        return true;
                    }
                    t.search_prev()
                } else {
                    false
                }
            });
        }
        {
            let st = state.clone();
            findbar.connect_step(move |forward| {
                let term = active_term(&st);
                if let Some(t) = term {
                    *st.borrow().find_term.borrow_mut() = Some(t.clone());
                    if forward {
                        t.search_next()
                    } else {
                        t.search_prev()
                    }
                } else {
                    false
                }
            });
        }
        {
            let st = state.clone();
            findbar.connect_closed(move || {
                let term = st.borrow().find_term.borrow_mut().take();
                if let Some(t) = term {
                    t.search_clear();
                }
                let panes = {
                    let s = st.borrow();
                    active_tab(&s).map(|t| t.panes.clone())
                };
                if let Some(p) = panes {
                    p.focus_active();
                }
            });
        }
        {
            let st = state.clone();
            askbar.connect_ask(move |query| {
                action_ask_query(&st, query);
            });
        }
        {
            let st = state.clone();
            askbar.connect_use(move |cmd| {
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
        }
        {
            let st = state.clone();
            askbar.connect_closed(move || {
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
            });
        }

        {
            let st = state.clone();
            focus_jot_entry.connect_activate(move |entry| {
                let text = entry.text().to_string();
                entry.set_text("");
                entry.set_visible(false);
                focus_jot_text(&st, &text);
                focus_focus_terminal(&st);
            });
        }
        {
            let st = state.clone();
            let entry_c = focus_jot_entry.clone();
            let key = EventControllerKey::new();
            key.connect_key_pressed(move |_c, keyval, _kc, _mods| {
                if keyval == gdk::Key::Escape {
                    entry_c.set_text("");
                    entry_c.set_visible(false);
                    focus_focus_terminal(&st);
                    return glib::Propagation::Stop;
                }
                glib::Propagation::Proceed
            });
            focus_jot_entry.add_controller(key);
        }

        {
            let st = state.clone();
            keys_overlay.connect_run(move |id| {
                run_action(&st, id, None, coach::Via::Overlay)
            });
        }
        {
            let st = state.clone();
            keys_overlay.connect_closed(move || {
                let panes = {
                    let s = st.borrow();
                    active_tab(&s).map(|t| t.panes.clone())
                };
                if let Some(p) = panes {
                    p.focus_active();
                }
            });
        }
        {
            let st = state.clone();
            sshpick.connect_pick(move |alias| {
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
                coach_after(&st, "ssh", coach::Via::Click);
            });
        }
        {
            let st = state.clone();
            sshpick.connect_closed(move || {
                let panes = {
                    let s = st.borrow();
                    active_tab(&s).map(|t| t.panes.clone())
                };
                if let Some(p) = panes {
                    p.focus_active();
                }
            });
        }

        {
            let st = state.clone();
            plus_button.connect_clicked(move |_| {
                let cwd = {
                    let s = st.borrow();
                    match active_tab(&s) {
                        Some(t) => {
                            let term = t.panes.active();
                            term.cwd()
                        }
                        None => None,
                    }
                };
                add_tab(&st, cwd.as_deref(), None);
                coach_after(&st, "new-tab", coach::Via::Click);
            });
        }

        {
            let st = state.clone();
            let bar = state.borrow().topbar.clone();
            bar.connect_action(move |id| {
                let _ = run_action(&st, id, None, coach::Via::Click);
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
            || opts_for_activate.cwd.is_some();
        let want_restore = match restore_forced {
            Some(v) => v,
            None => cfg_for_activate.restore_session && !no_restore_opts,
        };
        let mut restored = false;
        if want_restore {
            if let Some(sess) = session::load(&session_path()) {
                if session::worth_restoring(&sess) {
                    let now = session_now_secs();
                    let mut opened = 0usize;
                    let mut active_id: Option<usize> = None;
                    let mut total_panes = 0usize;
                    for (i, tab) in sess.tabs.iter().enumerate() {
                        if opened >= 12 {
                            break;
                        }
                        if let Some(id) = restore_tab(&state, tab, sess.saved_at, now) {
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
        if !restored {
            add_tab(
                &state,
                opts_for_activate.cwd.as_deref(),
                opts_for_activate.exec.as_deref(),
            );
        }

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
            key.connect_key_pressed(move |_controller, keyval, _keycode, mods| {
                if st.borrow().input_locked.get() {
                    return glib::Propagation::Stop;
                }
                {
                    let card = st.borrow().recap_card.clone();
                    if card.is_shown() {
                        card.hide();
                    }
                }
                if keyval != gdk::Key::Return && keyval != gdk::Key::KP_Enter {
                    if let Some(t) = active_term(&st) {
                        t.clear_risk();
                    }
                }
                let jot_entry = st.borrow().focus_jot_entry.clone();
                if gtk4::prelude::WidgetExt::is_visible(&jot_entry) {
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
                        let is_find = keyval == gdk::Key::f
                            && ((ctrl && shift && !alt) || (mac && cmd && !alt));
                        if is_find {
                            action_find(&st);
                            return glib::Propagation::Stop;
                        }
                        return glib::Propagation::Proceed;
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

                // Ghost keys first, for the active tab.
                if !ctrl && !shift && !alt {
                    if keyval == gdk::Key::Tab || keyval == gdk::Key::ISO_Left_Tab {
                        if ghost_key(&st, "Tab") {
                            return glib::Propagation::Stop;
                        }
                        note_typed_active(&st);
                        return glib::Propagation::Proceed;
                    }
                    if keyval == gdk::Key::Right || keyval == gdk::Key::End {
                        if ghost_key(&st, "Right") {
                            return glib::Propagation::Stop;
                        }
                        note_typed_active(&st);
                        return glib::Propagation::Proceed;
                    }
                    if keyval == gdk::Key::Escape {
                        if ghost_key(&st, "Esc") {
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
                if ctrl && !shift && !alt
                    && (keyval == gdk::Key::Return || keyval == gdk::Key::KP_Enter)
                {
                    if ghost_key(&st, "CtrlEnter") {
                        return glib::Propagation::Stop;
                    }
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
            });
        }
        win.add_controller(key);

        // Pointer motion for parallax.
        let motion = EventControllerMotion::new();
        {
            let sky = sky.clone();
            let area = sky.as_ref().map(|s| s.widget().clone());
            motion.connect_motion(move |_c, x, y| {
                if let (Some(s), Some(a)) = (&sky, &area) {
                    let w = a.width().max(1) as f32;
                    let h = a.height().max(1) as f32;
                    s.set_pointer((x as f32 / w).clamp(0.0, 1.0), (y as f32 / h).clamp(0.0, 1.0));
                }
            });
        }
        win.add_controller(motion);

        // Window focus -> sky active state.
        {
            let sky = sky.clone();
            let st = state.clone();
            win.connect_is_active_notify(move |w| {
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
            });
        }

        // Cursor position to the shader, 20 times a second while focused.
        {
            let st = state.clone();
            glib::timeout_add_local(Duration::from_millis(50), move || {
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
            glib::timeout_add_local(Duration::from_millis(1000), move || {
                let (hud, term) = {
                    let s = st.borrow();
                    if !s.hud.is_shown() {
                        return glib::ControlFlow::Continue;
                    }
                    (s.hud.clone(), active_tab(&s).map(|t| t.panes.active()))
                };
                let cwd = term.and_then(|t| t.cwd());
                hud.set_cwd(cwd.as_deref());
                glib::ControlFlow::Continue
            });
        }

        // Refresh tab titles.
        {
            let st = state.clone();
            glib::timeout_add_local(Duration::from_millis(500), move || {
                let mut s = st.borrow_mut();
                for t in s.tabs.iter_mut() {
                    let title = t.panes.active().title();
                    if title != t.title {
                        t.title = title.clone();
                        t.title_button.set_label(&title);
                    }
                }
                glib::ControlFlow::Continue
            });
        }

        // First-frame report.
        if let Some(s) = sky.clone() {
            let started = Instant::now();
            glib::timeout_add_local(Duration::from_millis(5), move || {
                let stats = s.stats();
                if stats.frames > 0 {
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
            glib::timeout_add_local(Duration::from_secs_f64(shot_at), move || {
                take_shot(&overlay_shot, &win_shot, &path);
                glib::ControlFlow::Break
            });
        }

        // Self-test of all shaders.
        if opts_for_activate.self_test {
            let sky = sky.clone();
            glib::timeout_add_local(Duration::from_millis(500), move || {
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
                std::process::exit(code);
            });
        }

        // Scripted run: steps executed on a glib timeout after the first frame.
        if let Some(script) = opts_for_activate.script.clone() {
            let st_script = state.clone();
            let started = Instant::now();
            glib::timeout_add_local(Duration::from_millis(5), move || {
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
            glib::timeout_add_local(Duration::from_secs_f64(secs), move || {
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
                std::process::exit(0);
            });
        }

        win.present();

        {
            let st = state.clone();
            glib::idle_add_local_once(move || {
                focus_terminal_if_free(&st);
            });
        }
        {
            let st = state.clone();
            glib::timeout_add_local_once(Duration::from_millis(150), move || {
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
            let watch_off = std::env::var("VAANAM_CONFIG_WATCH")
                .map(|v| v == "off")
                .unwrap_or(false);
            if !watch_off {
                let dir = config_dir_path();
                let _ = std::fs::create_dir_all(&dir);
                let path = dir.join("config.json");
                let file = gio::File::for_path(&path);
                match file.monitor_file(gio::FileMonitorFlags::WATCH_MOVES, gio::Cancellable::NONE) {
                    Ok(mon) => {
                        let st = state.clone();
                        mon.connect_changed(move |_m, _f, _o, _e| {
                            schedule_config_reload(&st);
                        });
                        state.borrow_mut().config_monitor = Some(mon);
                    }
                    Err(e) => eprintln!("vaanam-rs: config monitor: {}", e),
                }
            }
        }

        // Periodic session save.
        if state.borrow().session_save_ok {
            schedule_session_timer(&state);
        }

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
            win.connect_close_request(move |_| {
                if st.borrow().close_guard_skip.get() {
                    st.borrow().close_guard_skip.set(false);
                    let s = st.borrow();
                    s.focus.borrow_mut().save();
                    return glib::Propagation::Proceed;
                }
                let terms = all_terms(&st);
                if !close_guard(&st, "window".to_string(), &terms) {
                    return glib::Propagation::Stop;
                }
                if st.borrow().session_save_ok {
                    save_session(&st);
                }
                let s = st.borrow();
                s.focus.borrow_mut().save();
                glib::Propagation::Proceed
            });
        }
    });

    app.run_with_args::<&str>(&[])
}
