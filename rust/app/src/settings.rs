// Settings as data: the table the settings window shows and edits.
// Pure: no GTK, no window, only config and JSON.

use std::sync::OnceLock;

use serde_json::{Map, Value};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Page {
    Look,
    Text,
    Helpers,
    Keys,
    Profiles,
    Window,
    Privacy,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Kind {
    Switch,
    Slider {
        min: f64,
        max: f64,
        step: f64,
        unit: &'static str,
        percent: bool,
    },
    Choice(&'static [(&'static str, &'static str)]),
    Sky,
    Font,
    Text { hint: &'static str },
    Scheme,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Item {
    pub key: &'static str,
    pub page: Page,
    pub group: &'static str,
    pub label: &'static str,
    pub help: &'static str,
    pub kind: Kind,
    pub restart: bool,
}

static CURSOR_CHOICES: &[(&str, &str)] = &[
    ("block", "Block"),
    ("ibeam", "I-beam"),
    ("underline", "Underline"),
];

static PROMPT_CHOICES: &[(&str, &str)] = &[
    ("own", "My own"),
    ("vaanam", "Vaanam"),
];

static TOP_ROW_CHOICES: &[(&str, &str)] = &[("always", "Always"), ("tabs", "With 2 tabs or more")];
static TITLEBAR_CHOICES: &[(&str, &str)] = &[
    ("sky", "Sky"),
    ("system", "System"),
];

static KEY_SET_CHOICES: &[(&str, &str)] = &[
    ("vaanam", "Vaanam"),
    ("tmux", "tmux style"),
];

static TEXT_GROUND_CHOICES: &[(&str, &str)] = &[
    ("auto", "Automatic"),
    ("clear", "Clear"),
    ("half", "Half"),
    ("most", "Most"),
    ("full", "Full"),
];

static FONT_WEIGHT_CHOICES: &[(&str, &str)] = &[
    ("auto", "Automatic"),
    ("light", "Light"),
    ("normal", "Normal"),
    ("medium", "Medium"),
    ("semibold", "Semibold"),
    ("bold", "Bold"),
];

static CONTROL_CHOICES: &[(&str, &str)] = &[
    ("off", "Off"),
    ("look", "Look"),
    ("write", "Write"),
    ("run", "Run"),
];

static CONTROL_TEXT_CHOICES: &[(&str, &str)] = &[
    ("own", "Own pane"),
    ("all", "All panes"),
];

static QUICK_SIZE_CHOICES: &[(&str, &str)] = &[
    ("wide", "Wide"),
    ("max", "Maximized"),
    ("normal", "Like other windows"),
];

static MOTION_CHOICES: &[(&str, &str)] = &[
    ("auto", "Auto"),
    ("on", "On"),
    ("off", "Off"),
];

static ITEMS: &[Item] = &[
    // Look
    Item {
        key: "theme",
        page: Page::Look,
        group: "Sky",
        label: "Sky",
        help: "The sky behind your terminal.",
        kind: Kind::Sky,
        restart: false,
    },
    Item {
        key: "dim",
        page: Page::Look,
        group: "Sky",
        label: "Darker sky",
        help: "How much the sky is darkened under the glass.",
        kind: Kind::Slider {
            min: 0.0,
            max: 1.0,
            step: 0.05,
            unit: "%",
            percent: true,
        },
        restart: false,
    },
    Item {
        key: "sky_stars",
        page: Page::Look,
        group: "Sky",
        label: "Stars of your day",
        help: "Show the stars of your day in the sky.",
        kind: Kind::Switch,
        restart: false,
    },
    Item {
        key: "sky_moments",
        page: Page::Look,
        group: "Sky",
        label: "Shooting stars and embers",
        help: "Shooting stars and embers when a command ends.",
        kind: Kind::Switch,
        restart: false,
    },
    Item {
        key: "kolam_day",
        page: Page::Look,
        group: "Sky",
        label: "Kolam of the day",
        help: "A new kolam each day in the side panel; your commands draw it.",
        kind: Kind::Switch,
        restart: false,
    },
    Item {
        key: "my_kolam",
        page: Page::Look,
        group: "Sky",
        label: "Your own kolam",
        help: "A code from vaanam.genwhy.ai (Draw, Copy code). Empty: the kolam of today.",
        kind: Kind::Text { hint: "" },
        restart: false,
    },
    Item {
        key: "kolam_turn",
        page: Page::Look,
        group: "Sky",
        label: "How fast the kolam turns",
        help: "1 is normal, 0 stands still.",
        kind: Kind::Slider {
            min: 0.0,
            max: 5.0,
            step: 0.5,
            unit: "",
            percent: false,
        },
        restart: false,
    },
    Item {
        key: "reactive",
        page: Page::Look,
        group: "Sky",
        label: "Sky reacts to typing",
        help: "The sky answers your typing and output.",
        kind: Kind::Switch,
        restart: false,
    },
    Item {
        key: "meteor_every",
        page: Page::Look,
        group: "Sky",
        label: "A big meteor about every",
        help: "Minutes between big meteors; 0 means never.",
        kind: Kind::Slider {
            min: 0.0,
            max: 30.0,
            step: 1.0,
            unit: " min",
            percent: false,
        },
        restart: false,
    },
    Item {
        key: "cursor_trail",
        page: Page::Look,
        group: "Sky",
        label: "Cursor leaves a trail of light",
        help: "The sky keeps a short trail behind the cursor.",
        kind: Kind::Switch,
        restart: false,
    },
    Item {
        key: "reduce_motion",
        page: Page::Look,
        group: "Motion",
        label: "Less motion",
        help: "The sky stands still and cards do not slide. Auto: as your desktop says.",
        kind: Kind::Choice(MOTION_CHOICES),
        restart: false,
    },
    Item {
        key: "still_after",
        page: Page::Look,
        group: "Motion",
        label: "Sky stands still after",
        help: "Seconds without input before the sky stops moving.",
        kind: Kind::Slider {
            min: 0.0,
            max: 1800.0,
            step: 30.0,
            unit: " s",
            percent: false,
        },
        restart: false,
    },
    Item {
        key: "fps",
        page: Page::Look,
        group: "Motion",
        label: "Frames per second",
        help: "Frames per second for the sky.",
        kind: Kind::Slider {
            min: 10.0,
            max: 60.0,
            step: 5.0,
            unit: "",
            percent: false,
        },
        restart: false,
    },
    Item {
        key: "hud",
        page: Page::Look,
        group: "Layout",
        label: "Side panel",
        help: "Show the side panel with machine and cluster status.",
        kind: Kind::Switch,
        restart: false,
    },
    Item {
        key: "opacity",
        page: Page::Look,
        group: "Layout",
        label: "Window opacity",
        help: "How solid the window is.",
        kind: Kind::Slider {
            min: 0.5,
            max: 1.0,
            step: 0.05,
            unit: "%",
            percent: true,
        },
        restart: false,
    },
    // Text
    Item {
        key: "font",
        page: Page::Text,
        group: "Text",
        label: "Font",
        help: "Font for the terminal text.",
        kind: Kind::Font,
        restart: false,
    },
    Item {
        key: "font_scale",
        page: Page::Text,
        group: "Text",
        label: "Text size",
        help: "Size of the terminal text.",
        kind: Kind::Slider {
            min: 0.5,
            max: 3.0,
            step: 0.05,
            unit: " x",
            percent: false,
        },
        restart: false,
    },
    Item {
        key: "colours",
        page: Page::Text,
        group: "Colours of the text",
        label: "Text colours",
        help: "A colour scheme for the text. The picker shows them live.",
        kind: Kind::Scheme,
        restart: false,
    },
    Item {
        key: "colours_light",
        page: Page::Text,
        group: "Colours of the text",
        label: "Text colours on a light desktop",
        help: "Used while your desktop is light. Empty: the same.",
        kind: Kind::Scheme,
        restart: false,
    },
    Item {
        key: "text_ground",
        page: Page::Text,
        group: "Colours of the text",
        label: "Ground behind the text",
        help: "How much of the sky the colour scheme covers.",
        kind: Kind::Choice(TEXT_GROUND_CHOICES),
        restart: false,
    },
    Item {
        key: "min_contrast",
        page: Page::Text,
        group: "Colours of the text",
        label: "Lowest contrast",
        help: "Colours that are too close to the ground get lighter or darker. 1 is off.",
        kind: Kind::Slider {
            min: 1.0,
            max: 7.0,
            step: 0.5,
            unit: "",
            percent: false,
        },
        restart: false,
    },
    Item {
        key: "high_contrast",
        page: Page::Text,
        group: "Colours of the text",
        label: "High contrast",
        help: "Clear Dark or Clear Light for the text, and stronger grey in the cards. Never against your own colours. Auto: as your desktop says.",
        kind: Kind::Choice(MOTION_CHOICES),
        restart: false,
    },
    Item {
        key: "bold_bright",
        page: Page::Text,
        group: "Colours of the text",
        label: "Bold text in bright colours",
        help: "Show bold text in the bright colour of the palette.",
        kind: Kind::Switch,
        restart: false,
    },
    Item {
        key: "text_blink",
        page: Page::Text,
        group: "Colours of the text",
        label: "Blinking text",
        help: "Let text blink when the program asks for it.",
        kind: Kind::Switch,
        restart: false,
    },
    Item {
        key: "cursor_colour",
        page: Page::Text,
        group: "Colours of the text",
        label: "Cursor colour",
        help: "#rrggbb, or text. Empty: from the colours.",
        kind: Kind::Text { hint: "" },
        restart: false,
    },
    Item {
        key: "font_fallback",
        page: Page::Text,
        group: "Font",
        label: "More fonts",
        help: "Fonts for signs that the first font lacks, with commas.",
        kind: Kind::Text { hint: "" },
        restart: false,
    },
    Item {
        key: "font_weight",
        page: Page::Text,
        group: "Font",
        label: "Weight",
        help: "Weight of the terminal text.",
        kind: Kind::Choice(FONT_WEIGHT_CHOICES),
        restart: false,
    },
    Item {
        key: "line_height",
        page: Page::Text,
        group: "Font",
        label: "Line height",
        help: "1 is tight, 0 is automatic.",
        kind: Kind::Slider {
            min: 0.0,
            max: 2.0,
            step: 0.05,
            unit: "",
            percent: false,
        },
        restart: false,
    },
    Item {
        key: "cell_width",
        page: Page::Text,
        group: "Font",
        label: "Letter spacing",
        help: "Width of each cell; 1 is normal.",
        kind: Kind::Slider {
            min: 1.0,
            max: 2.0,
            step: 0.05,
            unit: "",
            percent: false,
        },
        restart: false,
    },
    Item {
        key: "cursor_shape",
        page: Page::Text,
        group: "Text",
        label: "Cursor shape",
        help: "Shape of the terminal cursor.",
        kind: Kind::Choice(CURSOR_CHOICES),
        restart: false,
    },
    Item {
        key: "cursor_blink",
        page: Page::Text,
        group: "Text",
        label: "Blinking cursor",
        help: "Let the cursor blink.",
        kind: Kind::Switch,
        restart: false,
    },
    Item {
        key: "scrollback",
        page: Page::Text,
        group: "Text",
        label: "Scrollback",
        help: "Lines kept above the screen. The last step means no limit.",
        kind: Kind::Slider {
            min: 1000.0,
            max: 201000.0,
            step: 1000.0,
            unit: " lines",
            percent: false,
        },
        restart: false,
    },
    Item {
        key: "scrollback_command",
        page: Page::Text,
        group: "Text",
        label: "Scrollback opens with",
        help: "Program that shows the scrollback, for example nvim -R. Empty: $PAGER, else less.",
        kind: Kind::Text { hint: "less" },
        restart: false,
    },
    Item {
        key: "prompt",
        page: Page::Text,
        group: "Prompt",
        label: "Prompt",
        help: "A small prompt with folder and git branch, for new tabs.",
        kind: Kind::Choice(PROMPT_CHOICES),
        restart: false,
    },
    // Helpers
    Item {
        key: "fix_it",
        page: Page::Helpers,
        group: "Helpers",
        label: "Fix a failed command",
        help: "Offer a repaired command after a failure.",
        kind: Kind::Switch,
        restart: false,
    },
    Item {
        key: "next_step",
        page: Page::Helpers,
        group: "Helpers",
        label: "Next step",
        help: "Suggest the likely next command.",
        kind: Kind::Switch,
        restart: false,
    },
    Item {
        key: "one_bar",
        page: Page::Helpers,
        group: "Helpers",
        label: "One bar",
        help: "One bar to search actions, commands, hosts and folders.",
        kind: Kind::Switch,
        restart: false,
    },
    Item {
        key: "badges",
        page: Page::Helpers,
        group: "Helpers",
        label: "Exit and time badges",
        help: "Show exit code and long time signs at the right edge.",
        kind: Kind::Switch,
        restart: false,
    },
    Item {
        key: "relay",
        page: Page::Privacy,
        group: "Programs",
        label: "Listen to programs (new tabs)",
        help: "Lets programs copy to the clipboard, send notes, use exact keys and show pictures. Counts for new tabs. On a Mac it is off until you switch it on.",
        kind: Kind::Switch,
        restart: false,
    },
    Item {
        key: "program_clipboard",
        page: Page::Privacy,
        group: "Programs",
        label: "Programs may copy",
        help: "A program can put text on the clipboard (OSC 52). It can never read it.",
        kind: Kind::Switch,
        restart: false,
    },
    Item {
        key: "program_notes",
        page: Page::Privacy,
        group: "Programs",
        label: "Programs may send notes",
        help: "A program can show a short note or its progress (OSC 9, 777, 99).",
        kind: Kind::Switch,
        restart: false,
    },
    Item {
        key: "program_keys",
        page: Page::Privacy,
        group: "Programs",
        label: "Exact keys for programs",
        help: "Editors can tell Ctrl+I from Tab and Shift+Enter from Enter, and games see when a key goes up (kitty keyboard protocol).",
        kind: Kind::Switch,
        restart: false,
    },
    Item {
        key: "program_pictures",
        page: Page::Privacy,
        group: "Programs",
        label: "Programs may show pictures",
        help: "Pictures inside the text: sixel, kitty and iTerm2 formats. Only data that is sent inline; no file is ever opened.",
        kind: Kind::Switch,
        restart: false,
    },
    Item {
        key: "program_titles",
        page: Page::Privacy,
        group: "Programs",
        label: "Programs may name the tab",
        help: "A program that runs can show its own title in the tab (OSC 0, 2). Your own name for a tab always wins.",
        kind: Kind::Switch,
        restart: false,
    },
    Item {
        key: "peek",
        page: Page::Helpers,
        group: "Helpers",
        label: "File peek",
        help: "Show a card with file details under the pointer.",
        kind: Kind::Switch,
        restart: false,
    },
    Item {
        key: "coach",
        page: Page::Helpers,
        group: "Helpers",
        label: "Key coach",
        help: "Show tips for keys you have not used yet.",
        kind: Kind::Switch,
        restart: false,
    },
    Item {
        key: "recap",
        page: Page::Helpers,
        group: "Helpers",
        label: "Recap",
        help: "Show where you were and a summary of the day.",
        kind: Kind::Switch,
        restart: false,
    },
    Item {
        key: "sticky",
        page: Page::Helpers,
        group: "Helpers",
        label: "Command stays on top while you scroll",
        help: "Keep the running command in a header while you scroll back.",
        kind: Kind::Switch,
        restart: false,
    },
    Item {
        key: "expected_time",
        page: Page::Helpers,
        group: "Helpers",
        label: "Time left of long commands",
        help: "Show how much time a long command has left.",
        kind: Kind::Switch,
        restart: false,
    },
    Item {
        key: "restore_session",
        page: Page::Helpers,
        group: "Helpers",
        label: "Restore session",
        help: "Reopen your tabs and folders after a restart.",
        kind: Kind::Switch,
        restart: false,
    },
    Item {
        key: "restore_scrollback",
        page: Page::Helpers,
        group: "Helpers",
        label: "Restore scrollback",
        help: "Bring back the last lines of each tab after a restart.",
        kind: Kind::Switch,
        restart: false,
    },
    Item {
        key: "ai.enabled",
        page: Page::Helpers,
        group: "Assistant",
        label: "Assistant",
        help: "Let the assistant suggest and explain commands.",
        kind: Kind::Switch,
        restart: false,
    },
    Item {
        key: "ai.base_url",
        page: Page::Helpers,
        group: "Assistant",
        label: "Server address",
        help: "Address of your AI server; put the API key into local.json by hand.",
        kind: Kind::Text {
            hint: "http://127.0.0.1:8000/v1",
        },
        restart: false,
    },
    Item {
        key: "ai.model",
        page: Page::Helpers,
        group: "Assistant",
        label: "Model",
        help: "Model name; empty uses the first model the server lists.",
        kind: Kind::Text { hint: "" },
        restart: false,
    },
    // Window
    Item {
        key: "confirm_close",
        page: Page::Window,
        group: "Window",
        label: "Confirm close",
        help: "Ask before closing a window with running commands.",
        kind: Kind::Switch,
        restart: false,
    },
    Item {
        key: "dim_panes",
        page: Page::Window,
        group: "Window",
        label: "Dim the other panes",
        help: "Panes without the keyboard are a little darker.",
        kind: Kind::Switch,
        restart: false,
    },
    Item {
        key: "pane_titles",
        page: Page::Window,
        group: "Window",
        label: "Pane titles",
        help: "A line with folder and program above each pane, when there is more than one.",
        kind: Kind::Switch,
        restart: false,
    },
    Item {
        key: "tab_keeps_profile",
        page: Page::Profiles,
        group: "New tabs",
        label: "A new tab keeps the profile",
        help: "A new tab gets the colours, shell, text size and variables of the tab in front. Never its program.",
        kind: Kind::Switch,
        restart: false,
    },
    Item {
        key: "keep_shells",
        page: Page::Window,
        group: "Window",
        label: "Keep shells",
        help: "If the window dies, its shells run on for ten minutes and the next window shows them.",
        kind: Kind::Switch,
        restart: true,
    },
    Item {
        key: "update_check",
        page: Page::Window,
        group: "Window",
        label: "Look for updates",
        help: "Ask GitHub once a day for the newest version number. Nothing about you is sent.",
        kind: Kind::Switch,
        restart: false,
    },
    Item {
        key: "window.width",
        page: Page::Window,
        group: "Window",
        label: "Width",
        help: "Window width in pixels.",
        kind: Kind::Slider {
            min: 640.0,
            max: 3840.0,
            step: 20.0,
            unit: "",
            percent: false,
        },
        restart: true,
    },
    Item {
        key: "window.height",
        page: Page::Window,
        group: "Window",
        label: "Height",
        help: "Window height in pixels.",
        kind: Kind::Slider {
            min: 400.0,
            max: 2160.0,
            step: 20.0,
            unit: "",
            percent: false,
        },
        restart: true,
    },
    Item {
        key: "mac_text_keys",
        page: Page::Window,
        group: "Window",
        label: "Mac text keys",
        help: "Use macOS text keys on a Mac.",
        kind: Kind::Switch,
        restart: false,
    },
    Item {
        key: "ssh.command",
        page: Page::Window,
        group: "Window",
        label: "SSH command",
        help: "Command used to start an SSH connection.",
        kind: Kind::Text { hint: "ssh" },
        restart: false,
    },
    Item {
        key: "titlebar",
        page: Page::Window,
        group: "Window",
        label: "Title bar",
        help: "Sky title bar or the system one.",
        kind: Kind::Choice(TITLEBAR_CHOICES),
        restart: true,
    },
    Item {
        key: "top_row",
        page: Page::Window,
        group: "Window",
        label: "Row at the top",
        help: "Tabs and buttons: always, or only while there is more than one tab.",
        kind: Kind::Choice(TOP_ROW_CHOICES),
        restart: false,
    },
    Item {
        key: "quick_key",
        page: Page::Window,
        group: "Quick window",
        label: "Key for the quick window",
        help: "Shows and hides it from everywhere, while a Vaanam window runs. For example Ctrl+Alt+Space. Your desktop asks you first. Empty: off.",
        kind: Kind::Text { hint: "" },
        restart: false,
    },
    Item {
        key: "quick_hide",
        page: Page::Window,
        group: "Quick window",
        label: "Hide it when you go elsewhere",
        help: "The quick window hides when another window gets the keyboard.",
        kind: Kind::Switch,
        restart: false,
    },
    Item {
        key: "quick_size",
        page: Page::Window,
        group: "Quick window",
        label: "Size of the quick window",
        help: "Wide: the full width of the screen. For the next quick window.",
        kind: Kind::Choice(QUICK_SIZE_CHOICES),
        restart: false,
    },
    // Privacy
    Item {
        key: "shell_integration",
        page: Page::Privacy,
        group: "Privacy",
        label: "Shell integration",
        help: "Let Vaanam see command start and end for badges and alerts.",
        kind: Kind::Switch,
        restart: false,
    },
    Item {
        key: "day_stars",
        page: Page::Privacy,
        group: "Privacy",
        label: "Day stars",
        help: "Keep a star for each command you run today.",
        kind: Kind::Switch,
        restart: false,
    },
    Item {
        key: "session_log",
        page: Page::Privacy,
        group: "Privacy",
        label: "Session log",
        help: "Write the text of each new tab into a private file; secrets are hidden.",
        kind: Kind::Switch,
        restart: false,
    },
    Item {
        key: "session_log_days",
        page: Page::Privacy,
        group: "Privacy",
        label: "Keep logs",
        help: "Days until a session log is deleted.",
        kind: Kind::Slider {
            min: 1.0,
            max: 365.0,
            step: 1.0,
            unit: " days",
            percent: false,
        },
        restart: false,
    },
    Item {
        key: "paste_guard",
        page: Page::Privacy,
        group: "Privacy",
        label: "Paste guard",
        help: "Hold a dangerous paste until you confirm it.",
        kind: Kind::Switch,
        restart: false,
    },
    Item {
        key: "confirm_risky",
        page: Page::Privacy,
        group: "Privacy",
        label: "Confirm risky commands",
        help: "Ask before running a risky command.",
        kind: Kind::Switch,
        restart: false,
    },
    Item {
        key: "key_set",
        page: Page::Keys,
        group: "Ready set",
        label: "Style of the keys",
        help: "tmux: press the prefix key, then a letter. The other keys stay.",
        kind: Kind::Choice(KEY_SET_CHOICES),
        restart: false,
    },
    Item {
        key: "control",
        page: Page::Privacy,
        group: "Scripts",
        label: "Control from scripts",
        help: "What vaanam ctl may do. Look: list and wait. Write: tabs, and text on a prompt. Run: also press Enter.",
        kind: Kind::Choice(CONTROL_CHOICES),
        restart: false,
    },
    Item {
        key: "control_text",
        page: Page::Privacy,
        group: "Scripts",
        label: "Text for scripts",
        help: "The panes whose text vaanam ctl may read: only the one it runs in, or all.",
        kind: Kind::Choice(CONTROL_TEXT_CHOICES),
        restart: false,
    },
];

pub fn pages() -> &'static [(Page, &'static str, &'static str)] {
    &[
        (Page::Look, "Look", "L"),
        (Page::Text, "Text", "T"),
        (Page::Helpers, "Helpers", "H"),
        (Page::Keys, "Keys", "K"),
        (Page::Profiles, "Profiles", "F"),
        (Page::Window, "Window", "W"),
        (Page::Privacy, "Privacy", "P"),
    ]
}

pub fn items() -> &'static [Item] {
    ITEMS
}

fn default_root() -> &'static Value {
    static ROOT: OnceLock<Value> = OnceLock::new();
    ROOT.get_or_init(|| {
        let c = crate::config::Config::default();
        let dim = match c.dim {
            Some(v) => serde_json::json!(v),
            None => Value::Null,
        };
        let shell = match c.shell {
            Some(ref s) => serde_json::json!(s),
            None => Value::Null,
        };
        let sky_time = match c.sky_time {
            Some(v) => serde_json::json!(v),
            None => Value::Null,
        };
        let voice = serde_json::json!({
            "enabled": c.voice.enabled,
            "stt_url": c.voice.stt_url,
            "tts_url": c.voice.tts_url,
            "speak": c.voice.speak,
            "language": c.voice.language,
            "max_seconds": c.voice.max_seconds,
            "record_command": c.voice.record_command,
            "whisper_model": c.voice.whisper_model,
        });
        let mut m = Map::new();
        m.insert("theme".to_string(), serde_json::json!(c.theme));
        m.insert("font".to_string(), serde_json::json!(c.font));
        m.insert("font_scale".to_string(), serde_json::json!(c.font_scale));
        m.insert("fps".to_string(), serde_json::json!(c.fps));
        m.insert("idle_fps".to_string(), serde_json::json!(c.idle_fps));
        m.insert("calm_fps".to_string(), serde_json::json!(c.calm_fps));
        m.insert("calm_after".to_string(), serde_json::json!(c.calm_after));
        m.insert("still_after".to_string(), serde_json::json!(c.still_after));
        m.insert("render_scale".to_string(), serde_json::json!(c.render_scale));
        m.insert(
            "sky_max_pixels".to_string(),
            serde_json::json!(c.sky_max_pixels),
        );
        m.insert("dim".to_string(), dim);
        m.insert("opacity".to_string(), serde_json::json!(c.opacity));
        m.insert("reactive".to_string(), serde_json::json!(c.reactive));
        m.insert("hud".to_string(), serde_json::json!(c.hud));
        m.insert(
            "confirm_close".to_string(),
            serde_json::json!(c.confirm_close),
        );
        m.insert(
            "keep_shells".to_string(),
            serde_json::json!(c.keep_shells),
        );
        m.insert("update_check".to_string(), serde_json::json!(c.update_check));
        m.insert(
            "confirm_risky".to_string(),
            serde_json::json!(c.confirm_risky),
        );
        m.insert("scrollback".to_string(), serde_json::json!(c.scrollback));
        m.insert(
            "scrollback_command".to_string(),
            serde_json::json!(c.scrollback_command),
        );
        m.insert("session_log".to_string(), serde_json::json!(c.session_log));
        m.insert(
            "session_log_mb".to_string(),
            serde_json::json!(c.session_log_mb),
        );
        m.insert(
            "session_log_days".to_string(),
            serde_json::json!(c.session_log_days),
        );
        m.insert("shell".to_string(), shell);
        m.insert(
            "cursor_shape".to_string(),
            serde_json::json!(c.cursor_shape),
        );
        m.insert(
            "cursor_blink".to_string(),
            serde_json::json!(c.cursor_blink),
        );
        m.insert(
            "window".to_string(),
            serde_json::json!({ "width": c.width, "height": c.height }),
        );
        m.insert("sky_time".to_string(), sky_time);
        m.insert("focus".to_string(), serde_json::json!({}));
        m.insert(
            "ai".to_string(),
            serde_json::json!({
                "enabled": c.ai.enabled,
                "base_url": c.ai.base_url,
                "model": c.ai.model,
                "api_key": c.ai.api_key,
            }),
        );
        m.insert(
            "ssh".to_string(),
            serde_json::json!({ "command": c.ssh_command }),
        );
        m.insert(
            "restore_session".to_string(),
            serde_json::json!(c.restore_session),
        );
        m.insert(
            "restore_scrollback".to_string(),
            serde_json::json!(c.restore_scrollback),
        );
        m.insert(
            "shell_integration".to_string(),
            serde_json::json!(c.shell_integration),
        );
        m.insert(
            "mac_text_keys".to_string(),
            serde_json::json!(c.mac_text_keys),
        );
        m.insert(
            "restore_lines".to_string(),
            serde_json::json!(c.restore_lines),
        );
        m.insert("coach".to_string(), serde_json::json!(c.coach));
        m.insert("voice".to_string(), voice);
        m.insert("kolam_day".to_string(), serde_json::json!(c.kolam_day));
        m.insert("my_kolam".to_string(), serde_json::json!(c.my_kolam));
        m.insert("kolam_turn".to_string(), serde_json::json!(c.kolam_turn));
        m.insert(
            "sky_moments".to_string(),
            serde_json::json!(c.sky_moments),
        );
        m.insert("day_stars".to_string(), serde_json::json!(c.day_stars));
        m.insert("next_step".to_string(), serde_json::json!(c.next_step));
        m.insert("fix_it".to_string(), serde_json::json!(c.fix_it));
        m.insert("one_bar".to_string(), serde_json::json!(c.one_bar));
        m.insert("badges".to_string(), serde_json::json!(c.badges));
        m.insert(
            "paste_guard".to_string(),
            serde_json::json!(c.paste_guard),
        );
        m.insert("control".to_string(), serde_json::json!(c.control));
        m.insert("control_text".to_string(), serde_json::json!(c.control_text));
        m.insert("relay".to_string(), serde_json::json!(c.relay));
        m.insert(
            "program_clipboard".to_string(),
            serde_json::json!(c.program_clipboard),
        );
        m.insert(
            "program_notes".to_string(),
            serde_json::json!(c.program_notes),
        );
        m.insert(
            "program_keys".to_string(),
            serde_json::json!(c.program_keys),
        );
        m.insert(
            "program_pictures".to_string(),
            serde_json::json!(c.program_pictures),
        );
        m.insert(
            "program_titles".to_string(),
            serde_json::json!(c.program_titles),
        );
        m.insert("peek".to_string(), serde_json::json!(c.peek));
        m.insert("recap".to_string(), serde_json::json!(c.recap));
        m.insert("sky_stars".to_string(), serde_json::json!(c.sky_stars));
        m.insert("titlebar".to_string(), serde_json::json!(c.titlebar));
        m.insert("top_row".to_string(), serde_json::json!(c.top_row));
        m.insert("reduce_motion".to_string(), serde_json::json!(c.reduce_motion));
        m.insert("high_contrast".to_string(), serde_json::json!(c.high_contrast));
        m.insert("meteor_every".to_string(), serde_json::json!(c.meteor_every));
        m.insert("sticky".to_string(), serde_json::json!(c.sticky));
        m.insert("dim_panes".to_string(), serde_json::json!(c.dim_panes));
        m.insert(
            "tab_keeps_profile".to_string(),
            serde_json::json!(c.tab_keeps_profile),
        );
        m.insert("pane_titles".to_string(), serde_json::json!(c.pane_titles));
        m.insert("quick_key".to_string(), serde_json::json!(c.quick_key));
        m.insert("quick_hide".to_string(), serde_json::json!(c.quick_hide));
        m.insert("quick_size".to_string(), serde_json::json!(c.quick_size));
        m.insert("cursor_trail".to_string(), serde_json::json!(c.cursor_trail));
        m.insert("expected_time".to_string(), serde_json::json!(c.expected_time));
        m.insert("prompt".to_string(), serde_json::json!(c.prompt));
        m.insert("keys".to_string(), serde_json::json!({}));
        m.insert("key_set".to_string(), serde_json::json!(c.key_set));
        m.insert("key_prefix".to_string(), serde_json::json!(c.key_prefix));
        m.insert("colours".to_string(), serde_json::json!(c.text.colours));
        m.insert("colours_light".to_string(), serde_json::json!(c.text.colours_light));
        m.insert("text_ground".to_string(), serde_json::json!("auto"));
        m.insert("min_contrast".to_string(), serde_json::json!(c.text.min_contrast));
        m.insert("font_fallback".to_string(), serde_json::json!(c.text.fallback.join(", ")));
        m.insert("font_weight".to_string(), serde_json::json!("auto"));
        m.insert("line_height".to_string(), serde_json::json!(c.text.line_height));
        m.insert("cell_width".to_string(), serde_json::json!(c.text.cell_width));
        m.insert("bold_bright".to_string(), serde_json::json!(c.text.bold_bright));
        m.insert("text_blink".to_string(), serde_json::json!(c.text.text_blink));
        m.insert("cursor_colour".to_string(), serde_json::json!(c.text.cursor_colour));
        Value::Object(m)
    })
}

pub fn get<'a>(root: &'a Value, key: &str) -> Option<&'a Value> {
    let mut cur = root;
    for part in key.split('.') {
        let obj = cur.as_object()?;
        cur = obj.get(part)?;
    }
    Some(cur)
}

