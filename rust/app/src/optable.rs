#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Arg {
    None,
    Text(&'static str),
    Number(&'static str),
    Whole(&'static str),
    Dir,
    File,
    Theme,
    Words(&'static [&'static str]),
    OptWords(&'static [&'static str]),
    Command,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Group {
    Window,
    Tools,
    Tests,
}

pub struct Opt {
    pub long: &'static str,
    pub short: &'static str,
    pub alias: &'static str,
    pub arg: Arg,
    pub help: &'static str,
    pub group: Group,
    pub joined: bool,
}

pub struct Sub {
    pub name: &'static str,
    pub args: &'static str,
    pub words: Words,
    pub opts: &'static [Opt],
    pub level: &'static str,
    pub help: &'static str,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Words {
    Zero,
    OneRequired(Arg),
    OneOrMore,
    ZeroOrMore,
}

static OPTS: &[Opt] = &[
    Opt {
        long: "--theme",
        short: "",
        alias: "",
        arg: Arg::Theme,
        help: "start with this sky",
        group: Group::Window,
        joined: false,
    },
    Opt {
        long: "--cwd",
        short: "",
        alias: "",
        arg: Arg::Dir,
        help: "the folder of the first shell",
        group: Group::Window,
        joined: false,
    },
    Opt {
        long: "--working-directory",
        short: "-D",
        alias: "",
        arg: Arg::Dir,
        help: "the folder of the first shell",
        group: Group::Window,
        joined: true,
    },
    Opt {
        long: "--title",
        short: "-T",
        alias: "",
        arg: Arg::Text("TEXT"),
        help: "the title of the window",
        group: Group::Window,
        joined: true,
    },
    Opt {
        long: "--app-id",
        short: "",
        alias: "--class",
        arg: Arg::Text("ID"),
        help: "the name that window rules see",
        group: Group::Window,
        joined: true,
    },
    Opt {
        long: "",
        short: "-e",
        alias: "",
        arg: Arg::Command,
        help: "run this program instead of the shell (also without -e)",
        group: Group::Window,
        joined: false,
    },
    Opt {
        long: "--exec",
        short: "",
        alias: "",
        arg: Arg::Text("CMD"),
        help: "a shell command line instead of the shell",
        group: Group::Window,
        joined: false,
    },
    Opt {
        long: "--profile",
        short: "",
        alias: "",
        arg: Arg::Text("NAME"),
        help: "start with this profile of config.json",
        group: Group::Window,
        joined: true,
    },
    Opt {
        long: "--workspace",
        short: "",
        alias: "",
        arg: Arg::Text("NAME"),
        help: "open the windows, tabs and panes of a saved workspace",
        group: Group::Window,
        joined: true,
    },
    Opt {
        long: "--quick",
        short: "",
        alias: "",
        arg: Arg::None,
        help: "show the quick window; the next call hides it",
        group: Group::Window,
        joined: false,
    },
    Opt {
        long: "--no-sky",
        short: "",
        alias: "",
        arg: Arg::None,
        help: "a plain background",
        group: Group::Window,
        joined: false,
    },
    Opt {
        long: "--no-hud",
        short: "",
        alias: "",
        arg: Arg::None,
        help: "start without the side panel",
        group: Group::Window,
        joined: false,
    },
    Opt {
        long: "--import-terminals",
        short: "",
        alias: "",
        arg: Arg::None,
        help: "take over font, colors and cursor settings from your other terminals",
        group: Group::Tools,
        joined: false,
    },
    Opt {
        long: "--force",
        short: "",
        alias: "",
        arg: Arg::None,
        help: "with --import-terminals: also over your own settings",
        group: Group::Tools,
        joined: false,
    },
    Opt {
        long: "--keys",
        short: "",
        alias: "",
        arg: Arg::None,
        help: "print all keys and what is wrong in your own ones",
        group: Group::Tools,
        joined: false,
    },
    Opt {
        long: "--profiles",
        short: "",
        alias: "",
        arg: Arg::None,
        help: "list the profiles of config.json",
        group: Group::Tools,
        joined: false,
    },
    Opt {
        long: "--colours",
        short: "",
        alias: "",
        arg: Arg::None,
        help: "list the colour schemes with contrast and source",
        group: Group::Tools,
        joined: false,
    },
    Opt {
        long: "--import-colours",
        short: "",
        alias: "",
        arg: Arg::File,
        help: "take over colour schemes; all words after it are files",
        group: Group::Tools,
        joined: false,
    },
    Opt {
        long: "--discover",
        short: "",
        alias: "",
        arg: Arg::None,
        help: "show the settings of other terminals that Vaanam finds",
        group: Group::Tools,
        joined: false,
    },
    Opt {
        long: "--nl",
        short: "",
        alias: "",
        arg: Arg::Text("TEXT"),
        help: "print the command for a request in plain English; runs nothing",
        group: Group::Tools,
        joined: false,
    },
    Opt {
        long: "--decide",
        short: "",
        alias: "",
        arg: Arg::Text("JSON"),
        help: "answer a decision request in JSON (- reads stdin)",
        group: Group::Tools,
        joined: false,
    },
    Opt {
        long: "--decide-run",
        short: "",
        alias: "",
        arg: Arg::Text("LINE"),
        help: "say if a command line needs a confirmation; runs nothing",
        group: Group::Tools,
        joined: false,
    },
    Opt {
        long: "--fix",
        short: "",
        alias: "",
        arg: Arg::Text("LINE"),
        help: "print the repaired command for a line that failed (its output on stdin); runs nothing",
        group: Group::Tools,
        joined: false,
    },
    Opt {
        long: "--exit",
        short: "",
        alias: "",
        arg: Arg::Text("N"),
        help: "with --fix: the exit status of that command, 1 when absent",
        group: Group::Tools,
        joined: false,
    },
    Opt {
        long: "--omarchy",
        short: "",
        alias: "",
        arg: Arg::Words(&["on", "off", "status"]),
        help: "make Vaanam the terminal of Omarchy, undo that, or show the state",
        group: Group::Tools,
        joined: false,
    },
    Opt {
        long: "--update",
        short: "",
        alias: "",
        arg: Arg::OptWords(&["check"]),
        help: "install the newest version, or only look for it (check)",
        group: Group::Tools,
        joined: false,
    },
    Opt {
        long: "--completions",
        short: "",
        alias: "",
        arg: Arg::Words(&["bash", "zsh", "fish"]),
        help: "print the completion script for a shell",
        group: Group::Tools,
        joined: false,
    },
    Opt {
        long: "--man",
        short: "",
        alias: "",
        arg: Arg::None,
        help: "print the manual page",
        group: Group::Tools,
        joined: false,
    },
    Opt {
        long: "--version",
        short: "",
        alias: "",
        arg: Arg::None,
        help: "print the version",
        group: Group::Tools,
        joined: false,
    },
    Opt {
        long: "--help",
        short: "-h",
        alias: "",
        arg: Arg::None,
        help: "print this help",
        group: Group::Tools,
        joined: false,
    },
    Opt {
        long: "--seconds",
        short: "",
        alias: "",
        arg: Arg::Number("N"),
        help: "end after N seconds and print the frame rate",
        group: Group::Tests,
        joined: false,
    },
    Opt {
        long: "--shot",
        short: "",
        alias: "",
        arg: Arg::File,
        help: "save a screenshot to FILE",
        group: Group::Tests,
        joined: false,
    },
    Opt {
        long: "--shot-at",
        short: "",
        alias: "",
        arg: Arg::Number("S"),
        help: "take the screenshot after S seconds",
        group: Group::Tests,
        joined: false,
    },
    Opt {
        long: "--self-test",
        short: "",
        alias: "",
        arg: Arg::None,
        help: "compile all skies, check the tables, end",
        group: Group::Tests,
        joined: false,
    },
    Opt {
        long: "--take",
        short: "",
        alias: "",
        arg: Arg::Text("WINDOW:TAB"),
        help: "take over a tab of another window (Vaanam starts this itself)",
        group: Group::Tests,
        joined: true,
    },
    Opt {
        long: "--script",
        short: "",
        alias: "",
        arg: Arg::Text("STEPS"),
        help: "run the scripted steps",
        group: Group::Tests,
        joined: false,
    },
];

macro_rules! opt_window {
    () => {
        Opt {
            long: "--window",
            short: "",
            alias: "",
            arg: Arg::Whole("PID"),
            help: "the window, by its process number (see ls)",
            group: Group::Tools,
            joined: false,
        }
    };
}

macro_rules! opt_json {
    () => {
        Opt {
            long: "--json",
            short: "",
            alias: "",
            arg: Arg::None,
            help: "print the answer as JSON",
            group: Group::Tools,
            joined: false,
        }
    };
}

macro_rules! opt_help {
    () => {
        Opt {
            long: "--help",
            short: "-h",
            alias: "",
            arg: Arg::None,
            help: "print this help",
            group: Group::Tools,
            joined: false,
        }
    };
}

macro_rules! opt_pane {
    () => {
        Opt {
            long: "--pane",
            short: "",
            alias: "",
            arg: Arg::Whole("ID"),
            help: "the pane, by its number (see ls); without it: the own pane, else the active one",
            group: Group::Tools,
            joined: false,
        }
    };
}

macro_rules! opt_tab {
    () => {
        Opt {
            long: "--tab",
            short: "",
            alias: "",
            arg: Arg::Whole("ID"),
            help: "the tab, by its number (see ls)",
            group: Group::Tools,
            joined: false,
        }
    };
}

static SUB_LS_OPTS: &[Opt] = &[opt_window!(), opt_json!(), opt_help!()];

static SUB_TEXT_OPTS: &[Opt] = &[
    opt_window!(),
    opt_json!(),
    opt_help!(),
    opt_pane!(),
    Opt {
        long: "--last",
        short: "",
        alias: "",
        arg: Arg::None,
        help: "only the output of the last command",
        group: Group::Tools,
        joined: false,
    },
    Opt {
        long: "--lines",
        short: "",
        alias: "",
        arg: Arg::Whole("N"),
        help: "the number of lines",
        group: Group::Tools,
        joined: false,
    },
];

static SUB_WAIT_OPTS: &[Opt] = &[
    opt_window!(),
    opt_json!(),
    opt_help!(),
    opt_pane!(),
    Opt {
        long: "--next",
        short: "",
        alias: "",
        arg: Arg::None,
        help: "wait for the next command, not the running one",
        group: Group::Tools,
        joined: false,
    },
    Opt {
        long: "--timeout",
        short: "",
        alias: "",
        arg: Arg::Number("S"),
        help: "give up after S seconds",
        group: Group::Tools,
        joined: false,
    },
];

static SUB_NEW_TAB_OPTS: &[Opt] = &[
    opt_window!(),
    opt_json!(),
    opt_help!(),
    Opt {
        long: "--cwd",
        short: "",
        alias: "",
        arg: Arg::Dir,
        help: "the folder of the new tab",
        group: Group::Tools,
        joined: false,
    },
    Opt {
        long: "--title",
        short: "",
        alias: "",
        arg: Arg::Text("TEXT"),
        help: "the title of the new tab",
        group: Group::Tools,
        joined: false,
    },
];

static SUB_SPLIT_OPTS: &[Opt] = &[
    opt_window!(),
    opt_json!(),
    opt_help!(),
    opt_pane!(),
    Opt {
        long: "--down",
        short: "",
        alias: "",
        arg: Arg::None,
        help: "below, not to the right",
        group: Group::Tools,
        joined: false,
    },
    Opt {
        long: "--cwd",
        short: "",
        alias: "",
        arg: Arg::Dir,
        help: "the folder of the new pane",
        group: Group::Tools,
        joined: false,
    },
];

static SUB_FOCUS_OPTS: &[Opt] = &[
    opt_window!(),
    opt_json!(),
    opt_help!(),
    opt_pane!(),
    opt_tab!(),
];

static SUB_TITLE_OPTS: &[Opt] = &[opt_window!(), opt_json!(), opt_help!(), opt_tab!()];

static SUB_THEME_OPTS: &[Opt] = &[opt_window!(), opt_json!(), opt_help!()];

static SUB_PUT_OPTS: &[Opt] = &[opt_window!(), opt_json!(), opt_help!(), opt_pane!()];

static SUB_RUN_OPTS: &[Opt] = &[
    opt_window!(),
    opt_json!(),
    opt_help!(),
    opt_pane!(),
    Opt {
        long: "--wait",
        short: "",
        alias: "",
        arg: Arg::None,
        help: "wait until the command has ended; the exit status is 0 only when it ended with 0",
        group: Group::Tools,
        joined: false,
    },
    Opt {
        long: "--timeout",
        short: "",
        alias: "",
        arg: Arg::Number("S"),
        help: "give up after S seconds",
        group: Group::Tools,
        joined: false,
    },
];

static SUB_NOTICE_OPTS: &[Opt] = &[opt_window!(), opt_json!(), opt_help!()];

static SUB_OPEN_OPTS: &[Opt] = &[opt_window!(), opt_json!(), opt_help!()];

static SUBS: &[Sub] = &[
    Sub {
        name: "ls",
        args: "",
        words: Words::Zero,
        opts: SUB_LS_OPTS,
        level: "look",
        help: "list windows, tabs and panes as JSON",
    },
    Sub {
        name: "text",
        args: "--pane ID --last --lines N",
        words: Words::Zero,
        opts: SUB_TEXT_OPTS,
        level: "look",
        help: "print the text of a pane",
    },
    Sub {
        name: "wait",
        args: "--pane ID --next --timeout S",
        words: Words::Zero,
        opts: SUB_WAIT_OPTS,
        level: "look",
        help: "wait until the running command ends; exit 0 only when that command ended with 0",
    },
    Sub {
        name: "new-tab",
        args: "--cwd DIR --title TEXT [COMMAND...]",
        words: Words::ZeroOrMore,
        opts: SUB_NEW_TAB_OPTS,
        level: "write",
        help: "open a new tab; with words, run that command line in it (needs run)",
    },
    Sub {
        name: "split",
        args: "--pane ID --down --cwd DIR [COMMAND...]",
        words: Words::ZeroOrMore,
        opts: SUB_SPLIT_OPTS,
        level: "write",
        help: "split the pane; with words, run that command line in it (needs run)",
    },
    Sub {
        name: "focus",
        args: "--pane ID --tab ID",
        words: Words::Zero,
        opts: SUB_FOCUS_OPTS,
        level: "write",
        help: "focus a pane or tab",
    },
    Sub {
        name: "title",
        args: "--tab ID [NAME...]",
        words: Words::ZeroOrMore,
        opts: SUB_TITLE_OPTS,
        level: "write",
        help: "set the tab title; without words the automatic name comes back",
    },
    Sub {
        name: "theme",
        args: "THEME",
        words: Words::OneRequired(Arg::Theme),
        opts: SUB_THEME_OPTS,
        level: "write",
        help: "set the theme",
    },
    Sub {
        name: "put",
        args: "--pane ID TEXT...",
        words: Words::OneOrMore,
        opts: SUB_PUT_OPTS,
        level: "write",
        help: "put text on the prompt; the user presses Enter",
    },
    Sub {
        name: "run",
        args: "--pane ID --wait --timeout S COMMAND...",
        words: Words::OneOrMore,
        opts: SUB_RUN_OPTS,
        level: "run",
        help: "type a command line and press Enter",
    },
    Sub {
        name: "notice",
        args: "TEXT...",
        words: Words::OneOrMore,
        opts: SUB_NOTICE_OPTS,
        level: "write",
        help: "show a short note in the window",
    },
    Sub {
        name: "open",
        args: "FILE",
        words: Words::OneRequired(Arg::File),
        opts: SUB_OPEN_OPTS,
        level: "write",
        help: "open the tabs of a layout file or of a saved workspace",
    },
];

pub fn opts() -> &'static [Opt] {
    OPTS
}

