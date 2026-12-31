"""Single table of every keyboard shortcut in Vaanam.

Readers: the shortcuts overlay, palette hints, the first-run hint,
`vaanam --keys` and the README. Pure Python: no gi, no GTK, no file access.
"""

import collections

Shortcut = collections.namedtuple("Shortcut", "id group label keys mac_keys note")

GROUPS = (
    "Start here",
    "Tabs and panes",
    "Type-ahead and plain English",
    "Copy, find, zoom",
    "Look",
    "Focus mode",
    "Remote and voice",
)

SHORTCUTS = (
    Shortcut("shortcuts", "Start here", "Show this list",
             "Ctrl+Shift+/ or F1", "Cmd+/ or F1",
             "F1 works when no program runs in the pane."),
    Shortcut("palette", "Start here", "Command palette: every action",
             "Ctrl+Shift+P", "Cmd+K or Ctrl+Shift+P", ""),
    Shortcut("ask-ai", "Start here", "Ask AI for a command",
             "Ctrl+Shift+Space", "", ""),
    Shortcut("explain", "Start here", "Explain the last output",
             "Ctrl+Shift+X", "", ""),
    Shortcut("new-tab", "Tabs and panes", "New tab",
             "Ctrl+Shift+T", "Cmd+T or Ctrl+Shift+T", ""),
    Shortcut("close-pane", "Tabs and panes", "Close pane or tab",
             "Ctrl+Shift+W", "Cmd+W or Ctrl+Shift+W", ""),
    Shortcut("split-right", "Tabs and panes", "Split right",
             "Ctrl+Shift+D", "Cmd+D or Ctrl+Shift+D", ""),
    Shortcut("split-down", "Tabs and panes", "Split down",
             "Ctrl+Shift+E", "Cmd+Shift+D or Ctrl+Shift+E", ""),
    Shortcut("next-pane", "Tabs and panes", "Next pane",
             "Alt+Right or Alt+Down", "Cmd+] or Cmd+Alt+Right", ""),
    Shortcut("prev-pane", "Tabs and panes", "Previous pane",
             "Alt+Left or Alt+Up", "Cmd+[ or Cmd+Alt+Left", ""),
    Shortcut("pane-zoom", "Tabs and panes", "Zoom one pane and back",
             "Ctrl+Alt+Z", "Cmd+Shift+Enter",
             "The other panes go on behind it."),
    Shortcut("pane-left", "Tabs and panes", "Move the pane border left",
             "Alt+Shift+Left", "Ctrl+Cmd+Left", ""),
    Shortcut("pane-right", "Tabs and panes", "Move the pane border right",
             "Alt+Shift+Right", "Ctrl+Cmd+Right", ""),
    Shortcut("pane-up", "Tabs and panes", "Move the pane border up",
             "Alt+Shift+Up", "Ctrl+Cmd+Up", ""),
    Shortcut("pane-down", "Tabs and panes", "Move the pane border down",
             "Alt+Shift+Down", "Ctrl+Cmd+Down", ""),
    Shortcut("pane-equal", "Tabs and panes", "Make all panes the same size",
             "Ctrl+Alt+E", "Ctrl+Cmd+E", ""),
    Shortcut("pane-swap", "Tabs and panes", "Swap with the next pane",
             "Ctrl+Alt+X", "Ctrl+Cmd+X", ""),
    Shortcut("pane-turn", "Tabs and panes", "Turn the layout",
             "Ctrl+Alt+R", "Ctrl+Cmd+R",
             "Side by side becomes one above the other."),
    Shortcut("pane-to-tab", "Tabs and panes", "Move the pane to a new tab",
             "Ctrl+Alt+N", "Ctrl+Cmd+N", "Its program goes on."),
    Shortcut("pane-to-next-tab", "Tabs and panes", "Move the pane to the next tab",
             "Ctrl+Alt+M", "Ctrl+Cmd+M", ""),
    Shortcut("next-tab", "Tabs and panes", "Next tab",
             "Ctrl+PageDown or Ctrl+Tab", "Cmd+Shift+] or Ctrl+Tab", ""),
    Shortcut("prev-tab", "Tabs and panes", "Previous tab",
             "Ctrl+PageUp or Ctrl+Shift+Tab", "Cmd+Shift+[ or Ctrl+Shift+Tab", ""),
    Shortcut("next-area", "Tabs and panes", "Go to the top row and back", "Ctrl+F6 or F6", "Cmd+F6 or F6", "F6 alone works when no program runs in the pane. Tab and arrows move there, Esc goes back."),
    Shortcut("tab-left", "Tabs and panes", "Move the tab to the left", "Ctrl+Shift+PageUp", "Cmd+Shift+Left", ""),
    Shortcut("tab-right", "Tabs and panes", "Move the tab to the right", "Ctrl+Shift+PageDown", "Cmd+Shift+Right", ""),
    Shortcut("rename-tab", "Tabs and panes", "Give the tab a name", "", "", "Or F2 on the tab in the top row."),
    Shortcut("goto-tab", "Tabs and panes", "Go to tab 1 to 9",
             "Alt+1..9", "Cmd+1..9 or Alt+1..9", ""),
    Shortcut("find-tab", "Tabs and panes", "Find a tab",
             "Ctrl+Alt+G", "Cmd+Shift+A",
             "By title, folder or running program."),
    Shortcut("reopen-tab", "Tabs and panes", "Reopen the last closed tab or pane",
             "Ctrl+Alt+U", "Cmd+Shift+T",
             "Folder and text, not the program."),
    Shortcut("tab-window", "Tabs and panes", "Move the tab to its own window",
             "Ctrl+Alt+W", "Ctrl+Cmd+W",
             "Or drag it out of the window."),
    Shortcut("tab-to-window", "Tabs and panes", "Move the tab to the next window",
             "Ctrl+Alt+J", "Ctrl+Cmd+J",
             "Or drag it onto the tabs there."),
    Shortcut("save-workspace", "Tabs and panes", "Save all windows as a workspace",
             "", "", "Open it again from the one bar."),
    Shortcut("cmd-prev", "Tabs and panes", "Jump to the command before",
             "Ctrl+Shift+Up", "Cmd+Up", ""),
    Shortcut("cmd-next", "Tabs and panes", "Jump to the next command",
             "Ctrl+Shift+Down", "Cmd+Down", ""),
    Shortcut("new-window", "Tabs and panes", "New window",
             "Ctrl+Shift+N", "Cmd+N", ""),
    Shortcut("profiles", "Tabs and panes", "Start a profile",
             "Ctrl+Alt+.", "Ctrl+Cmd+.",
             "Shell, folder, colours and more from config.json."),
    Shortcut("settings", "Start here", "Settings",
             "Ctrl+,", "Cmd+,", ""),
    Shortcut("update", "Start here", "Update Vaanam",
             "", "", "Asks GitHub for the newest version and installs it in a new tab."),
    Shortcut("complete", "Type-ahead and plain English",
             "List what can come next",
             "Ctrl+Space", "Ctrl+Space or Cmd+.",
             "Files, branches, sub-commands, hosts."),
    Shortcut("grab", "Copy, find, zoom", "Pick a text with letters",
             "Ctrl+Shift+R", "Cmd+J",
             "Links, paths, hashes, numbers. With Shift the text goes on the line."),
    Shortcut("copy-mode", "Copy, find, zoom", "Copy mode: select text with keys",
             "Ctrl+Alt+C", "Cmd+Shift+X",
             "Keys of vi or arrows; v selects, y copies, / searches, Esc leaves."),
    Shortcut("postcard", "Copy, find, zoom",
             "Postcard of the last command",
             "Ctrl+Alt+P", "Cmd+Shift+P",
             "Saved in Pictures and on the clipboard."),
    Shortcut("lens", "Copy, find, zoom",
             "Lens: the last output as a table",
             "Ctrl+Shift+Enter", "Cmd+Shift+L", ""),
    Shortcut("save-snippet", "Type-ahead and plain English",
             "Save the last command as a snippet",
             "", "", ""),
    Shortcut("ghost-accept", "Type-ahead and plain English",
             "Accept the grey suggestion",
             "Tab or Right or End", "",
             "Tab goes to the shell when no suggestion shows."),
    Shortcut("ghost-word", "Type-ahead and plain English",
             "Accept one word", "Ctrl+Right", "Alt+Right or Ctrl+Right", ""),
    Shortcut("ghost-hide", "Type-ahead and plain English",
             "Hide the suggestion", "Esc", "", ""),
    Shortcut("word-move", "Type-ahead and plain English",
             "Move one word left or right", "", "Alt+Left or Alt+Right", ""),
    Shortcut("line-move", "Type-ahead and plain English",
             "Go to the start or end of the line", "", "Cmd+Left or Cmd+Right", ""),
    Shortcut("word-delete", "Type-ahead and plain English",
             "Delete the word before the cursor", "", "Alt+Backspace", ""),
    Shortcut("line-delete", "Type-ahead and plain English",
             "Delete to the start of the line", "", "Cmd+Backspace",
             "Switch these keys off with \"mac_text_keys\": false."),
    Shortcut("plain-english", "Type-ahead and plain English",
             "Type a request in plain English", "", "",
             "Example: who is using port 8080. The grey text shows the command; Ctrl+Enter (Mac: Cmd+Enter) takes it."),
    Shortcut("resolve", "Type-ahead and plain English",
             "Take the command for your words",
             "Ctrl+Enter", "Cmd+Enter or Shift+Enter",
             "Nothing runs until you press Enter."),
    Shortcut("copy", "Copy, find, zoom", "Copy",
             "Ctrl+Shift+C", "Cmd+C or Ctrl+Shift+C", ""),
    Shortcut("copy-output", "Copy, find, zoom", "Copy the last output",
             "Ctrl+Shift+O", "Cmd+Shift+C", ""),
    Shortcut("peek", "Copy, find, zoom", "Peek at the last path",
             "Ctrl+Shift+I", "Cmd+Y", ""),
    Shortcut("paste", "Copy, find, zoom", "Paste",
             "Ctrl+Shift+V", "Cmd+V or Ctrl+Shift+V", ""),
    Shortcut("select-all", "Copy, find, zoom", "Select all",
             "Ctrl+Shift+A", "Cmd+A or Ctrl+Shift+A", ""),
    Shortcut("find", "Copy, find, zoom", "Find in scrollback",
             "Ctrl+Shift+F", "Cmd+F or Ctrl+Shift+F", ""),
    Shortcut("scrollback-pager", "Copy, find, zoom",
             "Open the scrollback in a pager",
             "Ctrl+Alt+S", "Ctrl+Cmd+S",
             "less, or the program in scrollback_command."),
    Shortcut("output-pager", "Copy, find, zoom",
             "Open the last output in a pager",
             "", "", ""),
    Shortcut("scrollback-save", "Copy, find, zoom",
             "Save the scrollback as a file",
             "", "", "Secrets are hidden."),
    Shortcut("scrollback-save-plain", "Copy, find, zoom",
             "Save the scrollback with secrets",
             "", "", ""),
    Shortcut("session-log", "Copy, find, zoom",
             "Session log of this tab on or off",
             "", "", "Text only, secrets are hidden."),
    Shortcut("open-link", "Copy, find, zoom", "Open a link",
             "Ctrl+Click", "Cmd+Click or Ctrl+Click", ""),
    Shortcut("zoom-in", "Copy, find, zoom", "Bigger text",
             "Ctrl++", "Cmd++ or Ctrl++", ""),
    Shortcut("zoom-out", "Copy, find, zoom", "Smaller text",
             "Ctrl+-", "Cmd+- or Ctrl+-", ""),
    Shortcut("zoom-reset", "Copy, find, zoom", "Normal text size",
             "Ctrl+0", "Cmd+0 or Ctrl+0", ""),
    Shortcut("next-sky", "Look", "Next sky",
             "Ctrl+Shift+Y", "", ""),
    Shortcut("kolam-day", "Look", "Kolam of the day",
             "Ctrl+Alt+O", "Cmd+Shift+O", "Your commands draw it, a new one each day."),
    Shortcut("kolam", "Look", "Kolam mode: living kolams",
             "Ctrl+Alt+K", "Cmd+Shift+K", "Press again to go back to your sky."),
    Shortcut("colours", "Look", "Text colours, with a live preview",
             "Ctrl+Alt+,", "Ctrl+Cmd+,",
             "The sky stays; only the text changes."),
    Shortcut("starmap", "Look", "Star map: the day in commands",
             "Ctrl+Shift+L", "Cmd+Shift+S", ""),
    Shortcut("toggle-hud", "Look", "Show or hide the side panel",
             "Ctrl+Shift+H", "", ""),
    Shortcut("zen", "Look", "Zen mode: only terminal and sky",
             "Ctrl+Shift+Z", "", ""),
    Shortcut("fullscreen", "Look", "Full screen",
             "F11", "Ctrl+Cmd+F or F11", ""),
    Shortcut("focus-start-15", "Focus mode", "Start a 15 minute sprint",
             "Ctrl+Shift+G", "",
             "Press again in a sprint to mark the step done."),
    Shortcut("focus-break", "Focus mode", "Break now / back to work",
             "Ctrl+Shift+K", "", "Only in focus mode."),
    Shortcut("focus-jot", "Focus mode", "Park a thought",
             "Ctrl+Shift+J", "", ""),
    Shortcut("ssh", "Remote and voice", "Connect to a host with SSH",
             "Ctrl+Shift+S", "", ""),
    Shortcut("teach-shell", "Remote and voice", "Teach this shell (ssh, box, sudo)",
             "Ctrl+Alt+A", "Ctrl+Cmd+A", "Writes one line; Enter loads it."),
    Shortcut("broadcast", "Remote and voice", "Type in all panes at once",
             "Ctrl+Shift+B", "", ""),
    Shortcut("voice", "Remote and voice", "Voice command",
             "Ctrl+Shift+M", "", "Esc cancels."),
    Shortcut("quit", "Remote and voice", "Quit",
             "", "Cmd+Q", ""),
)

