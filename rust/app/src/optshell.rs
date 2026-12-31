use crate::optable::{self, Arg, Group, Opt, Sub};
use crate::themes;

fn sh_single(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 2);
    out.push('\'');
    for ch in s.chars() {
        if ch == '\'' {
            out.push_str("'\\''");
        } else {
            out.push(ch);
        }
    }
    out.push('\'');
    out
}

fn zsh_desc(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 2);
    out.push('\'');
    for ch in s.chars() {
        match ch {
            ':' => out.push_str("\\:"),
            '\'' => out.push_str("'\\''"),
            _ => out.push(ch),
        }
    }
    out.push('\'');
    out
}

fn opt_names(o: &Opt) -> Vec<&'static str> {
    let mut v = Vec::new();
    if !o.long.is_empty() {
        v.push(o.long);
    }
    if !o.short.is_empty() {
        v.push(o.short);
    }
    if !o.alias.is_empty() {
        v.push(o.alias);
    }
    v
}

fn opt_kind(o: &Opt) -> Option<String> {
    match o.arg {
        Arg::None => None,
        Arg::Text(_) | Arg::Number(_) | Arg::Whole(_) => Some("text".to_string()),
        Arg::Dir => Some("dir".to_string()),
        Arg::File => Some("file".to_string()),
        Arg::Theme => {
            let mut s = String::from("w:");
            s.push_str(&themes::choices().join(" "));
            Some(s)
        }
        Arg::Words(ws) => {
            let mut s = String::from("w:");
            s.push_str(&ws.join(" "));
            Some(s)
        }
        Arg::OptWords(ws) => {
            let mut s = String::from("o:");
            s.push_str(&ws.join(" "));
            Some(s)
        }
        Arg::Command => Some("cmd".to_string()),
    }
}

fn all_opt_names(opts: &[Opt]) -> Vec<&'static str> {
    let mut v = Vec::new();
    for o in opts {
        v.extend(opt_names(o));
    }
    v
}

fn all_sub_names() -> Vec<&'static str> {
    optable::subs().iter().map(|s| s.name).collect()
}

fn kind_cases() -> String {
    let mut out = String::new();
    let mut push = |ctx: &str, o: &Opt| {
        if let Some(kind) = opt_kind(o) {
            let names = opt_names(o);
            if names.is_empty() {
                return;
            }
            out.push_str("    ");
            for (i, n) in names.iter().enumerate() {
                if i > 0 {
                    out.push('|');
                }
                out.push_str(&sh_single(&format!("{} {}", ctx, n)));
            }
            out.push_str(") echo ");
            out.push_str(&sh_single(&kind));
            out.push_str(";;\n");
        }
    };
    for o in optable::opts() {
        push("main", o);
    }
    for sub in optable::subs() {
        let ctx = format!("ctl-{}", sub.name);
        for o in sub.opts {
            push(&ctx, o);
        }
    }
    out
}

fn words_cases() -> String {
    let mut out = String::new();
    let main_names = all_opt_names(optable::opts());
    if !main_names.is_empty() {
        out.push_str("    main) echo ");
        out.push_str(&sh_single(&main_names.join(" ")));
        out.push_str(";;\n");
    }
    for sub in optable::subs() {
        let names = all_opt_names(sub.opts);
        if !names.is_empty() {
            out.push_str("    ");
            out.push_str(&sh_single(&format!("ctl-{}", sub.name)));
            out.push_str(") echo ");
            out.push_str(&sh_single(&names.join(" ")));
            out.push_str(";;\n");
        }
    }
    out
}