pub fn default_of(key: &str) -> Option<Value> {
    get(default_root(), key).cloned()
}

pub fn shown(root: &Value, key: &str) -> Value {
    let item = match items().iter().find(|i| i.key == key) {
        Some(i) => i,
        None => return default_of(key).unwrap_or(Value::Null),
    };
    let def = default_of(key).unwrap_or(Value::Null);
    let raw = get(root, key).cloned().unwrap_or_else(|| def.clone());
    match &item.kind {
        Kind::Switch => {
            if raw.is_boolean() {
                raw
            } else {
                def
            }
        }
        Kind::Slider { min, max, .. } => {
            if item.key == "scrollback" {
                let n = crate::scrollval::parse(&raw).unwrap_or(crate::scrollval::DEFAULT);
                return serde_json::json!(crate::scrollval::to_slider(n));
            }
            if item.key == "dim" && raw.is_null() {
                return Value::Null;
            }
            if let Some(n) = raw.as_f64() {
                let v = n.max(*min).min(*max);
                if def.is_i64() || def.is_u64() {
                    serde_json::json!(v.round() as i64)
                } else {
                    serde_json::json!(v)
                }
            } else {
                def
            }
        }
        Kind::Choice(choices) => {
            if let Some(s) = raw.as_str() {
                if choices.iter().any(|(v, _)| *v == s) {
                    raw
                } else {
                    def
                }
            } else {
                def
            }
        }
        Kind::Sky | Kind::Font | Kind::Text { .. } | Kind::Scheme => {
            if raw.is_string() {
                raw
            } else {
                def
            }
        }
    }
}

