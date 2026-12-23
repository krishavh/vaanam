"""Turn a short spoken sentence into an intent dict (pure standard library)."""

import difflib
import re

_NUM = {
    "zero": "0", "one": "1", "two": "2", "three": "3", "four": "4",
    "five": "5", "six": "6", "seven": "7", "eight": "8", "nine": "9",
    "ten": "10", "eleven": "11", "twelve": "12",
}

_FILLER = {
    "the", "a", "my", "of", "on", "please", "cluster", "clusters",
    "server", "servers", "host", "node", "up", "online", "alive",
    "doing", "status",
}

_SSH_FILLER = _FILLER | {"to", "into", "in", "me", "ssh", "connect", "login", "log"}

_PING_WORDS = ("ping", "pinged", "pinging", "pings", "bing", "pink", "pin",
               "check", "health", "status of", "how is", "how are")

_ALL_WORDS = {"all", "everything", "them", "every", "both"}

_HOMOPHONE_DIGITS = {
    "to": "2", "too": "2",
    "for": "4", "fore": "4",
    "won": "1",
    "ate": "8",
    "tree": "3",
}

_OTHER_VERBS = {
    "connect", "ssh", "open", "switch", "theme", "show", "list", "run",
    "explain", "close", "split", "new", "go", "what", "how", "why",
}


def normalize(text):
    """Lower case, strip punctuation, number words -> digits, collapse spaces."""
    s = (text or "").lower()
    s = re.sub(r"[^a-z0-9 ]+", " ", s)
    out = []
    for tok in s.split():
        out.append(_NUM.get(tok, tok))
    return " ".join(out).strip()


def _squash(s):
    return re.sub(r"[\s\-_.]+", "", s)


def best_match(spoken, names, cutoff=0.6):
    """Fuzzy match a spoken phrase against a list of names."""
    if not names:
        return None
    a = _squash(normalize(spoken))
    if not a:
        return None
    squashed = []
    for name in names:
        b = _squash(normalize(name))
        if not b:
            continue
        if a == b:
            return name
        squashed.append((name, b))

    # containment, longest wins
    best = None
    best_len = 0
    for name, b in squashed:
        if b in a and len(b) > best_len:
            best, best_len = name, len(b)
        elif len(a) >= 3 and a in b and len(a) > best_len:
            best, best_len = name, len(a)
    if best is not None:
        return best

    # similarity
    best = None
    best_ratio = 0.0
    for name, b in squashed:
        r = difflib.SequenceMatcher(None, a, b).ratio()
        if r >= cutoff and r > best_ratio:
            best, best_ratio = name, r
    return best


def _spoken_forms(text):
    """Return normalized variants with common speech-to-text name forms."""
    base = normalize(text)
    forms = [base]
    s = base
    s = re.sub(r"\braspberry pie\b", "rpi", s)
    s = re.sub(r"\braspberry pi\b", "rpi", s)
    s = re.sub(r"\br p i\b", "rpi", s)
    s = re.sub(r"\bpie\b", "pi", s)
    if s != base:
        forms.append(s)
    return forms


def _stem(name):
    """Return normalized name with trailing digits removed."""
    n = normalize(name)
    return re.sub(r"\d+$", "", n).strip()


def _homophone_variants(text, names):
    """Return normalized variants where a homophone after a stem is replaced by its digit."""
    base = normalize(text)
    forms = [base]
    stems = {_stem(n) for n in names if _stem(n)}
    if not stems:
        return forms
    tokens = base.split()
    out = []
    i = 0
    changed = False
    while i < len(tokens):
        tok = tokens[i]
        out.append(tok)
        if i + 1 < len(tokens) and tokens[i + 1] in _HOMOPHONE_DIGITS:
            matched = False
            for start in range(max(0, i - 3), i + 1):
                cand = " ".join(tokens[start:i + 1])
                if cand in stems:
                    matched = True
                    break
            if matched:
                out.append(_HOMOPHONE_DIGITS[tokens[i + 1]])
                changed = True
                i += 2
                continue
        i += 1
    if changed:
        forms.append(" ".join(out))
    return forms


def _match_name(spoken, names, cutoff=0.6):
    """Match a spoken name, preferring exact squashed matches over fuzzy ones."""
    if not names:
        return None
    forms = _spoken_forms(spoken)
    for form in forms:
        a = _squash(form)
        if not a:
            continue
        for name in names:
            b = _squash(normalize(name))
            if b and a == b:
                return name
    for form in forms:
        name = best_match(form, names, cutoff)
        if name is not None:
            return name
    return None