pub fn subs() -> &'static [Sub] {
    SUBS
}

fn arg_text(arg: Arg) -> String {
    match arg {
        Arg::None => String::new(),
        Arg::Text(name) => name.to_string(),
        Arg::Number(name) => name.to_string(),
        Arg::Whole(name) => name.to_string(),
        Arg::Dir => "DIR".to_string(),
        Arg::File => "FILE".to_string(),
        Arg::Theme => "NAME".to_string(),
        Arg::Words(words) => words.join("|"),
        Arg::OptWords(words) => format!("[{}]", words.join("|")),
        Arg::Command => "PROGRAM ARGS...".to_string(),
    }
}

fn opt_names(opt: &Opt) -> String {
    let mut parts: Vec<String> = Vec::new();
    if !opt.short.is_empty() {
        parts.push(opt.short.to_string());
    }
    if !opt.long.is_empty() {
        parts.push(opt.long.to_string());
    }
    if !opt.alias.is_empty() {
        parts.push(opt.alias.to_string());
    }
    let mut out = parts.join(", ");
    let a = arg_text(opt.arg);
    if !a.is_empty() {
        out.push(' ');
        out.push_str(&a);
    }
    out
}

const HELP_COL: usize = 34;

fn wrap_line(out: &mut String, left: &str, help: &str, width: usize) {
    let left_len = left.chars().count();
    let indent = " ".repeat(HELP_COL);
    if left_len < HELP_COL {
        out.push_str(left);
        for _ in left_len..HELP_COL {
            out.push(' ');
        }
        if help.is_empty() {
            out.push('\n');
            return;
        }
        let mut line = String::new();
        for word in help.split_whitespace() {
            let wlen = word.chars().count();
            let cur = line.chars().count();
            if cur == 0 {
                line.push_str(word);
            } else if HELP_COL + cur + 1 + wlen <= width {
                line.push(' ');
                line.push_str(word);
            } else {
                out.push_str(&line);
                out.push('\n');
                out.push_str(&indent);
                line.clear();
                line.push_str(word);
            }
        }
        if !line.is_empty() {
            out.push_str(&line);
        }
        out.push('\n');
    } else {
        out.push_str(left);
        out.push('\n');
        if help.is_empty() {
            return;
        }
        let mut line = String::new();
        for word in help.split_whitespace() {
            let wlen = word.chars().count();
            let cur = line.chars().count();
            if cur == 0 {
                line.push_str(word);
            } else if HELP_COL + cur + 1 + wlen <= width {
                line.push(' ');
                line.push_str(word);
            } else {
                out.push_str(&indent);
                out.push_str(&line);
                out.push('\n');
                line.clear();
                line.push_str(word);
            }
        }
        if !line.is_empty() {
            out.push_str(&indent);
            out.push_str(&line);
            out.push('\n');
        }
    }
}