fn normalize_value(item: &Item, value: Value, def: &Value) -> Result<Value, String> {
    if item.key == "scrollback" {
        let n = crate::scrollval::parse(&value)
            .ok_or_else(|| "a number of lines, or unlimited".to_string())?;
        let n = if n == crate::scrollval::SLIDER_TOP {
            crate::scrollval::from_slider(n)
        } else {
            n
        };
        return Ok(serde_json::json!(n));
    }
    match &item.kind {
        Kind::Switch => {
            if value.is_boolean() {
                Ok(value)
            } else {
                Err("expected a boolean".to_string())
            }
        }
        Kind::Slider { min, max, .. } => {
            if item.key == "dim" && value.is_null() {
                return Ok(Value::Null);
            }
            if let Some(n) = value.as_f64() {
                let v = n.max(*min).min(*max);
                if def.is_i64() || def.is_u64() {
                    Ok(serde_json::json!(v.round() as i64))
                } else {
                    Ok(serde_json::json!(v))
                }
            } else {
                Err("expected a number".to_string())
            }
        }
        Kind::Choice(choices) => {
            if let Some(s) = value.as_str() {
                if choices.iter().any(|(v, _)| *v == s) {
                    Ok(value)
                } else {
                    Err("invalid choice".to_string())
                }
            } else {
                Err("expected a string".to_string())
            }
        }
        Kind::Sky | Kind::Font | Kind::Text { .. } | Kind::Scheme => {
            if value.is_string() {
                Ok(value)
            } else {
                Err("expected a string".to_string())
            }
        }
    }
}