def _cluster_match(spoken, clusters):
    """Return (name, ambiguous) for a cluster mention, handling homophones and stems."""
    if not clusters:
        return None, False
    forms = _homophone_variants(spoken, clusters)
    for form in forms:
        a = _squash(form)
        if not a:
            continue
        for name in clusters:
            if _squash(normalize(name)) == a:
                return name, False
    base = normalize(spoken)
    stems = {}
    for name in clusters:
        st = _stem(name)
        if st:
            stems.setdefault(st, []).append(name)
    if base in stems:
        if len(stems[base]) > 1:
            return None, True
        return stems[base][0], False
    tokens = base.split()
    if len(tokens) >= 2 and tokens[-1] in _HOMOPHONE_DIGITS:
        stem_cand = " ".join(tokens[:-1])
        if stem_cand in stems:
            if len(stems[stem_cand]) > 1:
                return None, True
            return stems[stem_cand][0], False
    name = _match_name(spoken, clusters)
    if name is not None:
        if not re.search(r"\d", base):
            st = _stem(name)
            if st:
                same = [n for n in clusters if _stem(n) == st]
                if len(same) > 1:
                    return None, True
    return name, False


def _drop_filler(text, filler):
    return " ".join(w for w in text.split() if w not in filler)


def _ping_target(t):
    """Return (target_text, ping_word) or (None, None) when no ping word is present."""
    m = re.search(r"\bis\b(?P<rest>.*?)\bup\b", t)
    if m:
        return m.group("rest").strip(), "is"
    best = None
    for w in _PING_WORDS:
        m = re.search(r"\b" + re.escape(w) + r"\b", t)
        if m and (best is None or m.start() < best[0].start()
                  or (m.start() == best[0].start() and m.end() > best[0].end())):
            best = (m, w)
    if best is None:
        return None, None
    m, w = best
    return t[m.end():].strip(), w


def _theme_target(t, themes):
    if not themes:
        return None
    name = _match_name(t, themes, cutoff=0.75)
    if name is not None:
        return name
    for word in t.split():
        name = _match_name(word, themes, cutoff=0.75)
        if name is not None:
            return name
    return None


def _action(t):
    if re.search(r"\b(broadcast|type (in|to) all|all panes)\b", t):
        return "broadcast"
    if re.search(r"\b(open|show|connect( to)?) (all|every|the) (clusters?|servers?|nodes?|machines?)\b", t):
        return "cluster-grid"
    if re.search(r"^(status|system status|(cluster|clusters) status|how is (the|my) (system|machine|computer)( doing)?|give me (a|the) status)$", t):
        return "status"
    if re.search(r"\b(new|open|another) tab\b", t):
        return "new-tab"
    if re.search(r"\bclose( this| the)?( pane| tab| terminal| split)?$", t):
        return "close-pane"
    if (re.search(r"\b(split|blit|spit|slit) (to the )?(right|side|vertical\w*)\b", t)
            or re.search(r"\bside by side\b", t)):
        return "split-right"
    if re.search(r"\b(split|blit|spit|slit) (to the )?(down|below|bottom|under|horizontal\w*)\b", t):
        return "split-down"
    if re.search(r"\b(split|blit)\b", t):
        return "split-right"
    if re.search(r"\bnext tab\b", t):
        return "next-tab"
    if re.search(r"\b(previous|last|prior) tab\b", t):
        return "prev-tab"
    if re.search(r"\b(zen|focus|distraction free)\b( mode)?", t):
        return "zen"
    if re.search(r"\b(hud|side ?bar|side panel|dashboard|stats)\b", t):
        return "toggle-hud"
    if re.search(r"\bfull ?screen\b", t):
        return "fullscreen"
    if re.search(r"^(explain|what (does|did) (this|that) (mean|do)|what happened"
                 r"|why did (this|that|it) fail)", t):
        return "explain"
    if re.search(r"^(find|search) (in|the) (scroll ?back|output|history)", t):
        return "find"
    if re.search(r"\b(command )?palette\b", t):
        return "palette"
    if re.search(r"\b(zoom in|bigger|larger)\b", t):
        return "zoom-in"
    if re.search(r"\b(zoom out|smaller)\b", t):
        return "zoom-out"
    if re.search(r"^copy\b", t):
        return "copy"
    if re.search(r"^paste\b", t):
        return "paste"
    if re.search(r"^clear( the)?( screen| terminal)?$", t):
        return "clear"
    return None


def _focus_intent(t):
    """Return a focus intent dict when the phrase clearly asks for focus mode."""
    if re.match(r"^(start focus|focus mode|start a sprint|start sprint|start focus mode)$", t):
        return {"intent": "focus", "op": "start", "text": ""}
    m = re.match(r"^(?:i want to |i wanna |let s |lets |let us )?focus on (?P<goal>.+)$", t)
    if m:
        goal = m.group("goal").strip()
        if goal:
            return {"intent": "focus", "op": "start", "text": goal}
    if re.match(r"^(take a break|break time|i need a break|start a break)$", t):
        return {"intent": "focus", "op": "break", "text": ""}
    if re.match(r"^(skip break|skip the break|back to work)$", t):
        return {"intent": "focus", "op": "skip", "text": ""}
    if re.match(r"^(stop focus|end focus|stop focus mode|end focus mode)$", t):
        return {"intent": "focus", "op": "stop", "text": ""}
    if re.match(r"^(where was i|what was i doing|what was i working on)$", t):
        return {"intent": "focus", "op": "where", "text": ""}
    if re.match(r"^(step done|next step|done with that step)$", t):
        return {"intent": "focus", "op": "next", "text": ""}
    if t == "note to self":
        return None
    m = re.match(r"^note to self (?P<text>.+)$", t)
    if not m:
        m = re.match(r"^(?:note|remember|park|jot down) (?P<text>.+)$", t)
    if m:
        body = m.group("text").strip()
        if body:
            return {"intent": "focus", "op": "jot", "text": body}
    return None