_SHARED_KEYS = {frozenset(("ghost-word", "word-move"))}

_MODS = ("Ctrl", "Shift", "Alt", "Cmd", "Super", "Meta")
_MAC_MOD = {
    "Cmd": "\u2318",
    "Shift": "\u21e7",
    "Ctrl": "\u2303",
    "Alt": "\u2325",
}
_MAC_KEY = {
    "Esc": "esc",
    "Tab": "\u21e5",
    "Right": "\u2192",
    "Left": "\u2190",
    "Up": "\u2191",
    "Down": "\u2193",
    "Space": "Space",
    "Enter": "\u21a9",
    "Click": "Click",
    "Backspace": "\u232b",
}
_MAC_ORDER = ("Ctrl", "Alt", "Shift", "Cmd")


def _is_mac(mac=None) -> bool:
    if mac is not None:
        return bool(mac)
    try:
        from .platform import is_mac
        return bool(is_mac())
    except Exception:
        return False


def _raw_keys(sc: Shortcut, mac: bool) -> str:
    if mac and sc.mac_keys:
        return sc.mac_keys
    return sc.keys


def _split_alt(alt: str) -> list:
    mods = []
    rest = alt
    while True:
        matched = False
        for m in _MODS:
            prefix = m + "+"
            if rest.startswith(prefix):
                mods.append(m)
                rest = rest[len(prefix):]
                matched = True
                break
        if not matched:
            break
    return mods + [rest]