fn set_key(root: &mut Value, key: &str, value: Value) {
    let parts: Vec<&str> = key.split('.').collect();
    let mut cur = root;
    for part in &parts[..parts.len() - 1] {
        if !cur.is_object() {
            *cur = serde_json::json!({});
        }
        let obj = cur.as_object_mut().unwrap();
        if !obj.contains_key(*part) || !obj[*part].is_object() {
            obj.insert((*part).to_string(), serde_json::json!({}));
        }
        cur = obj.get_mut(*part).unwrap();
    }
    if let Some(obj) = cur.as_object_mut() {
        obj.insert(parts[parts.len() - 1].to_string(), value);
    }
}

fn remove_rec(cur: &mut Value, parts: &[&str]) -> bool {
    if parts.is_empty() || !cur.is_object() {
        return false;
    }
    let obj = cur.as_object_mut().unwrap();
    if parts.len() == 1 {
        obj.remove(parts[0]);
        return obj.is_empty();
    }
    if let Some(child) = obj.get_mut(parts[0]) {
        if remove_rec(child, &parts[1..]) {
            obj.remove(parts[0]);
        }
    }
    obj.is_empty()
}

fn remove_key(root: &mut Value, key: &str) {
    let parts: Vec<&str> = key.split('.').collect();
    remove_rec(root, &parts);
}