pub fn bash() -> String {
    let kind_cases = kind_cases();
    let words_cases = words_cases();
    let cmds = all_sub_names().join(" ");
    let themes = themes::choices().join(" ");
    let mut s = String::new();
    s.push_str("_vaanam_add() {\n");
    s.push_str("  local line\n");
    s.push_str("  while IFS= read -r line; do\n");
    s.push_str("    COMPREPLY+=(\"$line\")\n");
    s.push_str("  done < <(compgen \"$@\")\n");
    s.push_str("}\n");
    s.push_str("_vaanam_kind() {\n");
    s.push_str("  case \"$1 $2\" in\n");
    s.push_str(&kind_cases);
    s.push_str("  esac\n");
    s.push_str("}\n");
    s.push_str("_vaanam_words() {\n");
    s.push_str("  case \"$1\" in\n");
    s.push_str(&words_cases);
    s.push_str("  esac\n");
    s.push_str("}\n");
    s.push_str("_vaanam() {\n");
    s.push_str("  local cur=${COMP_WORDS[COMP_CWORD]} ctx=main kind= i w\n");
    s.push_str("  COMPREPLY=()\n");
    s.push_str("  for ((i = 1; i < COMP_CWORD; i++)); do\n");
    s.push_str("    w=${COMP_WORDS[i]}\n");
    s.push_str("    if [[ -n $kind ]]; then\n");
    s.push_str("      if [[ $kind == o:* && $w == -* ]]; then kind=; else kind=; continue; fi\n");
    s.push_str("    fi\n");
    s.push_str("    [[ $ctx == cmd || $ctx == files ]] && { ctx=files; continue; }\n");
    s.push_str("    if [[ $w == -- && $ctx != ctl* ]]; then ctx=cmd; continue; fi\n");
    s.push_str("    if [[ $w == -* ]]; then kind=$(_vaanam_kind \"$ctx\" \"$w\"); [[ $kind == cmd ]] && { kind=; ctx=cmd; }; continue; fi\n");
    s.push_str("    case $ctx in\n");
    s.push_str("      main) if [[ $w == ctl ]]; then ctx=ctl; else ctx=files; fi;;\n");
    s.push_str("      ctl) ctx=ctl-$w;;\n");
    s.push_str("      ctl-new-tab|ctl-split|ctl-run|ctl-put) ctx=files;;\n");
    s.push_str("    esac\n");
    s.push_str("  done\n");
    s.push_str("  case $kind in\n");
    s.push_str("    w:*) _vaanam_add -W \"${kind#w:}\" -- \"$cur\"; return;;\n");
    s.push_str("    o:*) _vaanam_add -W \"${kind#o:} $(_vaanam_words \"$ctx\")\" -- \"$cur\"; return;;\n");
    s.push_str("    dir) _vaanam_add -d -- \"$cur\"; compopt -o filenames 2>/dev/null; return;;\n");
    s.push_str("    file) _vaanam_add -f -- \"$cur\"; compopt -o filenames 2>/dev/null; return;;\n");
    s.push_str("    text) return;;\n");
    s.push_str("  esac\n");
    s.push_str("  case $ctx in\n");
    s.push_str("    cmd) _vaanam_add -c -- \"$cur\";;\n");
    s.push_str("    files) _vaanam_add -f -- \"$cur\"; compopt -o filenames 2>/dev/null;;\n");
    s.push_str("    ctl) _vaanam_add -W ");
    s.push_str(&sh_single(&format!("{} --help", cmds)));
    s.push_str(" -- \"$cur\";;\n");
    s.push_str("    *)\n");
    s.push_str("      if [[ $cur == -* ]]; then\n");
    s.push_str("        _vaanam_add -W \"$(_vaanam_words \"$ctx\")\" -- \"$cur\"\n");
    s.push_str("        return\n");
    s.push_str("      fi\n");
    s.push_str("      case $ctx in\n");
    s.push_str("        main)\n");
    s.push_str("          local words=\"$(_vaanam_words main)\"\n");
    s.push_str("          if [[ -z $cur || $cur != -* ]]; then words=\"$words ctl\"; fi\n");
    s.push_str("          _vaanam_add -W \"$words\" -- \"$cur\"\n");
    s.push_str("          if [[ -n $cur && $cur != -* ]]; then _vaanam_add -c -- \"$cur\"; fi\n");
    s.push_str("          ;;\n");
    s.push_str("        ctl-new-tab|ctl-split|ctl-run|ctl-put)\n");
    s.push_str("          if [[ -n $cur ]]; then _vaanam_add -c -- \"$cur\"; else _vaanam_add -W \"$(_vaanam_words \"$ctx\")\" -- \"$cur\"; fi\n");
    s.push_str("          ;;\n");
    s.push_str("        ctl-theme)\n");
    s.push_str("          _vaanam_add -W ");
    s.push_str(&sh_single(&themes));
    s.push_str(" -- \"$cur\"\n");
    s.push_str("          ;;\n");
    s.push_str("        ctl-open)\n");
    s.push_str("          _vaanam_add -f -- \"$cur\"; compopt -o filenames 2>/dev/null\n");
    s.push_str("          ;;\n");
    s.push_str("        *)\n");
    s.push_str("          if [[ -z $cur ]]; then _vaanam_add -W \"$(_vaanam_words \"$ctx\")\" -- \"$cur\"; fi\n");
    s.push_str("          ;;\n");
    s.push_str("      esac\n");
    s.push_str("      ;;\n");
    s.push_str("  esac\n");
    s.push_str("}\n");
    s.push_str("complete -F _vaanam vaanam vaanam-rs\n");
    s
}