def _pretty_alt(alt: str, mac: bool) -> str:
    if not mac:
        return alt
    tokens = _split_alt(alt)
    mods = tokens[:-1]
    key = tokens[-1]
    ordered = [m for m in _MAC_ORDER if m in mods]
    out = "".join(_MAC_MOD.get(m, m) for m in ordered)
    out += _MAC_KEY.get(key, key)
    return out


def get(action_id: str):
    for sc in SHORTCUTS:
        if sc.id == action_id:
            return sc
    return None


def keys_for(action_id: str, mac=None) -> str:
    sc = get(action_id)
    if sc is None:
        return ""
    return _raw_keys(sc, _is_mac(mac))


def first_key(action_id: str, mac=None) -> str:
    k = keys_for(action_id, mac)
    if not k:
        return ""
    return k.split(" or ")[0]


def pretty(keys: str, mac=None) -> str:
    if not keys:
        return ""
    m = _is_mac(mac)
    return " or ".join(_pretty_alt(a, m) for a in keys.split(" or "))


def caps(keys: str, mac=None) -> list:
    if not keys:
        return []
    m = _is_mac(mac)
    result = []
    for alt in keys.split(" or "):
        tokens = _split_alt(alt)
        if m:
            mods = tokens[:-1]
            key = tokens[-1]
            ordered = [x for x in _MAC_ORDER if x in mods]
            row = [_MAC_MOD.get(x, x) for x in ordered]
            row.append(_MAC_KEY.get(key, key))
        else:
            row = tokens
        result.append(row)
    return result