pub fn set(root: &mut Value, key: &str, value: Value) -> Result<(), String> {
    if !root.is_object() {
        return Err("root is not an object".to_string());
    }
    let item = items()
        .iter()
        .find(|i| i.key == key)
        .ok_or_else(|| format!("unknown key: {}", key))?;
    let def = default_of(key).unwrap_or(Value::Null);
    let norm = normalize_value(item, value, &def)?;
    if norm == def {
        remove_key(root, key);
        return Ok(());
    }
    set_key(root, key, norm);
    Ok(())
}

pub fn value_text(item: &Item, v: f64) -> String {
    if item.key == "scrollback" {
        return crate::scrollval::slider_text(v as i64);
    }
    match &item.kind {
        Kind::Slider { unit, percent, .. } => {
            if *percent {
                format!("{:.0} %", v * 100.0)
            } else {
                let num = if v.fract() == 0.0 {
                    format!("{:.0}", v)
                } else {
                    let s = format!("{:.2}", v);
                    s.trim_end_matches('0').trim_end_matches('.').to_string()
                };
                format!("{}{}", num, unit)
            }
        }
        _ => {
            if v.fract() == 0.0 {
                format!("{:.0}", v)
            } else {
                let s = format!("{:.2}", v);
                s.trim_end_matches('0').trim_end_matches('.').to_string()
            }
        }
    }
}