fn zsh_describe_fn() -> String {
    let mut out = String::new();
    out.push_str("_vaanam_describe() {\n");
    out.push_str("  local -a arr\n");
    out.push_str("  case $1 in\n");
    out.push_str("    main)\n");
    out.push_str("      arr=(\n");
    for o in optable::opts() {
        for n in opt_names(o) {
            let item = format!("{}:{}", n, o.help);
            out.push_str("        ");
            out.push_str(&zsh_desc(&item));
            out.push('\n');
        }
    }
    out.push_str("        'ctl:control an open window'\n");
    out.push_str("      )\n");
    out.push_str("      ;;\n");
    out.push_str("    ctl)\n");
    out.push_str("      arr=(\n");
    for sub in optable::subs() {
        let item = format!("{}:{}", sub.name, sub.help);
        out.push_str("        ");
        out.push_str(&zsh_desc(&item));
        out.push('\n');
    }
    out.push_str("      )\n");
    out.push_str("      ;;\n");
    for sub in optable::subs() {
        if !sub.opts.is_empty() {
            out.push_str("    ");
            out.push_str(&sh_single(&format!("ctl-{}", sub.name)));
            out.push_str(")\n");
            out.push_str("      arr=(\n");
            for o in sub.opts {
                for n in opt_names(o) {
                    let item = format!("{}:{}", n, o.help);
                    out.push_str("        ");
                    out.push_str(&zsh_desc(&item));
                    out.push('\n');
                }
            }
            out.push_str("      )\n");
            out.push_str("      ;;\n");
        }
    }
    out.push_str("    *) arr=();;\n");
    out.push_str("  esac\n");
    out.push_str("  _describe -o 'option' arr\n");
    out.push_str("}\n");
    out
}

pub fn zsh() -> String {
    let kind_cases = kind_cases();
    let words_cases = words_cases();
    let themes = themes::choices().join(" ");
    let mut s = String::new();
    s.push_str("#compdef vaanam vaanam-rs\n");
    s.push_str("_vaanam_kind() {\n");
    s.push_str("  case \"$1 $2\" in\n");
    s.push_str(&kind_cases);
    s.push_str("  esac\n");
    s.push_str("}\n");
    s.push_str("_vaanam_words() {\n");
    s.push_str("  case \"$1\" in\n");
    s.push_str(&words_cases);
    s.push_str("  esac\n");
    s.push_str("}\n");
    s.push_str(&zsh_describe_fn());
    s.push_str("_vaanam() {\n");
    s.push_str("  local cur=${words[CURRENT]} ctx=main kind= i w\n");
    s.push_str("  for (( i = 2; i < CURRENT; i++ )); do\n");
    s.push_str("    w=${words[i]}\n");
    s.push_str("    if [[ -n $kind ]]; then\n");
    s.push_str("      if [[ $kind == o:* && $w == -* ]]; then kind=; else kind=; continue; fi\n");
    s.push_str("    fi\n");
    s.push_str("    [[ $ctx == cmd || $ctx == files ]] && { ctx=files; continue; }\n");
    s.push_str("    if [[ $w == -- && $ctx != ctl* ]]; then ctx=cmd; continue; fi\n");
    s.push_str("    if [[ $w == -* ]]; then kind=$(_vaanam_kind \"$ctx\" \"$w\"); [[ $kind == cmd ]] && { kind=; ctx=cmd; }; continue; fi\n");
    s.push_str("    case $ctx in\n");
    s.push_str("      main) if [[ $w == ctl ]]; then ctx=ctl; else ctx=files; fi;;\n");
    s.push_str("      ctl) ctx=ctl-$w;;\n");
    s.push_str("      ctl-new-tab|ctl-split|ctl-run|ctl-put) ctx=files;;\n");
    s.push_str("    esac\n");
    s.push_str("  done\n");
    s.push_str("  case $kind in\n");
    s.push_str("    w:*) compadd -- ${=kind#w:}; return;;\n");
    s.push_str("    o:*) compadd -- ${=kind#o:} ${=$(_vaanam_words \"$ctx\")}; return;;\n");
    s.push_str("    dir) _files -/; return;;\n");
    s.push_str("    file) _files; return;;\n");
    s.push_str("    text) return;;\n");
    s.push_str("  esac\n");
    s.push_str("  case $ctx in\n");
    s.push_str("    cmd) _command_names -e; return;;\n");
    s.push_str("    files) _files; return;;\n");
    s.push_str("    ctl)\n");
    s.push_str("      _vaanam_describe ctl\n");
    s.push_str("      return\n");
    s.push_str("      ;;\n");
    s.push_str("    *)\n");
    s.push_str("      if [[ $cur == -* ]]; then\n");
    s.push_str("        _vaanam_describe \"$ctx\"\n");
    s.push_str("        return\n");
    s.push_str("      fi\n");
    s.push_str("      case $ctx in\n");
    s.push_str("        main)\n");
    s.push_str("          if [[ -z $cur ]]; then\n");
    s.push_str("            _vaanam_describe main\n");
    s.push_str("          else\n");
    s.push_str("            compadd -- ctl\n");
    s.push_str("            _command_names -e\n");
    s.push_str("          fi\n");
    s.push_str("          ;;\n");
    s.push_str("        ctl-new-tab|ctl-split|ctl-run|ctl-put)\n");
    s.push_str("          if [[ -n $cur ]]; then _command_names -e; else\n");
    s.push_str("            _vaanam_describe \"$ctx\"\n");
    s.push_str("          fi\n");
    s.push_str("          ;;\n");
    s.push_str("        ctl-theme)\n");
    s.push_str("          compadd -- ");
    s.push_str(&themes);
    s.push_str("\n");
    s.push_str("          ;;\n");
    s.push_str("        ctl-open)\n");
    s.push_str("          _files\n");
    s.push_str("          ;;\n");
    s.push_str("        *)\n");
    s.push_str("          if [[ -z $cur ]]; then\n");
    s.push_str("            _vaanam_describe \"$ctx\"\n");
    s.push_str("          fi\n");
    s.push_str("          ;;\n");
    s.push_str("      esac\n");
    s.push_str("      ;;\n");
    s.push_str("  esac\n");
    s.push_str("}\n");
    s.push_str("if [[ ${funcstack[1]} == _vaanam ]]; then _vaanam \"$@\"; else compdef _vaanam vaanam vaanam-rs; fi\n");
    s
}