def groups(mac=None) -> list:
    m = _is_mac(mac)
    out = []
    for g in GROUPS:
        rows = []
        for sc in SHORTCUTS:
            if sc.group != g:
                continue
            if sc.id == "plain-english" or _raw_keys(sc, m):
                rows.append(sc)
        if rows:
            out.append((g, rows))
    return out


def search(query: str, mac=None) -> list:
    m = _is_mac(mac)
    rows = [sc for _, lst in groups(m) for sc in lst]
    q = query.strip().lower()
    if not q:
        return rows
    words = q.split()
    found = []
    for sc in rows:
        hay = (sc.label + " " + sc.group + " " + _raw_keys(sc, m) + " "
               + sc.note + " " + sc.id).lower()
        if all(w in hay for w in words):
            found.append(sc)
    return found


def as_text(mac=None) -> str:
    m = _is_mac(mac)
    lines = []
    for g, rows in groups(m):
        lines.append(g)
        for sc in rows:
            k = pretty(_raw_keys(sc, m), m)
            if not k:
                k = "(no key)"
            line = "  " + sc.label.ljust(44) + k
            lines.append(line.rstrip())
            if sc.note:
                lines.append("      " + sc.note)
        lines.append("")
    while lines and lines[-1] == "":
        lines.pop()
    return "\n".join(lines)