pub fn search(query: &str) -> Vec<&'static Item> {
    let words: Vec<String> = query
        .split_whitespace()
        .map(|w| w.to_lowercase())
        .collect();
    if words.is_empty() {
        return items().iter().collect();
    }
    items()
        .iter()
        .filter(|item| {
            let hay = format!(
                "{} {} {} {}",
                item.label, item.help, item.group, item.key
            )
            .to_lowercase();
            words.iter().all(|w| hay.contains(w))
        })
        .collect()
}

pub fn write_key(dir: &std::path::Path, key: &str, value: Value) -> Result<(), String> {
    let path = dir.join("config.json");
    let mut root = if path.exists() {
        let text = std::fs::read_to_string(&path)
            .map_err(|e| format!("read {}: {}", path.display(), e))?;
        let v: Value = serde_json::from_str(&text)
            .map_err(|e| format!("invalid JSON in {}: {}", path.display(), e))?;
        if !v.is_object() {
            return Err(format!("{} is not a JSON object", path.display()));
        }
        v
    } else {
        Value::Object(Map::new())
    };
    set(&mut root, key, value)?;
    if let Err(e) = std::fs::create_dir_all(dir) {
        return Err(format!("create {}: {}", dir.display(), e));
    }
    let text = serde_json::to_string_pretty(&root)
        .map_err(|e| format!("serialize: {}", e))?;
    let text = format!("{}\n", text);
    crate::config::write_private(&path, &text)
        .map_err(|e| format!("write {}: {}", path.display(), e))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::path::PathBuf;
    use std::time::{SystemTime, UNIX_EPOCH};

    fn tmp_dir(tag: &str) -> PathBuf {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        let p = std::env::temp_dir().join(format!(
            "vaanam-settings-{}-{}-{}",
            tag,
            std::process::id(),
            nanos
        ));
        let _ = fs::create_dir_all(&p);
        p
    }

    #[test]
    fn every_item_key_has_a_default() {
        for item in items() {
            assert!(
                default_of(item.key).is_some(),
                "missing default for {}",
                item.key
            );
        }
    }

    #[test]
    fn unknown_key_default_is_none() {
        assert!(default_of("no.such.key").is_none());
    }

    #[test]
    fn get_nested() {
        let root = serde_json::json!({"a": {"b": 1}});
        assert_eq!(get(&root, "a.b"), Some(&serde_json::json!(1)));
        assert_eq!(get(&root, "a.c"), None);
        assert_eq!(get(&root, "x"), None);
    }

    #[test]
    fn shown_uses_default_when_missing() {
        let root = serde_json::json!({});
        assert_eq!(shown(&root, "fps"), serde_json::json!(30));
        assert_eq!(shown(&root, "theme"), serde_json::json!("kolam"));
        assert_eq!(shown(&root, "dim"), Value::Null);
    }

    #[test]
    fn shown_clamps_slider() {
        let root = serde_json::json!({"fps": 9999, "opacity": 0.1, "font_scale": 9.0});
        assert_eq!(shown(&root, "fps"), serde_json::json!(60));
        assert_eq!(shown(&root, "opacity"), serde_json::json!(0.5));
        assert_eq!(shown(&root, "font_scale"), serde_json::json!(3.0));
    }

    #[test]
    fn shown_wrong_type_falls_back() {
        let root = serde_json::json!({"fps": "fast", "hud": "yes", "cursor_shape": "nope"});
        assert_eq!(shown(&root, "fps"), serde_json::json!(30));
        assert_eq!(shown(&root, "hud"), serde_json::json!(true));
        assert_eq!(shown(&root, "cursor_shape"), serde_json::json!("ibeam"));
    }

    #[test]
    fn shown_dim_null_is_valid() {
        let root = serde_json::json!({"dim": null});
        assert_eq!(shown(&root, "dim"), Value::Null);
        let root = serde_json::json!({"dim": 0.5});
        assert_eq!(shown(&root, "dim"), serde_json::json!(0.5));
    }

    #[test]
    fn set_removes_default_value() {
        let mut root = serde_json::json!({"fps": 60, "theme": "ember"});
        set(&mut root, "fps", serde_json::json!(30)).unwrap();
        assert!(get(&root, "fps").is_none());
        assert_eq!(get(&root, "theme"), Some(&serde_json::json!("ember")));
    }

    #[test]
    fn set_removes_empty_parent() {
        let mut root = serde_json::json!({"window": {"width": 800, "height": 600}});
        set(&mut root, "window.width", serde_json::json!(1320)).unwrap();
        assert!(get(&root, "window.width").is_none());
        assert_eq!(get(&root, "window.height"), Some(&serde_json::json!(600)));
        set(&mut root, "window.height", serde_json::json!(820)).unwrap();
        assert!(get(&root, "window").is_none());
    }

    #[test]
    fn set_keeps_unknown_keys() {
        let mut root = serde_json::json!({"custom": {"a": 1}, "fps": 60});
        set(&mut root, "fps", serde_json::json!(45)).unwrap();
        assert_eq!(get(&root, "custom.a"), Some(&serde_json::json!(1)));
        assert_eq!(get(&root, "fps"), Some(&serde_json::json!(45)));
    }

    #[test]
    fn set_creates_nested_object() {
        let mut root = serde_json::json!({});
        set(&mut root, "ai.base_url", serde_json::json!("http://x")).unwrap();
        assert_eq!(get(&root, "ai.base_url"), Some(&serde_json::json!("http://x")));
    }

    #[test]
    fn set_rejects_unknown_key() {
        let mut root = serde_json::json!({});
        assert!(set(&mut root, "nope", serde_json::json!(1)).is_err());
    }

    #[test]
    fn set_rejects_wrong_type() {
        let mut root = serde_json::json!({});
        assert!(set(&mut root, "fps", serde_json::json!("fast")).is_err());
        assert!(set(&mut root, "hud", serde_json::json!(1)).is_err());
        assert!(set(&mut root, "cursor_shape", serde_json::json!("nope")).is_err());
    }

    #[test]
    fn set_rejects_non_object_root() {
        let mut root = serde_json::json!([]);
        assert!(set(&mut root, "fps", serde_json::json!(30)).is_err());
    }

    #[test]
    fn set_dim_null_removes() {
        let mut root = serde_json::json!({"dim": 0.5});
        set(&mut root, "dim", Value::Null).unwrap();
        assert!(get(&root, "dim").is_none());
    }

    #[test]
    fn value_text_formats() {
        let font_scale = items().iter().find(|i| i.key == "font_scale").unwrap();
        assert_eq!(value_text(font_scale, 1.15), "1.15 x");
        assert_eq!(value_text(font_scale, 1.0), "1 x");
        let opacity = items().iter().find(|i| i.key == "opacity").unwrap();
        assert_eq!(value_text(opacity, 0.45), "45 %");
        let still = items().iter().find(|i| i.key == "still_after").unwrap();
        assert_eq!(value_text(still, 180.0), "180 s");
        let scroll = items().iter().find(|i| i.key == "scrollback").unwrap();
        assert_eq!(value_text(scroll, 10000.0), "10000 lines");
    }

    #[test]
    fn search_finds_by_words() {
        let hits = search("sky stars");
        assert!(hits.iter().any(|i| i.key == "sky_stars"));
        let hits = search("assistant server");
        assert!(hits.iter().any(|i| i.key == "ai.base_url"));
        assert!(search("zzzz").is_empty());
        assert_eq!(search("").len(), items().len());
    }

    #[test]
    fn write_key_round_trip() {
        let d = tmp_dir("write");
        write_key(&d, "fps", serde_json::json!(45)).unwrap();
        let text = fs::read_to_string(d.join("config.json")).unwrap();
        let v: Value = serde_json::from_str(&text).unwrap();
        assert_eq!(v.get("fps").and_then(|x| x.as_i64()), Some(45));
        let _ = fs::remove_dir_all(&d);
    }

    #[test]
    fn write_key_invalid_json_is_not_overwritten() {
        let d = tmp_dir("badjson");
        let path = d.join("config.json");
        fs::write(&path, "{not json").unwrap();
        assert!(write_key(&d, "fps", serde_json::json!(45)).is_err());
        assert_eq!(fs::read_to_string(&path).unwrap(), "{not json");
        let _ = fs::remove_dir_all(&d);
    }

    #[test]
    fn write_key_keeps_other_keys() {
        let d = tmp_dir("keep");
        let path = d.join("config.json");
        fs::write(&path, r#"{"theme":"ember","fps":60}"#).unwrap();
        write_key(&d, "fps", serde_json::json!(45)).unwrap();
        let text = fs::read_to_string(&path).unwrap();
        let v: Value = serde_json::from_str(&text).unwrap();
        assert_eq!(v.get("theme").and_then(|x| x.as_str()), Some("ember"));
        assert_eq!(v.get("fps").and_then(|x| x.as_i64()), Some(45));
        let _ = fs::remove_dir_all(&d);
    }

    #[test]
    fn set_then_config_loads_value() {
        let d = tmp_dir("load");
        let mut root = serde_json::json!({});
        set(&mut root, "fps", serde_json::json!(45)).unwrap();
        set(&mut root, "theme", serde_json::json!("ember")).unwrap();
        set(&mut root, "window.width", serde_json::json!(1600)).unwrap();
        set(&mut root, "ai.base_url", serde_json::json!("http://x")).unwrap();
        set(&mut root, "ssh.command", serde_json::json!("ssh -p 2222")).unwrap();
        set(&mut root, "cursor_shape", serde_json::json!("block")).unwrap();
        set(&mut root, "font", serde_json::json!("Ubuntu Mono 14")).unwrap();
        set(&mut root, "dim", serde_json::json!(0.5)).unwrap();
        let text = serde_json::to_string_pretty(&root).unwrap();
        fs::write(d.join("config.json"), text).unwrap();
        let c = crate::config::load_from(&d);
        assert_eq!(c.fps, 45);
        assert_eq!(c.theme, "ember");
        assert_eq!(c.width, 1600);
        assert_eq!(c.ai.base_url, "http://x");
        assert_eq!(c.ssh_command, "ssh -p 2222");
        assert_eq!(c.cursor_shape, "block");
        assert_eq!(c.font, "Ubuntu Mono 14");
        assert_eq!(c.dim, Some(0.5));
        let _ = fs::remove_dir_all(&d);
    }

    #[test]
    fn set_switch_then_load() {
        let d = tmp_dir("switch");
        let mut root = serde_json::json!({});
        set(&mut root, "hud", serde_json::json!(false)).unwrap();
        set(&mut root, "sky_stars", serde_json::json!(false)).unwrap();
        let text = serde_json::to_string_pretty(&root).unwrap();
        fs::write(d.join("config.json"), text).unwrap();
        let c = crate::config::load_from(&d);
        assert!(!c.hud);
        assert!(!c.sky_stars);
        let _ = fs::remove_dir_all(&d);
    }

    #[test]
    fn set_slider_then_load() {
        let d = tmp_dir("slider");
        let mut root = serde_json::json!({});
        set(&mut root, "opacity", serde_json::json!(0.75)).unwrap();
        set(&mut root, "still_after", serde_json::json!(300.0)).unwrap();
        set(&mut root, "scrollback", serde_json::json!(5000)).unwrap();
        let text = serde_json::to_string_pretty(&root).unwrap();
        fs::write(d.join("config.json"), text).unwrap();
        let c = crate::config::load_from(&d);
        assert!((c.opacity - 0.75).abs() < 1e-6);
        assert!((c.still_after - 300.0).abs() < 1e-6);
        assert_eq!(c.scrollback, 5000);
        let _ = fs::remove_dir_all(&d);
    }

    #[test]
    fn set_choice_then_load() {
        let d = tmp_dir("choice");
        let mut root = serde_json::json!({});
        set(&mut root, "cursor_shape", serde_json::json!("underline")).unwrap();
        let text = serde_json::to_string_pretty(&root).unwrap();
        fs::write(d.join("config.json"), text).unwrap();
        let c = crate::config::load_from(&d);
        assert_eq!(c.cursor_shape, "underline");
        let _ = fs::remove_dir_all(&d);
    }

    #[test]
    fn set_text_then_load() {
        let d = tmp_dir("text");
        let mut root = serde_json::json!({});
        set(&mut root, "ai.model", serde_json::json!("my-model")).unwrap();
        let text = serde_json::to_string_pretty(&root).unwrap();
        fs::write(d.join("config.json"), text).unwrap();
        let c = crate::config::load_from(&d);
        assert_eq!(c.ai.model, "my-model");
        let _ = fs::remove_dir_all(&d);
    }

    #[test]
    fn set_sky_then_load() {
        let d = tmp_dir("sky");
        let mut root = serde_json::json!({});
        set(&mut root, "theme", serde_json::json!("nebula")).unwrap();
        let text = serde_json::to_string_pretty(&root).unwrap();
        fs::write(d.join("config.json"), text).unwrap();
        let c = crate::config::load_from(&d);
        assert_eq!(c.theme, "nebula");
        let _ = fs::remove_dir_all(&d);
    }

    #[test]
    fn set_font_then_load() {
        let d = tmp_dir("font");
        let mut root = serde_json::json!({});
        set(&mut root, "font", serde_json::json!("Ubuntu Mono 16")).unwrap();
        let text = serde_json::to_string_pretty(&root).unwrap();
        fs::write(d.join("config.json"), text).unwrap();
        let c = crate::config::load_from(&d);
        assert_eq!(c.font, "Ubuntu Mono 16");
        let _ = fs::remove_dir_all(&d);
    }

    #[test]
    fn set_nested_window_then_load() {
        let d = tmp_dir("window");
        let mut root = serde_json::json!({});
        set(&mut root, "window.width", serde_json::json!(1600)).unwrap();
        set(&mut root, "window.height", serde_json::json!(900)).unwrap();
        let text = serde_json::to_string_pretty(&root).unwrap();
        fs::write(d.join("config.json"), text).unwrap();
        let c = crate::config::load_from(&d);
        assert_eq!(c.width, 1600);
        assert_eq!(c.height, 900);
        let _ = fs::remove_dir_all(&d);
    }

    #[test]
    fn set_nested_ssh_then_load() {
        let d = tmp_dir("ssh");
        let mut root = serde_json::json!({});
        set(&mut root, "ssh.command", serde_json::json!("ssh -p 2222")).unwrap();
        let text = serde_json::to_string_pretty(&root).unwrap();
        fs::write(d.join("config.json"), text).unwrap();
        let c = crate::config::load_from(&d);
        assert_eq!(c.ssh_command, "ssh -p 2222");
        let _ = fs::remove_dir_all(&d);
    }

    #[test]
    fn set_nested_ai_then_load() {
        let d = tmp_dir("ai");
        let mut root = serde_json::json!({});
        set(&mut root, "ai.enabled", serde_json::json!(false)).unwrap();
        set(&mut root, "ai.base_url", serde_json::json!("http://x")).unwrap();
        set(&mut root, "ai.model", serde_json::json!("m")).unwrap();
        let text = serde_json::to_string_pretty(&root).unwrap();
        fs::write(d.join("config.json"), text).unwrap();
        let c = crate::config::load_from(&d);
        assert!(!c.ai.enabled);
        assert_eq!(c.ai.base_url, "http://x");
        assert_eq!(c.ai.model, "m");
        let _ = fs::remove_dir_all(&d);
    }

    #[test]
    fn set_removes_nested_default() {
        let mut root = serde_json::json!({"ai": {"enabled": false, "base_url": "http://x"}});
        set(&mut root, "ai.enabled", serde_json::json!(true)).unwrap();
        assert!(get(&root, "ai.enabled").is_none());
        assert_eq!(get(&root, "ai.base_url"), Some(&serde_json::json!("http://x")));
    }

    #[test]
    fn set_removes_nested_empty_parent() {
        let mut root = serde_json::json!({"ai": {"base_url": "http://x"}});
        set(&mut root, "ai.base_url", serde_json::json!("")).unwrap();
        assert!(get(&root, "ai").is_none());
    }

    #[test]
    fn set_removes_window_empty_parent() {
        let mut root = serde_json::json!({"window": {"width": 800}});
        set(&mut root, "window.width", serde_json::json!(1320)).unwrap();
        assert!(get(&root, "window").is_none());
    }

    #[test]
    fn set_keeps_other_nested_keys() {
        let mut root = serde_json::json!({"ai": {"enabled": false, "base_url": "http://x"}});
        set(&mut root, "ai.base_url", serde_json::json!("http://y")).unwrap();
        assert_eq!(get(&root, "ai.enabled"), Some(&serde_json::json!(false)));
        assert_eq!(get(&root, "ai.base_url"), Some(&serde_json::json!("http://y")));
    }

    #[test]
    fn set_slider_clamps() {
        let mut root = serde_json::json!({});
        set(&mut root, "fps", serde_json::json!(9999)).unwrap();
        assert_eq!(get(&root, "fps"), Some(&serde_json::json!(60)));
        set(&mut root, "opacity", serde_json::json!(0.1)).unwrap();
        assert_eq!(get(&root, "opacity"), Some(&serde_json::json!(0.5)));
    }

    #[test]
    fn set_integer_slider_rounds() {
        let mut root = serde_json::json!({});
        set(&mut root, "fps", serde_json::json!(44.6)).unwrap();
        assert_eq!(get(&root, "fps"), Some(&serde_json::json!(45)));
    }

    #[test]
    fn set_dim_number_then_load() {
        let d = tmp_dir("dim");
        let mut root = serde_json::json!({});
        set(&mut root, "dim", serde_json::json!(0.25)).unwrap();
        let text = serde_json::to_string_pretty(&root).unwrap();
        fs::write(d.join("config.json"), text).unwrap();
        let c = crate::config::load_from(&d);
        assert_eq!(c.dim, Some(0.25));
        let _ = fs::remove_dir_all(&d);
    }

    #[test]
    fn set_dim_null_removes_and_loads_none() {
        let d = tmp_dir("dimnull");
        let mut root = serde_json::json!({"dim": 0.25});
        set(&mut root, "dim", Value::Null).unwrap();
        let text = serde_json::to_string_pretty(&root).unwrap();
        fs::write(d.join("config.json"), text).unwrap();
        let c = crate::config::load_from(&d);
        assert!(c.dim.is_none());
        let _ = fs::remove_dir_all(&d);
    }

    #[test]
    fn write_key_creates_dir() {
        let d = tmp_dir("createdir");
        let sub = d.join("sub");
        write_key(&sub, "fps", serde_json::json!(45)).unwrap();
        assert!(sub.join("config.json").exists());
        let _ = fs::remove_dir_all(&d);
    }

    #[test]
    fn write_key_missing_file_starts_empty() {
        let d = tmp_dir("missing");
        write_key(&d, "theme", serde_json::json!("ember")).unwrap();
        let text = fs::read_to_string(d.join("config.json")).unwrap();
        let v: Value = serde_json::from_str(&text).unwrap();
        assert_eq!(v.get("theme").and_then(|x| x.as_str()), Some("ember"));
        let _ = fs::remove_dir_all(&d);
    }

    #[test]
    fn pages_have_titles_and_signs() {
        let p = pages();
        // Seven pages now: Profiles was added after Keys.
        assert_eq!(p.len(), 7);
        for (_, title, sign) in p {
            assert!(!title.is_empty());
            assert_eq!(sign.chars().count(), 1);
        }
    }

    #[test]
    fn items_have_unique_keys() {
        let mut seen = std::collections::HashSet::new();
        for item in items() {
            assert!(seen.insert(item.key), "duplicate key {}", item.key);
        }
    }

    #[test]
    fn items_never_list_api_key() {
        assert!(!items().iter().any(|i| i.key == "ai.api_key"));
    }

    #[test]
    fn ai_base_url_help_mentions_local_json() {
        let item = items().iter().find(|i| i.key == "ai.base_url").unwrap();
        assert!(item.help.to_lowercase().contains("local.json"));
    }

    #[test]
    fn restart_flags_for_window_size() {
        let w = items().iter().find(|i| i.key == "window.width").unwrap();
        let h = items().iter().find(|i| i.key == "window.height").unwrap();
        assert!(w.restart);
        assert!(h.restart);
    }

    #[test]
    fn opacity_is_live() {
        let item = items().iter().find(|i| i.key == "opacity").unwrap();
        assert!(!item.restart);
    }

    #[test]
    fn scrollback_shown_and_set() {
        let root = serde_json::json!({"scrollback": -1});
        assert_eq!(shown(&root, "scrollback"), serde_json::json!(201000));
        let root = serde_json::json!({"scrollback": "unlimited"});
        assert_eq!(shown(&root, "scrollback"), serde_json::json!(201000));
        // 201000 is a plain line count written by hand, not the slider top: shown gives 200000.
        let root = serde_json::json!({"scrollback": 201000});
        assert_eq!(shown(&root, "scrollback"), serde_json::json!(200000));
        let root = serde_json::json!({"scrollback": 5000000});
        assert_eq!(shown(&root, "scrollback"), serde_json::json!(200000));
        let root = serde_json::json!({"scrollback": "x"});
        assert_eq!(shown(&root, "scrollback"), serde_json::json!(10000));

        let mut root = serde_json::json!({});
        set(&mut root, "scrollback", serde_json::json!(201000)).unwrap();
        assert_eq!(get(&root, "scrollback"), Some(&serde_json::json!(-1)));
        let mut root = serde_json::json!({});
        set(&mut root, "scrollback", serde_json::json!("unlimited")).unwrap();
        assert_eq!(get(&root, "scrollback"), Some(&serde_json::json!(-1)));
        let mut root = serde_json::json!({});
        set(&mut root, "scrollback", serde_json::json!(5000000)).unwrap();
        assert_eq!(get(&root, "scrollback"), Some(&serde_json::json!(5000000)));
        let mut root = serde_json::json!({});
        set(&mut root, "scrollback", serde_json::json!(-1)).unwrap();
        assert_eq!(get(&root, "scrollback"), Some(&serde_json::json!(-1)));
        let mut root = serde_json::json!({});
        set(&mut root, "scrollback", serde_json::json!(10000)).unwrap();
        assert!(get(&root, "scrollback").is_none());
        let mut root = serde_json::json!({});
        assert!(set(&mut root, "scrollback", serde_json::json!("x")).is_err());
    }

    #[test]
    fn scrollback_value_text_no_limit() {
        let scroll = items().iter().find(|i| i.key == "scrollback").unwrap();
        assert_eq!(value_text(scroll, 201000.0), "no limit");
        assert_eq!(value_text(scroll, 10000.0), "10000 lines");
    }

    #[test]
    fn meteor_items_exist_and_are_live() {
        let every = items().iter().find(|i| i.key == "meteor_every").unwrap();
        assert!(!every.restart);
        assert_eq!(every.page, Page::Look);
        assert_eq!(every.group, "Sky");
        assert!(!items().iter().any(|i| i.key.contains("shake")), "nothing moves the window");
    }
}