fn fish_opt_line(prog: &str, o: &Opt, cond: &str) -> String {
    let mut s = String::new();
    s.push_str("complete -c ");
    s.push_str(prog);
    if !cond.is_empty() {
        s.push_str(" -n ");
        s.push_str(&sh_single(cond));
    }
    if !o.long.is_empty() {
        let name = o.long.trim_start_matches('-');
        s.push_str(" -l ");
        s.push_str(name);
    }
    if !o.alias.is_empty() {
        let name = o.alias.trim_start_matches('-');
        s.push_str(" -l ");
        s.push_str(name);
    }
    if !o.short.is_empty() {
        let name = o.short.trim_start_matches('-');
        s.push_str(" -s ");
        s.push_str(name);
    }
    s.push_str(" -d ");
    s.push_str(&sh_single(o.help));
    match o.arg {
        Arg::None => {}
        Arg::Text(_) | Arg::Number(_) | Arg::Whole(_) => s.push_str(" -x"),
        Arg::Dir => s.push_str(" -x -a '(__fish_complete_directories)'"),
        Arg::File => s.push_str(" -r -F"),
        Arg::Theme => {
            s.push_str(" -x -a ");
            s.push_str(&sh_single(&themes::choices().join(" ")));
        }
        Arg::Words(ws) => {
            s.push_str(" -x -a ");
            s.push_str(&sh_single(&ws.join(" ")));
        }
        Arg::OptWords(ws) => {
            s.push_str(" -f -a ");
            s.push_str(&sh_single(&ws.join(" ")));
        }
        Arg::Command => s.push_str(" -x -a '(__fish_complete_command)'"),
    }
    s.push('\n');
    s
}