def as_markdown(mac=None) -> str:
    m = _is_mac(mac)
    blocks = []
    for g, rows in groups(m):
        block = ["### " + g, "| Action | Keys |", "| --- | --- |"]
        for sc in rows:
            k = pretty(_raw_keys(sc, m), m)
            if not k:
                k = "(no key)"
            block.append("| " + sc.label + " | " + k + " |")
        blocks.append("\n".join(block))
    return "\n\n".join(blocks)


def hint_line(mac=None) -> str:
    if _is_mac(mac):
        return "\u2318/  \u00b7  SHORTCUTS      \u2318K  \u00b7  EVERYTHING ELSE"
    return "F1  \u00b7  SHORTCUTS      CTRL+SHIFT+P  \u00b7  EVERYTHING ELSE"


def tip_for(action_id: str, mac=None) -> str:
    sc = get(action_id)
    if sc is None:
        return ""
    k = first_key(action_id, mac)
    if not k:
        return ""
    return "Next time: " + pretty(k, mac) + "  \u00b7  " + sc.label


def check() -> list:
    problems = []
    seen_ids = set()
    for sc in SHORTCUTS:
        if sc.id in seen_ids:
            problems.append("duplicate id: " + sc.id)
        seen_ids.add(sc.id)
        if sc.group not in GROUPS:
            problems.append("unknown group: " + sc.group + " (" + sc.id + ")")
        if not sc.label:
            problems.append("empty label: " + sc.id)
        elif len(sc.label) > 34:
            problems.append("label too long: " + sc.id + " (" + str(len(sc.label)) + ")")
    for mac in (False, True):
        seen = {}
        for sc in SHORTCUTS:
            raw = _raw_keys(sc, mac)
            if not raw:
                continue
            for alt in raw.split(" or "):
                if alt in seen:
                    other = seen[alt]
                    if frozenset((sc.id, other)) in _SHARED_KEYS:
                        continue
                    problems.append(
                        "duplicate key on " + ("macOS" if mac else "Linux") + ": "
                        + alt + " in " + other + " and " + sc.id)
                else:
                    seen[alt] = sc.id
    return problems


if __name__ == "__main__":
    print(as_text())
    problems = check()
    if problems:
        print("keymap: " + str(len(problems)) + " problems")
        for p in problems:
            print("  " + p)
    else:
        print("keymap: OK, " + str(len(SHORTCUTS)) + " rows")