fn is_common_opt(opt: &Opt) -> bool {
    opt.long == "--window" || opt.long == "--json" || opt.long == "--help"
}

pub fn help() -> String {
    let mut out = String::new();
    out.push_str("vaanam [OPTIONS] [PROGRAM ARGS...]\n");
    for opt in opts() {
        if opt.group == Group::Window || opt.group == Group::Tools {
            let left = format!("  {}", opt_names(opt));
            wrap_line(&mut out, &left, opt.help, 110);
        }
    }
    out.push_str("\nvaanam ctl COMMAND      control an open window from a script: vaanam ctl --help\n");
    out.push_str("vaanam ssh [SSH OPTIONS] HOST   your own ssh, with the shell marks on the far side (bash, fish)\n");
    out.push_str("\nfor tests:\n");
    for opt in opts() {
        if opt.group == Group::Tests {
            let left = format!("  {}", opt_names(opt));
            wrap_line(&mut out, &left, opt.help, 110);
        }
    }
    out
}

pub fn ctl_help() -> String {
    let mut out = String::new();
    out.push_str("vaanam ctl COMMAND [OPTIONS]\n");
    for sub in subs() {
        let mut head = format!("  {}", sub.name);
        if !sub.args.is_empty() {
            head.push(' ');
            head.push_str(sub.args);
        }
        head.push_str(" (");
        head.push_str(sub.level);
        head.push(')');
        wrap_line(&mut out, &head, sub.help, 110);
        for opt in sub.opts {
            if is_common_opt(opt) {
                continue;
            }
            let left = format!("      {}", opt_names(opt));
            wrap_line(&mut out, &left, opt.help, 110);
        }
    }
    out.push_str("\nevery command also takes:\n");
    for opt in subs().first().map(|s| s.opts).unwrap_or(&[]) {
        if is_common_opt(opt) {
            let left = format!("  {}", opt_names(opt));
            wrap_line(&mut out, &left, opt.help, 110);
        }
    }
    out.push_str("\nExit status:\n");
    out.push_str("  0  ok\n");
    out.push_str("  1  error or the command failed\n");
    out.push_str("  2  usage\n");
    out.push_str("  3  refused\n");
    out.push_str("  4  no window\n");
    out.push_str("  5  time is over\n");
    out.push_str("  6  the user is typing\n");
    out.push_str("  7  not found\n");
    out
}