pub fn fish() -> String {
    let mut s = String::new();
    let main_cond = "not __fish_seen_subcommand_from ctl";
    for o in optable::opts() {
        s.push_str(&fish_opt_line("vaanam", o, main_cond));
    }
    s.push_str("complete -c vaanam -n __fish_use_subcommand -f -a ctl -d ");
    s.push_str(&sh_single("control an open window"));
    s.push('\n');
    let all_names = all_sub_names().join(" ");
    for sub in optable::subs() {
        let cond = format!(
            "__fish_seen_subcommand_from ctl; and not __fish_seen_subcommand_from {}",
            all_names
        );
        s.push_str("complete -c vaanam -n ");
        s.push_str(&sh_single(&cond));
        s.push_str(" -f -a ");
        s.push_str(sub.name);
        s.push_str(" -d ");
        s.push_str(&sh_single(sub.help));
        s.push('\n');
        let opt_cond = format!(
            "__fish_seen_subcommand_from ctl; and __fish_seen_subcommand_from {}",
            sub.name
        );
        for o in sub.opts {
            s.push_str(&fish_opt_line("vaanam", o, &opt_cond));
        }
        match sub.name {
            "theme" => {
                s.push_str("complete -c vaanam -n ");
                s.push_str(&sh_single(&opt_cond));
                s.push_str(" -f -a ");
                s.push_str(&sh_single(&themes::choices().join(" ")));
                s.push('\n');
            }
            "open" => {
                s.push_str("complete -c vaanam -n ");
                s.push_str(&sh_single(&opt_cond));
                s.push_str(" -F\n");
            }
            "run" | "put" | "new-tab" | "split" => {
                s.push_str("complete -c vaanam -n ");
                s.push_str(&sh_single(&opt_cond));
                s.push_str(" -a '(__fish_complete_command)'\n");
            }
            _ => {}
        }
    }
    s.push_str("complete -c vaanam-rs -w vaanam\n");
    s
}

pub fn completions(shell: &str) -> Option<String> {
    match shell {
        "bash" => Some(bash()),
        "zsh" => Some(zsh()),
        "fish" => Some(fish()),
        _ => None,
    }
}

/// Write text to stdout and ignore a write that fails (a closed pipe).
pub fn show(text: &str) {
    use std::io::Write as _;
    let _ = std::io::stdout().write_all(text.as_bytes());
}

fn roff_escape(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for ch in s.chars() {
        match ch {
            '\\' => out.push_str("\\e"),
            '-' => out.push_str("\\-"),
            _ => out.push(ch),
        }
    }
    out
}

fn roff_line(s: &str) -> String {
    let mut out = String::new();
    if s.starts_with('.') || s.starts_with('\'') {
        out.push_str("\\&");
    }
    out.push_str(&roff_escape(s));
    out
}

fn roff_arg_name(o: &Opt) -> Option<String> {
    match o.arg {
        Arg::None => None,
        Arg::Text(n) | Arg::Number(n) | Arg::Whole(n) => Some(n.to_string()),
        Arg::Dir => Some("DIR".to_string()),
        Arg::File => Some("FILE".to_string()),
        Arg::Theme => Some("THEME".to_string()),
        Arg::Words(ws) | Arg::OptWords(ws) => Some(ws.join("|")),
        Arg::Command => Some("COMMAND".to_string()),
    }
}

fn roff_opt(o: &Opt) -> String {
    let mut names = Vec::new();
    for n in opt_names(o) {
        names.push(roff_escape(n));
    }
    let mut out = String::new();
    out.push_str(".TP\n");
    match roff_arg_name(o) {
        Some(arg) => {
            out.push_str(".BI \"");
            out.push_str(&names.join(", "));
            out.push(' ');
            out.push_str(&roff_escape(&arg));
            out.push_str("\"\n");
        }
        None => {
            out.push_str(".B ");
            out.push_str(&names.join(", "));
            out.push('\n');
        }
    }
    out.push_str(&roff_line(o.help));
    out.push('\n');
    if o.joined && !o.long.is_empty() {
        if let Some(arg) = roff_arg_name(o) {
            let form = format!("{}={}", o.long, arg);
            out.push_str("The form ");
            out.push_str(&roff_escape(&form));
            out.push_str(" works too.\n");
        }
    }
    out
}

fn roff_sub(sub: &Sub) -> String {
    let mut out = String::new();
    out.push_str(".SS ");
    out.push_str(&roff_escape(sub.name));
    if !sub.args.is_empty() {
        out.push(' ');
        out.push_str(&roff_escape(sub.args));
    }
    out.push('\n');
    out.push_str("Level: ");
    out.push_str(sub.level);
    out.push_str(". ");
    out.push_str(&roff_line(sub.help));
    out.push('\n');
    for o in sub.opts {
        if o.long == "--window" || o.long == "--json" || o.long == "--help" {
            continue;
        }
        out.push_str(&roff_opt(o));
    }
    out
}