def parse(text, clusters, hosts, themes):
    """Parse a spoken sentence into an intent dict."""
    t = normalize(text)
    if not t:
        return {"intent": "none"}

    # 0. focus mode phrases (before actions: "focus mode" would otherwise be zen)
    focus = _focus_intent(t)
    if focus is not None:
        return focus

    # 1. actions (broadcast, cluster-grid, status come before ping/ssh)
    action = _action(t)
    if action is not None:
        return {"intent": "action", "id": action}

    # 2. ping
    rest, ping_word = _ping_target(t)
    if ping_word is not None:
        cleaned = _drop_filler(rest, _FILLER)
        if not cleaned or cleaned in _ALL_WORDS:
            return {"intent": "ping", "target": "all"}
        name, ambiguous = _cluster_match(cleaned, clusters)
        if ambiguous:
            return {"intent": "ping", "target": "all"}
        if name is None:
            name = _match_name(cleaned, hosts)
        if name is not None:
            return {"intent": "ping", "target": name}
        first = t.split()[0] if t.split() else ""
        if first not in ("check", "how"):
            return {"intent": "ping", "target": "all"}
        # else fall through: it may be an ordinary question

    # 3. ssh
    m = re.match(r"^(connect|ssh|log ?in|login|go|jump|hop|open|shell)"
                 r"( me)?( in)?( to| into| on)? (?P<rest>.+)", t)
    if m:
        cleaned = _drop_filler(m.group("rest"), _SSH_FILLER)
        if cleaned:
            name = _match_name(cleaned, list(hosts) + list(clusters))
            if name is not None:
                return {"intent": "ssh", "target": name}

    # 4. theme
    if (re.search(r"\b(theme|sky|scene|backdrop)\b", t)
            or any(t == normalize(n) for n in themes)):
        name = _theme_target(t, themes)
        if name is not None:
            return {"intent": "theme", "target": name}
        if re.search(r"\b(next|another|change|different)\b", t):
            return {"intent": "theme", "target": "next"}

    # 4b. speech-to-text tolerant ping rules
    words = t.split()
    if words and len(words) <= 5 and words[0] not in _OTHER_VERBS:
        name, ambiguous = _cluster_match(t, clusters)
        if ambiguous:
            return {"intent": "ping", "target": "all"}
        if name is None and len(words) > 1:
            name, ambiguous = _cluster_match(" ".join(words[1:]), clusters)
            if ambiguous:
                return {"intent": "ping", "target": "all"}
        if name is None:
            cleaned = _drop_filler(t, _FILLER)
            if cleaned and cleaned != t:
                name, ambiguous = _cluster_match(cleaned, clusters)
                if ambiguous:
                    return {"intent": "ping", "target": "all"}
        if name is not None:
            return {"intent": "ping", "target": name}

    if (words and len(words) <= 4 and words[0] not in _OTHER_VERBS
            and re.search(r"\b(clusters|everything|everyone|all nodes|all machines)\b", t)):
        return {"intent": "ping", "target": "all"}

    # 5. ask
    s = (text or "").strip()
    if s.endswith("."):
        s = s[:-1].rstrip()
    return {"intent": "ask", "text": s}


if __name__ == "__main__":
    _clusters = ["nova1", "nova2", "tinypi"]
    _hosts = ["nas", "router"]
    _themes = ["ursid", "aurora", "nebula", "horizon", "abyss", "ember", "void",
               "mecha", "singularity", "monsoon", "kolam",
               "karthigai", "kurinji", "mullai", "marutham", "neithal",
               "paalai", "margazhi", "koodal", "vizha"]
    _cases = [
        "Connect to Nova Two.",
        "ping nova one",
        "is tiny pie up",
        "check the weather",
        "how is the cluster doing",
        "ssh nas",
        "switch to nebula theme",
        "next theme",
        "open a new tab",
        "close this pane",
        "split right",
        "split down",
        "side by side",
        "zen mode",
        "show the hud",
        "full screen",
        "explain this",
        "find in scrollback",
        "command palette",
        "zoom in",
        "zoom out",
        "copy",
        "paste",
        "clear screen",
        "what is the meaning of life",
    ]
    for _c in _cases:
        print("%s -> %s" % (_c, parse(_c, _clusters, _hosts, _themes)))