#[cfg(test)]
fn all_opt_names(opt: &Opt) -> Vec<String> {
    let mut v = Vec::new();
    if !opt.long.is_empty() {
        v.push(opt.long.to_string());
    }
    if !opt.short.is_empty() {
        v.push(opt.short.to_string());
    }
    if !opt.alias.is_empty() {
        v.push(opt.alias.to_string());
    }
    v
}

fn find_sub(name: &str) -> Option<&'static Sub> {
    for sub in subs() {
        if sub.name == name {
            return Some(sub);
        }
    }
    None
}

fn find_opt<'a>(opts: &'a [Opt], name: &str) -> Option<&'a Opt> {
    for opt in opts {
        if opt.long == name || opt.short == name || opt.alias == name {
            return Some(opt);
        }
    }
    None
}

pub struct Parsed {
    pub sub: &'static Sub,
    pub values: Vec<(&'static str, Option<String>)>,
    pub words: Vec<String>,
    pub help: bool,
}

impl Parsed {
    pub fn has(&self, long: &str) -> bool {
        let key = long.trim_start_matches('-');
        self.values
            .iter()
            .any(|(k, _)| k.trim_start_matches('-') == key)
    }

    pub fn value(&self, long: &str) -> Option<&str> {
        let key = long.trim_start_matches('-');
        for (k, v) in self.values.iter().rev() {
            if k.trim_start_matches('-') == key {
                return v.as_deref();
            }
        }
        None
    }
}

fn is_number(s: &str) -> bool {
    if s.is_empty() {
        return false;
    }
    let mut dots = 0;
    let mut digits = 0;
    for c in s.chars() {
        if c == '.' {
            dots += 1;
            if dots > 1 {
                return false;
            }
        } else if c.is_ascii_digit() {
            digits += 1;
        } else {
            return false;
        }
    }
    if digits == 0 {
        return false;
    }
    match s.parse::<f64>() {
        Ok(v) => v > 0.0,
        Err(_) => false,
    }
}

fn is_whole(s: &str) -> bool {
    if s.is_empty() {
        return false;
    }
    if !s.chars().all(|c| c.is_ascii_digit()) {
        return false;
    }
    match s.parse::<i32>() {
        Ok(v) => v > 0,
        Err(_) => false,
    }
}

fn validate_arg(arg: Arg, value: &str) -> Result<(), String> {
    match arg {
        Arg::None => Ok(()),
        Arg::Text(_) => Ok(()),
        Arg::Number(_) => {
            if is_number(value) {
                Ok(())
            } else {
                Err(format!("invalid number: {}", value))
            }
        }
        Arg::Whole(_) => {
            if is_whole(value) {
                Ok(())
            } else {
                Err(format!("invalid whole number: {}", value))
            }
        }
        Arg::Dir => {
            if value.is_empty() {
                Err("empty directory".to_string())
            } else {
                Ok(())
            }
        }
        Arg::File => {
            if value.is_empty() {
                Err("empty file name".to_string())
            } else {
                Ok(())
            }
        }
        Arg::Theme => {
            let choices = crate::themes::choices();
            if choices.iter().any(|t| *t == value) {
                Ok(())
            } else {
                Err(format!("unknown theme: {}", value))
            }
        }
        Arg::Words(words) => {
            if words.iter().any(|w| *w == value) {
                Ok(())
            } else {
                Err(format!("invalid value: {}", value))
            }
        }
        Arg::OptWords(words) => {
            if words.iter().any(|w| *w == value) {
                Ok(())
            } else {
                Err(format!("invalid value: {}", value))
            }
        }
        Arg::Command => Ok(()),
    }
}

fn needs_text(sub: &Sub) -> &'static str {
    match sub.name {
        "put" => "a text",
        "run" => "a command",
        "notice" => "a text",
        "open" => "a file",
        "theme" => "a theme",
        _ => "a word",
    }
}