pub fn man(version: &str, date: &str) -> String {
    let mut s = String::new();
    s.push_str(".TH VAANAM 1 \"");
    s.push_str(date);
    s.push_str("\" \"vaanam ");
    s.push_str(version);
    s.push_str("\" \"User Commands\"\n");
    s.push_str(".SH NAME\n");
    s.push_str("vaanam \\- a terminal under a living sky\n");
    s.push_str(".SH SYNOPSIS\n");
    s.push_str(".B vaanam\n");
    s.push_str("[OPTIONS] [PROGRAM ARGS...]\n");
    s.push_str(".br\n");
    s.push_str(".B vaanam ctl\n");
    s.push_str("COMMAND [OPTIONS] [WORDS...]\n");
    s.push_str(".SH DESCRIPTION\n");
    s.push_str("vaanam is a terminal emulator with a GPU-drawn sky behind a real terminal.\n");
    s.push_str("Plain English and ghost text only write on the line; the user presses Enter.\n");
    s.push_str("Settings are changed in the window.\n");
    s.push_str(".SH OPTIONS\n");
    for o in optable::opts() {
        if o.group == Group::Window || o.group == Group::Tools {
            s.push_str(&roff_opt(o));
        }
    }
    s.push_str(".SH OPTIONS FOR TESTS\n");
    for o in optable::opts() {
        if o.group == Group::Tests {
            s.push_str(&roff_opt(o));
        }
    }
    s.push_str(".SH CONTROL FROM SCRIPTS\n");
    s.push_str("vaanam ctl talks to an open window through a private socket of the user.\n");
    s.push_str("It is off until the setting\n");
    s.push_str(".B control\n");
    s.push_str("in Settings, Privacy (or in config.json) allows it: off: nothing listens.\n");
    s.push_str(".TP\n");
    s.push_str(".B off\n");
    s.push_str("nothing listens.\n");
    s.push_str(".TP\n");
    s.push_str(".B look\n");
    s.push_str("list, wait, and read the text of the pane that the script runs in.\n");
    s.push_str(".TP\n");
    s.push_str(".B write\n");
    s.push_str("also open tabs and panes, change titles and the sky, and put text on a prompt; the user presses Enter.\n");
    s.push_str(".TP\n");
    s.push_str(".B run\n");
    s.push_str("also press Enter.\n");
    s.push_str("The setting\n");
    s.push_str(".B control_text\n");
    s.push_str("= all lets scripts read the text of every pane.\n");
    s.push_str("A command that can lose data always waits for the Enter of the user.\n");
    s.push_str("The window shows a sign while a script controls it.\n");
    s.push_str("Every command also takes:\n");
    for o in optable::subs().first().map(|s| s.opts).unwrap_or(&[]) {
        if o.long == "--window" || o.long == "--json" || o.long == "--help" {
            s.push_str(&roff_opt(o));
        }
    }
    for sub in optable::subs() {
        s.push_str(&roff_sub(sub));
    }
    s.push_str(".SH EXIT STATUS\n");
    s.push_str(".TP\n");
    s.push_str(".B 0\n");
    s.push_str("ok.\n");
    s.push_str(".TP\n");
    s.push_str(".B 1\n");
    s.push_str("error or the command failed.\n");
    s.push_str(".TP\n");
    s.push_str(".B 2\n");
    s.push_str("wrong command line.\n");
    s.push_str(".TP\n");
    s.push_str(".B 3\n");
    s.push_str("refused.\n");
    s.push_str(".TP\n");
    s.push_str(".B 4\n");
    s.push_str("no window listens.\n");
    s.push_str(".TP\n");
    s.push_str(".B 5\n");
    s.push_str("the time is over.\n");
    s.push_str(".TP\n");
    s.push_str(".B 6\n");
    s.push_str("the user is typing.\n");
    s.push_str(".TP\n");
    s.push_str(".B 7\n");
    s.push_str("not found.\n");
    s.push_str(".SH FILES\n");
    s.push_str(".TP\n");
    s.push_str(".I ~/.config/vaanam/config.json\n");
    s.push_str("User settings.\n");
    s.push_str(".TP\n");
    s.push_str(".I $XDG_RUNTIME_DIR/vaanam-ctl/\n");
    s.push_str("The private sockets of the windows.\n");
    s.push_str(".SH EXAMPLES\n");
    s.push_str(".nf\n");
    s.push_str("vaanam\n");
    s.push_str("vaanam ctl ls\n");
    s.push_str("vaanam ctl new\\-tab \\-\\-cwd ~/src \\-\\-title build\n");
    s.push_str("vaanam ctl put \"git push\"\n");
    s.push_str("vaanam ctl run \\-\\-wait make test\n");
    s.push_str(".fi\n");
    s
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::path::PathBuf;
    use std::process::Command;
    use std::sync::atomic::{AtomicUsize, Ordering};

    static COUNTER: AtomicUsize = AtomicUsize::new(0);

    fn temp_dir(tag: &str) -> PathBuf {
        let n = COUNTER.fetch_add(1, Ordering::SeqCst);
        let mut p = std::env::temp_dir();
        p.push(format!("vaanam_optshell_{}_{}_{}", std::process::id(), tag, n));
        let _ = fs::remove_dir_all(&p);
        fs::create_dir_all(&p).unwrap();
        p
    }

    fn bash_script() -> String {
        bash()
    }

    fn run_bash(words: &[&str], cwd: &std::path::Path) -> Option<Vec<String>> {
        let dir = temp_dir("bash");
        let script = dir.join("vaanam.bash");
        fs::write(&script, bash_script()).unwrap();
        let mut cmd = Command::new("bash");
        cmd.arg("--norc").arg("--noprofile").arg("-c");
        let code = "source \"$1\"; shift; COMP_WORDS=(\"$@\"); COMP_CWORD=$(($# - 1)); _vaanam; printf \"%s\\n\" \"${COMPREPLY[@]}\"";
        cmd.arg(code).arg("x").arg(&script);
        for w in words {
            cmd.arg(w);
        }
        cmd.current_dir(cwd);
        let out = match cmd.output() {
            Ok(o) => o,
            Err(_) => return None,
        };
        if !out.status.success() {
            return Some(Vec::new());
        }
        let text = String::from_utf8_lossy(&out.stdout);
        let mut v = Vec::new();
        for line in text.lines() {
            if !line.is_empty() {
                v.push(line.to_string());
            }
        }
        Some(v)
    }

    fn has_line(lines: &[String], want: &str) -> bool {
        lines.iter().any(|l| l == want)
    }

    #[test]
    fn bash_completions() {
        let dir = temp_dir("cwd");
        let folder = dir.join("a b");
        fs::create_dir_all(&folder).unwrap();
        let cases: Vec<(Vec<&str>, &str, bool)> = vec![
            (vec!["vaanam", "--th"], "--theme", true),
            (vec!["vaanam", "--theme", "au"], "aurora", true),
            (vec!["vaanam", "ctl", ""], "new-tab", true),
            (vec!["vaanam", "ctl", ""], "--theme", false),
            (vec!["vaanam", "ctl", "ne"], "new-tab", true),
            (vec!["vaanam", "ctl", "text", "--"], "--last", true),
            (vec!["vaanam", "ctl", "text", "--"], "--down", false),
            (vec!["vaanam", "ctl", "theme", "em"], "ember", true),
            (vec!["vaanam", "--omarchy", ""], "on", true),
            (vec!["vaanam", "--omarchy", ""], "off", true),
            (vec!["vaanam", "--omarchy", ""], "status", true),
            (vec!["vaanam", "-e", "bas"], "bash", true),
            (vec!["vaanam", "--cwd", ""], "a b", true),
            (vec!["vaanam", "ctl", "run", "--pane", "5", "bas"], "bash", true),
            (vec!["vaanam", "ctl", "wait", "--timeout", ""], "", false),
        ];
        let mut wrong = Vec::new();
        for (words, want, present) in cases {
            let lines = match run_bash(&words, &dir) {
                Some(l) => l,
                None => return,
            };
            let got = has_line(&lines, want);
            if got != present {
                wrong.push(format!("{:?} want {} {} got {:?}", words, want, present, lines));
            }
        }
        let script = bash();
        let dir2 = temp_dir("syntax");
        let path = dir2.join("s.bash");
        fs::write(&path, &script).unwrap();
        if let Ok(out) = Command::new("bash").arg("-n").arg(&path).output() {
            if !out.status.success() {
                wrong.push(format!("bash -n failed: {}", String::from_utf8_lossy(&out.stderr)));
            }
        }
        let marker = dir.join("X");
        let _ = fs::remove_file(&marker);
        let _ = run_bash(&["vaanam", "$(touch X)"], &dir);
        if marker.exists() {
            wrong.push("command substitution ran".to_string());
        }
        assert!(wrong.is_empty(), "wrong rows: {:#?}", wrong);
    }

    #[test]
    fn zsh_and_fish_text() {
        let z = zsh();
        let f = fish();
        let mut wrong = Vec::new();
        if !z.starts_with("#compdef vaanam vaanam-rs\n") {
            wrong.push("zsh first line".to_string());
        }
        if z.contains("emulate") {
            wrong.push("zsh emulate".to_string());
        }
        if !z.contains("compadd -- ctl") {
            wrong.push("zsh ctl word".to_string());
        }
        for o in optable::opts() {
            for n in opt_names(o) {
                if !z.contains(n) {
                    wrong.push(format!("zsh missing {}", n));
                }
                if !f.contains(n.trim_start_matches('-')) {
                    wrong.push(format!("fish missing {}", n));
                }
            }
        }
        for sub in optable::subs() {
            if !z.contains(sub.name) {
                wrong.push(format!("zsh missing sub {}", sub.name));
            }
            if !f.contains(sub.name) {
                wrong.push(format!("fish missing sub {}", sub.name));
            }
            for o in sub.opts {
                for n in opt_names(o) {
                    if !z.contains(n) {
                        wrong.push(format!("zsh missing {} {}", sub.name, n));
                    }
                    if !f.contains(n.trim_start_matches('-')) {
                        wrong.push(format!("fish missing {} {}", sub.name, n));
                    }
                }
            }
        }
        for (name, text) in [("zsh", &z), ("fish", &f)] {
            for (i, line) in text.lines().enumerate() {
                let mut count = 0usize;
                let mut esc = false;
                for ch in line.chars() {
                    if esc {
                        esc = false;
                    } else if ch == '\\' {
                        esc = true;
                    } else if ch == '\'' {
                        count += 1;
                    }
                }
                if count % 2 != 0 {
                    wrong.push(format!("{} line {} unbalanced quotes", name, i + 1));
                }
            }
        }
        if let Ok(out) = Command::new("zsh").arg("-n").arg("-c").arg(&z).output() {
            if !out.status.success() {
                wrong.push(format!("zsh -n: {}", String::from_utf8_lossy(&out.stderr)));
            }
        }
        if let Ok(out) = Command::new("fish").arg("-n").arg("-c").arg(&f).output() {
            if !out.status.success() {
                wrong.push(format!("fish -n: {}", String::from_utf8_lossy(&out.stderr)));
            }
        }
        assert!(wrong.is_empty(), "wrong rows: {:#?}", wrong);
    }

    #[test]
    fn man_page() {
        let m = man("1.2.3", "2026-12-24");
        let plain = m.replace("\\-", "-");
        let mut wrong = Vec::new();
        for o in optable::opts() {
            for n in opt_names(o) {
                if !plain.contains(n) {
                    wrong.push(format!("man missing {}", n));
                }
            }
        }
        for sub in optable::subs() {
            if !plain.contains(sub.name) {
                wrong.push(format!("man missing sub {}", sub.name));
            }
            for o in sub.opts {
                for n in opt_names(o) {
                    if !plain.contains(n) {
                        wrong.push(format!("man missing {} {}", sub.name, n));
                    }
                }
            }
        }
        let allowed = [
            ".TH", ".SH", ".SS", ".TP", ".B", ".BI", ".BR", ".I", ".PP", ".nf", ".fi", ".RS",
            ".RE", ".br",
        ];
        for (i, line) in m.lines().enumerate() {
            if line.starts_with('\'') {
                wrong.push(format!("man line {} starts with quote", i + 1));
            }
            if line.starts_with('.') {
                let ok = allowed.iter().any(|a| line == *a || line.starts_with(&format!("{} ", a)));
                if !ok {
                    wrong.push(format!("man line {} unknown request: {}", i + 1, line));
                }
            }
            if line.chars().count() > 200 {
                wrong.push(format!("man line {} too long", i + 1));
            }
        }
        if let Ok(mut child) = Command::new("groff")
            .arg("-man")
            .arg("-Tutf8")
            .arg("-ww")
            .arg("-")
            .stdin(std::process::Stdio::piped())
            .stdout(std::process::Stdio::piped())
            .stderr(std::process::Stdio::piped())
            .spawn()
        {
            if let Some(mut stdin) = child.stdin.take() {
                use std::io::Write as _;
                let _ = stdin.write_all(m.as_bytes());
            }
            if let Ok(out) = child.wait_with_output() {
                if !out.status.success() {
                    wrong.push(format!("groff failed: {}", String::from_utf8_lossy(&out.stderr)));
                }
                let err = String::from_utf8_lossy(&out.stderr);
                if !err.trim().is_empty() {
                    wrong.push(format!("groff warnings: {}", err));
                }
            }
        }
        assert!(wrong.is_empty(), "wrong rows: {:#?}", wrong);
    }
}