fn validate_words(sub: &Sub, vals: &[String]) -> Result<(), String> {
    match sub.words {
        Words::Zero => {
            if vals.is_empty() {
                Ok(())
            } else {
                Err(format!("{}: takes no words", sub.name))
            }
        }
        Words::OneRequired(arg) => {
            if vals.is_empty() {
                return Err(format!("{}: needs {}", sub.name, needs_text(sub)));
            }
            if vals.len() > 1 {
                return Err(format!("{}: takes one word", sub.name));
            }
            if let Some(v) = vals.first() {
                validate_arg(arg, v)
            } else {
                Err(format!("{}: needs {}", sub.name, needs_text(sub)))
            }
        }
        Words::OneOrMore => {
            if vals.is_empty() {
                Err(format!("{}: needs {}", sub.name, needs_text(sub)))
            } else {
                Ok(())
            }
        }
        Words::ZeroOrMore => Ok(()),
    }
}

fn is_special_words(sub: &Sub) -> bool {
    matches!(sub.name, "new-tab" | "split" | "put" | "run" | "title" | "notice")
}

pub fn parse_ctl(args: &[String]) -> Result<Parsed, String> {
    let first = match subs().first() {
        Some(s) => s,
        None => return Err("no commands".to_string()),
    };
    if args.is_empty() {
        return Ok(Parsed {
            sub: first,
            values: Vec::new(),
            words: Vec::new(),
            help: true,
        });
    }
    let first_arg = match args.first() {
        Some(a) => a.as_str(),
        None => "",
    };
    if first_arg == "--help" || first_arg == "-h" || first_arg == "help" {
        return Ok(Parsed {
            sub: first,
            values: Vec::new(),
            words: Vec::new(),
            help: true,
        });
    }
    let sub = match find_sub(first_arg) {
        Some(s) => s,
        None => return Err(format!("unknown command: {}", first_arg)),
    };
    let mut values: Vec<(&'static str, Option<String>)> = Vec::new();
    let mut words: Vec<String> = Vec::new();
    let mut help = false;
    let mut i = 1;
    let mut end_opts = false;
    let special = is_special_words(sub);
    while i < args.len() {
        let tok = match args.get(i) {
            Some(t) => t.as_str(),
            None => break,
        };
        if end_opts {
            words.push(tok.to_string());
            i += 1;
            continue;
        }
        if tok == "--" {
            end_opts = true;
            i += 1;
            continue;
        }
        if tok == "-h" || tok == "--help" {
            help = true;
            break;
        }
        if tok.starts_with('-') && tok != "-" {
            let (name, inline) = match tok.find('=') {
                Some(pos) => (&tok[..pos], Some(&tok[pos + 1..])),
                None => (tok, None),
            };
            let opt = match find_opt(sub.opts, name) {
                Some(o) => o,
                None => return Err(format!("unknown option: {}", name)),
            };
            if opt.arg == Arg::None {
                if inline.is_some() {
                    return Err(format!("option {} takes no value", name));
                }
                values.push((opt.long, None));
                i += 1;
                continue;
            }
            let val = match inline {
                Some(v) => v.to_string(),
                None => {
                    i += 1;
                    match args.get(i) {
                        Some(v) => v.clone(),
                        None => return Err(format!("missing value for {}", name)),
                    }
                }
            };
            validate_arg(opt.arg, &val).map_err(|e| format!("{}: {}", name, e))?;
            values.push((opt.long, Some(val)));
            i += 1;
            continue;
        }
        words.push(tok.to_string());
        i += 1;
        if special {
            while i < args.len() {
                if let Some(t) = args.get(i) {
                    words.push(t.clone());
                }
                i += 1;
            }
            break;
        }
    }
    if help {
        return Ok(Parsed {
            sub,
            values,
            words,
            help: true,
        });
    }
    validate_words(sub, &words)?;
    Ok(Parsed {
        sub,
        values,
        words,
        help,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn all_opt_strings() -> Vec<String> {
        let mut v = Vec::new();
        for opt in opts() {
            for n in all_opt_names(opt) {
                v.push(n);
            }
        }
        v
    }

    #[test]
    fn table_has_no_duplicate_option_names() {
        let mut seen = std::collections::HashSet::new();
        let mut bad = Vec::new();
        for opt in opts() {
            for n in all_opt_names(opt) {
                if !seen.insert(n.clone()) {
                    bad.push(n);
                }
            }
        }
        assert!(bad.is_empty(), "duplicate options: {:?}", bad);
    }

    #[test]
    fn help_has_all_options_and_short_lines() {
        let h = help();
        let mut bad = Vec::new();
        for n in all_opt_strings() {
            if !h.contains(&n) {
                bad.push(n);
            }
        }
        assert!(bad.is_empty(), "missing in help: {:?}", bad);
        for line in h.lines() {
            if line.chars().count() > 110 {
                bad.push(format!("long line: {}", line));
            }
        }
        assert!(bad.is_empty(), "help problems: {:?}", bad);
    }

    #[test]
    fn parse_ctl_good_and_bad() {
        let good: Vec<Vec<&str>> = vec![
            vec!["ls"],
            vec!["text", "--pane", "5", "--last"],
            vec!["wait", "--pane=5", "--timeout", "2.5"],
            vec!["new-tab", "--cwd", "/tmp", "ls", "-la"],
            vec!["split", "--down", "--pane", "1", "echo", "hi"],
            vec!["focus", "--tab", "2"],
            vec!["title", "--tab", "2", "hello", "world"],
            vec!["theme", "aurora"],
            vec!["put", "--pane", "1", "hello", "-x"],
            vec!["run", "--pane", "1", "ls", "-la"],
            vec!["notice", "hi", "there"],
            vec!["open", "file.json"],
            vec!["ls", "--help"],
            vec!["--help"],
            vec!["help"],
        ];
        let bad: Vec<Vec<&str>> = vec![
            vec!["nope"],
            vec!["ls", "--nope"],
            vec!["text", "--pane"],
            vec!["text", "--lines", "abc"],
            vec!["text", "--lines", "0"],
            vec!["text", "--lines", "1.2.3"],
            vec!["ls", "extra"],
            vec!["theme"],
            vec!["theme", "no-such-theme"],
            vec!["run"],
            vec!["open"],
            vec!["open", "a", "b"],
        ];
        let mut wrong = Vec::new();
        for row in good {
            let args: Vec<String> = row.iter().map(|s| s.to_string()).collect();
            if let Err(e) = parse_ctl(&args) {
                wrong.push(format!("good {:?} failed: {}", row, e));
            }
        }
        for row in bad {
            let args: Vec<String> = row.iter().map(|s| s.to_string()).collect();
            if parse_ctl(&args).is_ok() {
                wrong.push(format!("bad {:?} passed", row));
            }
        }
        assert!(wrong.is_empty(), "parse problems: {:?}", wrong);
    }

    #[test]
    fn the_table_and_the_parser_agree() {
        let src = include_str!("main.rs");
        let start = match src.find("fn parse_args") {
            Some(i) => i,
            None => panic!("parse_args not found"),
        };
        let end = match src[start..].find("\nfn split_option") {
            Some(i) => start + i,
            None => panic!("split_option not found"),
        };
        let body = &src[start..end];
        let bytes = body.as_bytes();
        let mut found: std::collections::BTreeSet<String> = std::collections::BTreeSet::new();
        let mut i = 0;
        while i < bytes.len() {
            if bytes[i] == b'"' {
                let mut j = i + 1;
                if j < bytes.len() && bytes[j] == b'-' {
                    j += 1;
                    while j < bytes.len() && (bytes[j].is_ascii_alphabetic() || bytes[j] == b'-') {
                        j += 1;
                    }
                    if j < bytes.len() && bytes[j] == b'"' {
                        let lit = &body[i + 1..j];
                        if lit != "-" && lit != "--" {
                            found.insert(lit.to_string());
                        }
                        i = j + 1;
                        continue;
                    }
                }
            }
            i += 1;
        }
        let mut table: std::collections::BTreeSet<String> = std::collections::BTreeSet::new();
        for opt in opts() {
            for n in all_opt_names(opt) {
                table.insert(n);
            }
        }
        let missing: Vec<String> = found.difference(&table).cloned().collect();
        let extra: Vec<String> = table.difference(&found).cloned().collect();
        assert!(
            missing.is_empty() && extra.is_empty(),
            "every option of parse_args needs a row in optable.rs: help, completions and the man page come from there; missing={:?} extra={:?}",
            missing,
            extra
        );
    }

    #[test]
    fn parsed_last_value_wins() {
        let args: Vec<String> = vec!["text", "--pane", "1", "--pane", "2"]
            .into_iter()
            .map(|s| s.to_string())
            .collect();
        let p = parse_ctl(&args).expect("parse");
        assert_eq!(p.value("--pane"), Some("2"));
        assert!(p.has("--pane"));
    }
}
