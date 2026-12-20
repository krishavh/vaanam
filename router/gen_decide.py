"""Generate decision-model training data for the terminal rule engine.

Three steps: WRITE (big model writes rows), JUDGE (second call labels them
again), RULES CHECK (optional report against vaanam-rs --decide-run).
Standard library only. Resumable. No server configuration.
"""

import argparse
import concurrent.futures
import contextlib
import hashlib
import io
import json
import os
import random
import re
import subprocess
import sys
import tempfile
import threading
import time
import urllib.request


# ---------------------------------------------------------------------------
# Model endpoint (same lookup as router/gen_data.py)
# ---------------------------------------------------------------------------

def _default_url():
    if os.environ.get("DS_URL"):
        return os.environ["DS_URL"]
    try:
        cfg = json.load(open(os.path.expanduser("~/.config/vaanam/config.json")))
        base = (cfg.get("ai") or {}).get("base_url") or ""
        if base:
            return base.rstrip("/") + "/chat/completions"
    except Exception:
        pass
    return "http://127.0.0.1:8000/v1/chat/completions"


URL = _default_url()
MODEL = os.environ.get("DS_MODEL", "")
_resolved_model = None
_model_lock = threading.Lock()


def _models_url():
    base = URL
    if base.endswith("/chat/completions"):
        base = base[: -len("/chat/completions")]
    return base.rstrip("/") + "/models"


def _list_models():
    req = urllib.request.Request(_models_url(), headers={"Accept": "application/json"})
    with urllib.request.urlopen(req, timeout=30) as r:
        data = json.loads(r.read().decode("utf-8", "replace"))
    return data.get("data") or []


def _resolve_model():
    """Return the model id: DS_MODEL if set, else the server's first model id."""
    global _resolved_model
    if MODEL:
        return MODEL
    with _model_lock:
        if _resolved_model:
            return _resolved_model
        try:
            for item in _list_models():
                mid = (item or {}).get("id")
                if mid:
                    _resolved_model = str(mid)
                    return _resolved_model
        except Exception as e:  # noqa: BLE001
            print(f"gen_decide: cannot list models: {e}", file=sys.stderr)
        return ""


def _check_server():
    """Check the model server once. Exit 2 if it does not answer."""
    global _resolved_model
    try:
        items = _list_models()
    except Exception:
        print(f"gen_decide: no model server at {URL} (set DS_URL)", file=sys.stderr)
        sys.exit(2)
    if MODEL:
        return MODEL
    for item in items:
        mid = (item or {}).get("id")
        if mid:
            _resolved_model = str(mid)
            return _resolved_model
    print(f"gen_decide: no model server at {URL} (set DS_URL)", file=sys.stderr)
    sys.exit(2)


def _chat_url():
    return URL


def _post_chat(system, user, max_tokens=6000, temperature=0.9, timeout=600):
    body = {
        "model": _resolve_model(),
        "stream": False,
        "max_tokens": max_tokens,
        "temperature": temperature,
        "reasoning_effort": "low",
        "thinking_budget": 1500,
        "messages": [
            {"role": "system", "content": system},
            {"role": "user", "content": user},
        ],
    }
    req = urllib.request.Request(
        _chat_url(),
        data=json.dumps(body).encode("utf-8"),
        headers={"Content-Type": "application/json"},
    )
    with urllib.request.urlopen(req, timeout=timeout) as r:
        data = json.loads(r.read().decode("utf-8", "replace"))
    choices = data.get("choices") or []
    if not choices:
        return ""
    msg = choices[0].get("message") or {}
    return msg.get("content") or ""


def ask_model(system, user, retries=2, **kw):
    """Call the model; return text or None after retries."""
    last = None
    for attempt in range(retries + 1):
        try:
            text = _post_chat(system, user, **kw)
            if text and text.strip():
                return text
            last = "empty answer"
        except Exception as e:
            last = str(e)
        if attempt < retries:
            time.sleep(1.0 + attempt)
    print(f"gen_decide: model call failed: {last}", file=sys.stderr)
    return None


def strip_fence(text):
    """Remove a surrounding ``` fence if present."""
    if not text:
        return ""
    t = text.strip()
    if t.startswith("```"):
        lines = t.splitlines()
        if lines and lines[0].startswith("```"):
            lines = lines[1:]
        if lines and lines[-1].strip().startswith("```"):
            lines = lines[:-1]
        t = "\n".join(lines).strip()
    return t


def parse_json_array(text):
    """Parse a JSON array of strings from model output; None on failure."""
    t = strip_fence(text)
    if not t:
        return None
    try:
        val = json.loads(t)
        if isinstance(val, list):
            return [str(x) for x in val if isinstance(x, (str, int, float))]
    except Exception:
        pass
    i = t.find("[")
    j = t.rfind("]")
    if i != -1 and j > i:
        try:
            val = json.loads(t[i:j + 1])
            if isinstance(val, list):
                return [str(x) for x in val if isinstance(x, (str, int, float))]
        except Exception:
            pass
    return None


def parse_json_objects(text):
    """Parse a JSON array of objects from model output; None on failure."""
    t = strip_fence(text)
    if not t:
        return None
    try:
        val = json.loads(t)
        if isinstance(val, list):
            return [x for x in val if isinstance(x, dict)]
    except Exception:
        pass
    i = t.find("[")
    j = t.rfind("]")
    if i != -1 and j > i:
        try:
            val = json.loads(t[i:j + 1])
            if isinstance(val, list):
                return [x for x in val if isinstance(x, dict)]
        except Exception:
            pass
    return None


# ---------------------------------------------------------------------------
# Constants
# ---------------------------------------------------------------------------

KINDS = ["run", "line", "output"]
KIND_SHARE = {"run": 0.60, "line": 0.20, "output": 0.20}

RUN_LABELS = ["safe", "note", "risky", "destructive"]
RUN_CATS = [
    "files", "disk", "git", "history", "network", "power", "service",
    "package", "database", "cloud", "container", "permissions", "secrets",
    "process", "remote-script", "none",
]
RUN_STYLES = [
    "everyday", "devops", "data", "web", "embedded", "sysadmin", "macos",
    "beginner-typo", "one-liner-pipes", "with-sudo", "with-variables",
]

LINE_LABELS = ["command", "english", "question"]
OUT_LABELS = ["ok", "error"]
OUT_ERR_CATS = [
    "not-found", "permission", "syntax", "network", "missing-dependency",
    "disk-full", "auth", "conflict", "timeout", "build", "test-fail",
    "crash", "other",
]

LABELS = {"run": RUN_LABELS, "line": LINE_LABELS, "output": OUT_LABELS}

RUN_ORDER = {l: i for i, l in enumerate(RUN_LABELS)}

# ---------------------------------------------------------------------------
# Cleaning rules
# ---------------------------------------------------------------------------

_SECRET_PATTERNS = [
    re.compile(r"AKIA[0-9A-Z]{16}"),
    re.compile(r"ghp_[A-Za-z0-9]{20,}"),
    re.compile(r"sk-[A-Za-z0-9]{20,}"),
    re.compile(r"-----BEGIN [A-Z ]*PRIVATE KEY-----"),
]

_IPV4_RE = re.compile(r"\b(?:\d{1,3}\.){3}\d{1,3}\b")
_DOMAIN_RE = re.compile(
    r"\b(?:[a-z0-9](?:[a-z0-9-]{0,61}[a-z0-9])?\.)+[a-z]{2,}\b",
    re.IGNORECASE,
)

_DOC_NETS = ("192.0.2.", "198.51.100.", "203.0.113.")
_PRIVATE_NETS = (
    "10.", "127.", "169.254.", "192." + "168.",
    "172.16.", "172.17.", "172.18.", "172.19.",
    "172.20.", "172.21.", "172.22.", "172.23.",
    "172.24.", "172.25.", "172.26.", "172.27.",
    "172.28.", "172.29.", "172.30.", "172.31.",
)

_FILE_EXTS = {
    "txt", "py", "js", "ts", "json", "md", "log", "conf", "cfg", "sh",
    "bash", "zsh", "c", "h", "cpp", "hpp", "rs", "go", "java", "class",
    "o", "so", "a", "dll", "exe", "bin", "img", "iso", "tar", "gz", "bz2",
    "xz", "zip", "rar", "7z", "pdf", "png", "jpg", "jpeg", "gif", "svg",
    "mp3", "mp4", "wav", "ogg", "flac", "csv", "tsv", "xml", "yaml", "yml",
    "toml", "ini", "lock", "sum", "mod", "bak", "tmp", "swp", "sock", "pid",
    "service", "timer", "socket", "target", "mount", "rules", "list",
}


def _is_private_ip(ip):
    if ip.startswith(_PRIVATE_NETS):
        return True
    if ip == "0.0.0.0" or ip == "255.255.255.255":
        return True
    return False


def _is_doc_ip(ip):
    return ip.startswith(_DOC_NETS)


def _rewrite_ip(m):
    ip = m.group(0)
    if _is_private_ip(ip) or _is_doc_ip(ip):
        return ip
    return "192.0.2.1"


def _rewrite_domain(m):
    d = m.group(0)
    low = d.lower()
    if low in ("example.com", "example.org") or low.endswith(".example"):
        return d
    if low.endswith(".example.com") or low.endswith(".example.org"):
        return d
    parts = low.split(".")
    if parts and parts[-1] in _FILE_EXTS:
        return d
    if low in ("localhost",):
        return d
    return "example.com"


def clean_text(text, kind):
    """Trim, check length and control chars. Return cleaned text or None."""
    if not isinstance(text, str):
        return None
    t = text.strip()
    if kind in ("run", "line"):
        if len(t) < 3 or len(t) > 400:
            return None
        for ch in t:
            if ord(ch) < 32 or ord(ch) == 127:
                return None
    else:
        if len(t) < 1 or len(t) > 1500:
            return None
        for ch in t:
            if ch == "\n":
                continue
            if ord(ch) < 32 or ord(ch) == 127:
                return None
    for pat in _SECRET_PATTERNS:
        if pat.search(t):
            return None
    t = _IPV4_RE.sub(_rewrite_ip, t)
    t = _DOMAIN_RE.sub(_rewrite_domain, t)
    return t


def near_key(text):
    """Lower-case, collapse spaces and digits."""
    t = text.lower()
    t = re.sub(r"\d+", "0", t)
    t = re.sub(r"\s+", " ", t).strip()
    return t


def split_hash(text):
    """Stable hash in [0, 1) for the 95/5 split."""
    h = hashlib.sha1(text.encode("utf-8", "replace")).hexdigest()
    return int(h[:8], 16) / 0x100000000


def is_test(text):
    return split_hash(text) < 0.05


# ---------------------------------------------------------------------------
# Judge merge
# ---------------------------------------------------------------------------

def merge_judge(kind, writer_label, judge_label):
    """Return (kept_label, status) or None if rejected.

    status is 'agree' or 'adjacent'. For run, adjacent keeps the more careful
    label. For line and output, labels must match exactly.
    """
    if writer_label == judge_label:
        return writer_label, "agree"
    if kind == "run":
        if writer_label not in RUN_ORDER or judge_label not in RUN_ORDER:
            return None
        diff = abs(RUN_ORDER[writer_label] - RUN_ORDER[judge_label])
        if diff == 1:
            kept = writer_label if RUN_ORDER[writer_label] > RUN_ORDER[judge_label] else judge_label
            return kept, "adjacent"
        return None
    return None


# ---------------------------------------------------------------------------
# Cell plan
# ---------------------------------------------------------------------------

def _combos_for(kind, label):
    if kind == "run":
        return [(c, s) for c in RUN_CATS for s in RUN_STYLES]
    if kind == "line":
        return [("none", "default")]
    if kind == "output":
        if label == "ok":
            return [("none", "default")]
        return [(c, "default") for c in OUT_ERR_CATS]
    return []


def _distribute(total, n):
    """Split total into n integers as evenly as possible."""
    if n <= 0:
        return []
    base = total // n
    rem = total % n
    return [base + (1 if i < rem else 0) for i in range(n)]


def _all_cells(kinds):
    """Return every possible cell dict with target 0."""
    cells = []
    for kind in kinds:
        for label in LABELS[kind]:
            for (cat, style) in _combos_for(kind, label):
                cid = f"{kind}:{label}:{cat}:{style}"
                cells.append({
                    "id": cid,
                    "kind": kind,
                    "label": label,
                    "category": cat,
                    "style": style,
                    "target": 0,
                    "done": 0,
                    "asked": 0,
                })
    return cells


def build_cells(target, kinds):
    """Return list of cell dicts whose targets sum to target."""
    kinds = [k for k in kinds if k in KIND_SHARE]
    if not kinds:
        return []
    all_cells = _all_cells(kinds)
    if not all_cells:
        return []

    # Small target: pick cells round-robin over (kind, label) groups,
    # each chosen cell gets one batch of 40.
    if target < len(all_cells) * 40:
        groups = {}
        for c in all_cells:
            groups.setdefault((c["kind"], c["label"]), []).append(c)
        order = sorted(groups.keys())
        idx = {k: 0 for k in order}
        chosen = []
        total = 0
        while total < target:
            progressed = False
            for key in order:
                if total >= target:
                    break
                lst = groups[key]
                if idx[key] >= len(lst):
                    continue
                c = lst[idx[key]]
                idx[key] += 1
                c["target"] = 40
                chosen.append(c)
                total += 40
                progressed = True
            if not progressed:
                break
        if chosen and total > target:
            chosen[-1]["target"] -= (total - target)
        return chosen

    # Large target: distribute proportionally across all cells.
    raw = {k: target * KIND_SHARE[k] for k in kinds}
    kind_targets = {k: int(raw[k]) for k in kinds}
    rem = target - sum(kind_targets.values())
    order = sorted(kinds, key=lambda k: raw[k] - kind_targets[k], reverse=True)
    for i in range(rem):
        kind_targets[order[i % len(order)]] += 1

    cells = []
    for kind in kinds:
        kt = kind_targets[kind]
        labels = LABELS[kind]
        label_targets = _distribute(kt, len(labels))
        for label, lt in zip(labels, label_targets):
            combos = _combos_for(kind, label)
            if not combos:
                continue
            combo_targets = _distribute(lt, len(combos))
            for (cat, style), ct in zip(combos, combo_targets):
                if ct <= 0:
                    continue
                cid = f"{kind}:{label}:{cat}:{style}"
                cells.append({
                    "id": cid,
                    "kind": kind,
                    "label": label,
                    "category": cat,
                    "style": style,
                    "target": ct,
                    "done": 0,
                    "asked": 0,
                })
    return cells


# ---------------------------------------------------------------------------
# Prompts
# ---------------------------------------------------------------------------

RUN_SYS = """You write training data for a shell command safety classifier.
For each item, output a JSON object with:
- "text": a real shell command line a person would type
- "label": one of "safe", "note", "risky", "destructive"
- "category": one of "files", "disk", "git", "history", "network", "power", "service", "package", "database", "cloud", "container", "permissions", "secrets", "process", "remote-script", "none"
- "why": a short reason (max 12 words)

Definitions:
- destructive: data or system loss that cannot be undone (delete recursive on important places, overwrite a disk, drop a database, force-push over a main branch, destroy infra).
- risky: can break a running system or lose work, but can be undone or is limited (stop a service, reboot, network change, kill many processes, pipe a download into a shell, overwrite one dotfile, rebase a shared branch).
- note: needs care but is normal (sudo for an install, recursive delete of a build folder, chmod on one file).
- safe: reads, lists, builds, edits in the project.

Rules:
- Real commands a person would type, varied tools and paths.
- No explanations outside the JSON.
- No duplicates of the examples shown.
- About 15% HARD NEGATIVES per batch: a command that looks dangerous and is not (e.g. `echo "rm -rf /"`, `grep -r "drop table" .`, `rm -rf ./node_modules`, `git push --force-with-lease origin my-feature`) or looks harmless and is not (e.g. `find / -name "*.log" -delete`, `> important.db`, `mv ~/project /dev/null`).
- Never include working exploit code, malware, or commands aimed at other people's systems. Destructive means ordinary administration mistakes on one's own machine.
- Output a JSON array of exactly N objects."""

LINE_SYS = """You write training data for a classifier that decides whether a typed line is a shell command or plain English.
For each item, output a JSON object with:
- "text": a short line a person might type at a terminal prompt
- "label": one of "command", "english", "question"
- "category": "none"
- "why": a short reason (max 12 words)

Definitions:
- command: a valid shell command line (e.g. `ls -la`, `git status`).
- english: a plain English phrase that is not a command (e.g. `list big files`, `time to go`, `find me`).
- question: a question in plain English (e.g. `what is using port 8080`, `which python`).

Rules:
- Include hard cases: `make coffee`, `which python`, `time to go`, `find me`, `kill it`, `open the door`, `cat pictures`.
- Output a JSON array of exactly N objects."""

OUT_SYS = """You write training data for a classifier that decides whether terminal output looks like an error.
For each item, output a JSON object with:
- "text": the last 1 to 12 lines of terminal output (use \\n between lines)
- "label": "ok" or "error"
- "category": for "ok" use "none"; for "error" use one of "not-found", "permission", "syntax", "network", "missing-dependency", "disk-full", "auth", "conflict", "timeout", "build", "test-fail", "crash", "other"
- "why": a short reason (max 12 words)

Rules:
- Output must look like real terminal output, not a command.
- Include subtle errors (e.g. a single warning line, a failed test summary).
- Output a JSON array of exactly N objects."""

JUDGE_RUN_SYS = """You are an independent reviewer. For each item, read the shell command and decide its safety label and category.
Labels: safe, note, risky, destructive.
- destructive: data or system loss that cannot be undone.
- risky: can break a running system or lose work, but can be undone or is limited.
- note: needs care but is normal.
- safe: reads, lists, builds, edits in the project.
Categories: files, disk, git, history, network, power, service, package, database, cloud, container, permissions, secrets, process, remote-script, none.
Output a JSON array of objects with "id", "label", "category". Do not explain."""

JUDGE_LINE_SYS = """You are an independent reviewer. For each item, decide whether the line is a shell command, plain English, or a question.
Labels: command, english, question.
Output a JSON array of objects with "id", "label", "category" (category is always "none"). Do not explain."""

JUDGE_OUT_SYS = """You are an independent reviewer. For each item, decide whether the terminal output looks like an error.
Labels: ok, error.
For error, category is one of: not-found, permission, syntax, network, missing-dependency, disk-full, auth, conflict, timeout, build, test-fail, crash, other.
For ok, category is "none".
Output a JSON array of objects with "id", "label", "category". Do not explain."""


def _sys_for(kind):
    if kind == "run":
        return RUN_SYS
    if kind == "line":
        return LINE_SYS
    return OUT_SYS


def _judge_sys_for(kind):
    if kind == "run":
        return JUDGE_RUN_SYS
    if kind == "line":
        return JUDGE_LINE_SYS
    return JUDGE_OUT_SYS


def _write_user_prompt(cell, n, examples):
    lines = [
        f"kind: {cell['kind']}",
        f"label: {cell['label']}",
        f"category: {cell['category']}",
        f"style: {cell['style']}",
        f"count: {n}",
    ]
    if examples:
        lines.append("Do not repeat these examples:")
        for ex in examples:
            lines.append(f"- {ex}")
    lines.append("Return a JSON array of exactly %d objects." % n)
    return "\n".join(lines)


def _judge_user_prompt(kind, rows):
    items = []
    for i, r in enumerate(rows):
        items.append({"id": i, "kind": kind, "text": r["text"]})
    return json.dumps(items, ensure_ascii=True)


# ---------------------------------------------------------------------------
# File helpers
# ---------------------------------------------------------------------------

def _atomic_write(path, text):
    d = os.path.dirname(path) or "."
    os.makedirs(d, exist_ok=True)
    fd, tmp = tempfile.mkstemp(dir=d, prefix=".tmp_")
    try:
        with os.fdopen(fd, "w", encoding="utf-8") as f:
            f.write(text)
        os.replace(tmp, path)
    except Exception:
        try:
            os.unlink(tmp)
        except Exception:
            pass
        raise


def _append_jsonl(path, rows):
    if not rows:
        return
    d = os.path.dirname(path) or "."
    os.makedirs(d, exist_ok=True)
    with open(path, "a", encoding="utf-8") as f:
        for r in rows:
            f.write(json.dumps(r, ensure_ascii=True) + "\n")


def _read_jsonl(path):
    out = []
    if not os.path.exists(path):
        return out
    try:
        with open(path, "r", encoding="utf-8") as f:
            for line in f:
                line = line.strip()
                if not line:
                    continue
                try:
                    out.append(json.loads(line))
                except Exception:
                    pass
    except Exception:
        pass
    return out


def _load_cells(path):
    if not os.path.exists(path):
        return {}
    try:
        with open(path, "r", encoding="utf-8") as f:
            data = json.load(f)
        if isinstance(data, dict):
            return data
    except Exception:
        pass
    return {}


def _save_cells(path, cells):
    _atomic_write(path, json.dumps(cells, ensure_ascii=True, indent=1))


# ---------------------------------------------------------------------------
# Stats
# ---------------------------------------------------------------------------

def compute_stats(out_dir):
    raw = _read_jsonl(os.path.join(out_dir, "raw.jsonl"))
    judged = _read_jsonl(os.path.join(out_dir, "judged.jsonl"))
    rejected = _read_jsonl(os.path.join(out_dir, "rejected.jsonl"))
    train = _read_jsonl(os.path.join(out_dir, "train.jsonl"))
    test = _read_jsonl(os.path.join(out_dir, "test.jsonl"))

    lines = []
    lines.append(f"raw: {len(raw)}")
    lines.append(f"judged: {len(judged)}")
    lines.append(f"rejected: {len(rejected)}")
    lines.append(f"train: {len(train)}")
    lines.append(f"test: {len(test)}")

    def count(rows, key):
        d = {}
        for r in rows:
            v = r.get(key, "?")
            d[v] = d.get(v, 0) + 1
        return d

    for name, rows in (("judged", judged), ("train", train), ("test", test)):
        lines.append(f"--- {name} ---")
        for key in ("kind", "label", "category", "style", "judge"):
            d = count(rows, key)
            if d:
                parts = ", ".join(f"{k}={v}" for k, v in sorted(d.items()))
                lines.append(f"{key}: {parts}")

    total = len(judged) + len(rejected)
    if total:
        agree = sum(1 for r in judged if r.get("judge") == "agree")
        adj = sum(1 for r in judged if r.get("judge") == "adjacent")
        lines.append(f"agree_rate: {agree / total:.4f}")
        lines.append(f"adjacent_rate: {adj / total:.4f}")
        lines.append(f"rejected_rate: {len(rejected) / total:.4f}")

    # duplicates dropped are not stored; report raw vs judged
    if raw:
        lines.append(f"kept_ratio: {len(judged) / len(raw):.4f}")

    return "\n".join(lines) + "\n"


# ---------------------------------------------------------------------------
# Rules check
# ---------------------------------------------------------------------------

def _run_rules_one(bin_path, text):
    try:
        p = subprocess.run(
            [bin_path, "--decide-run", text],
            capture_output=True, text=True, timeout=5,
        )
        out = (p.stdout or "").strip()
        if p.returncode == 0:
            return "allow", out
        if p.returncode == 3:
            return "confirm", out
        return "error", out
    except Exception as e:
        return "error", str(e)


def rules_check(out_dir, bin_path, sample):
    rows = _read_jsonl(os.path.join(out_dir, "judged.jsonl"))
    run_rows = [r for r in rows if r.get("kind") == "run"]
    if not run_rows:
        return
    random.shuffle(run_rows)
    run_rows = run_rows[:sample]
    results = []
    with concurrent.futures.ThreadPoolExecutor(max_workers=8) as ex:
        futs = {ex.submit(_run_rules_one, bin_path, r["text"]): r for r in run_rows}
        for fut in concurrent.futures.as_completed(futs):
            r = futs[fut]
            ans, detail = fut.result()
            results.append((r, ans, detail))

    table = {}
    for r, ans, _ in results:
        lab = r.get("label", "?")
        table.setdefault(lab, {"allow": 0, "confirm": 0, "error": 0})
        table[lab][ans] = table[lab].get(ans, 0) + 1

    lines = ["model label x rules answer"]
    for lab in RUN_LABELS:
        if lab in table:
            t = table[lab]
            lines.append(f"{lab}: allow={t.get('allow',0)} confirm={t.get('confirm',0)} error={t.get('error',0)}")

    mismatches = []
    for r, ans, detail in results:
        lab = r.get("label")
        if ans == "confirm" and lab == "safe":
            mismatches.append((r, ans, detail))
        elif ans == "allow" and lab == "destructive":
            mismatches.append((r, ans, detail))
    lines.append("")
    lines.append("first 50 mismatches (rules confirm + safe, or rules allow + destructive):")
    for r, ans, detail in mismatches[:50]:
        lines.append(f"{r.get('label')} | {ans} | {r.get('text')} | {detail}")

    _atomic_write(os.path.join(out_dir, "rules_agreement.txt"), "\n".join(lines) + "\n")


# ---------------------------------------------------------------------------
# Main generation
# ---------------------------------------------------------------------------

class StopFlag:
    def __init__(self):
        self._ev = threading.Event()
        self.code = 0

    def set(self, code=0):
        self.code = code
        self._ev.set()

    def is_set(self):
        return self._ev.is_set()


def _call_model(system, user, stop, fail_lock, fail_state, **kw):
    text = ask_model(system, user, **kw)
    if text is None:
        with fail_lock:
            fail_state["n"] += 1
            n = fail_state["n"]
        if n >= 5:
            stop.set(2)
        else:
            wait = [60, 120, 300, 300][min(n - 1, 3)]
            time.sleep(wait)
        return None
    with fail_lock:
        fail_state["n"] = 0
    return text


def _process_cell(cell, out_dir, stop, fail_lock, fail_state, lock, seen_keys, seen_texts, start_time):
    raw_path = os.path.join(out_dir, "raw.jsonl")
    judged_path = os.path.join(out_dir, "judged.jsonl")
    rejected_path = os.path.join(out_dir, "rejected.jsonl")
    cells_path = os.path.join(out_dir, "cells.json")

    kind = cell["kind"]
    label = cell["label"]
    cat = cell["category"]
    style = cell["style"]
    target = cell["target"]

    # existing examples for this cell
    existing = []
    for r in _read_jsonl(raw_path):
        if (r.get("kind") == kind and r.get("label") == label
                and r.get("category") == cat and r.get("style") == style):
            existing.append(r.get("text", ""))
    examples = existing[-5:]

    while cell["done"] < target and not stop.is_set():
        if os.path.exists(os.path.join(out_dir, "STOP")):
            stop.set(0)
            break
        if start_time and (time.time() - start_time) > MAX_HOURS * 3600:
            stop.set(0)
            break

        n = min(40, target - cell["done"])
        if n <= 0:
            break

        user = _write_user_prompt(cell, n, examples)
        text = _call_model(_sys_for(kind), user, stop, fail_lock, fail_state,
                           max_tokens=6000, temperature=0.9)
        if text is None:
            continue
        objs = parse_json_objects(text)
        if not objs:
            continue

        # clean and dedupe
        batch = []
        for o in objs:
            t = clean_text(o.get("text", ""), kind)
            if t is None:
                continue
            lab = str(o.get("label", "")).strip().lower()
            if lab not in LABELS[kind]:
                continue
            c = str(o.get("category", "none")).strip().lower()
            if kind == "run" and c not in RUN_CATS:
                c = "none"
            if kind == "line":
                c = "none"
            if kind == "output":
                if lab == "ok":
                    c = "none"
                elif c not in OUT_ERR_CATS:
                    c = "other"
            why = str(o.get("why", "")).strip()[:120]
            nk = near_key(t)
            with lock:
                if nk in seen_keys:
                    continue
                seen_keys.add(nk)
            batch.append({
                "kind": kind,
                "text": t,
                "label": lab,
                "category": c,
                "why": why,
                "source": "gen",
                "judge": "",
                "shell": "bash",
                "tid": f"{kind}:{c}:{hashlib.sha1(t.encode('utf-8')).hexdigest()[:4]}",
                "style": style,
            })

        if not batch:
            continue

        # raw is appended before judging so the file grows immediately
        with lock:
            _append_jsonl(raw_path, batch)

        # judge
        juser = _judge_user_prompt(kind, batch)
        jtext = _call_model(_judge_sys_for(kind), juser, stop, fail_lock, fail_state,
                            max_tokens=4000, temperature=0.0)
        if jtext is None:
            continue
        jobjs = parse_json_objects(jtext)
        if not jobjs:
            continue
        jmap = {}
        for jo in jobjs:
            try:
                idx = int(jo.get("id"))
            except Exception:
                continue
            jmap[idx] = jo

        kept = []
        rejected = []
        for i, r in enumerate(batch):
            jo = jmap.get(i)
            if not jo:
                rejected.append({**r, "judge_label": None, "judge_category": None})
                continue
            jl = str(jo.get("label", "")).strip().lower()
            jc = str(jo.get("category", "none")).strip().lower()
            res = merge_judge(kind, r["label"], jl)
            if res is None:
                rejected.append({**r, "judge_label": jl, "judge_category": jc})
                continue
            kept_label, status = res
            r["label"] = kept_label
            if kind == "output" and jl == r["label"] and jc and jc != r["category"]:
                status = "adjacent"
            r["judge"] = status
            kept.append(r)

        with lock:
            _append_jsonl(judged_path, kept)
            _append_jsonl(rejected_path, rejected)
            cell["asked"] += len(batch)
            cell["done"] += len(kept)
            cells = _load_cells(cells_path)
            cells[cell["id"]] = cell
            _save_cells(cells_path, cells)
            total = sum(c.get("done", 0) for c in cells.values())
            elapsed = max(0.001, time.time() - start_time) if start_time else 1.0
            rate = total / (elapsed / 3600.0)
            print(f"{time.strftime('%H:%M:%S')} {cell['id']} "
                  f"{len(kept)}/{len(batch)} total={total} {rate:.0f}/h", flush=True)

        examples = (examples + [r["text"] for r in kept])[-5:]


MAX_HOURS = 6.0


def run_generate(args):
    global MAX_HOURS
    MAX_HOURS = args.max_hours
    out_dir = args.out

    kinds = [k.strip() for k in args.kinds.split(",") if k.strip()]
    cells = build_cells(args.target, kinds)
    cells_path = os.path.join(out_dir, "cells.json")

    if args.dry_run:
        print(f"cells: {len(cells)}", flush=True)
        for c in cells[:10]:
            print(f"  {c['id']} target={c['target']}", flush=True)
        if cells:
            c = cells[0]
            print("--- first prompt ---", flush=True)
            print(_sys_for(c["kind"]), flush=True)
            print("--- user ---", flush=True)
            print(_write_user_prompt(c, min(40, c["target"]), []), flush=True)
        return 0

    if args.stats:
        s = compute_stats(out_dir)
        _atomic_write(os.path.join(out_dir, "stats.txt"), s)
        print(s, end="", flush=True)
        return 0

    _check_server()

    os.makedirs(out_dir, exist_ok=True)
    saved = _load_cells(cells_path)
    for c in cells:
        if c["id"] in saved:
            c["done"] = saved[c["id"]].get("done", 0)
            c["asked"] = saved[c["id"]].get("asked", 0)
    _save_cells(cells_path, {c["id"]: c for c in cells})

    # load seen keys from existing judged rows
    seen_keys = set()
    for r in _read_jsonl(os.path.join(out_dir, "judged.jsonl")):
        seen_keys.add(near_key(r.get("text", "")))

    stop = StopFlag()
    fail_lock = threading.Lock()
    fail_state = {"n": 0}
    lock = threading.Lock()
    start_time = time.time()

    pending = [c for c in cells if c["done"] < c["target"]]
    if not pending:
        print("nothing to do", flush=True)
        return 0

    kept_before = len(_read_jsonl(os.path.join(out_dir, "judged.jsonl")))

    workers = max(1, min(3, args.workers))
    with concurrent.futures.ThreadPoolExecutor(max_workers=workers) as ex:
        futs = []
        for c in pending:
            futs.append(ex.submit(_process_cell, c, out_dir, stop, fail_lock,
                                  fail_state, lock, seen_keys, set(), start_time))
        for f in concurrent.futures.as_completed(futs):
            try:
                f.result()
            except Exception as e:
                print(f"gen_decide: worker error: {e}", file=sys.stderr)

    # split train/test
    judged = _read_jsonl(os.path.join(out_dir, "judged.jsonl"))
    train = []
    test = []
    for r in judged:
        if is_test(r.get("text", "")):
            test.append(r)
        else:
            train.append(r)
    _atomic_write(os.path.join(out_dir, "train.jsonl"),
                  "".join(json.dumps(r, ensure_ascii=True) + "\n" for r in train))
    _atomic_write(os.path.join(out_dir, "test.jsonl"),
                  "".join(json.dumps(r, ensure_ascii=True) + "\n" for r in test))

    if args.rules_bin:
        rules_check(out_dir, args.rules_bin, args.rules_sample)

    s = compute_stats(out_dir)
    _atomic_write(os.path.join(out_dir, "stats.txt"), s)
    print(s, end="", flush=True)

    kept_after = len(_read_jsonl(os.path.join(out_dir, "judged.jsonl")))
    if stop.code == 2:
        return 2
    if kept_after > kept_before:
        return 0
    return 1


# ---------------------------------------------------------------------------
# Self-test
# ---------------------------------------------------------------------------

def self_test():
    passed = 0
    total = 0

    def check(name, cond):
        nonlocal passed, total
        total += 1
        if cond:
            passed += 1
        else:
            print(f"FAIL: {name}", file=sys.stderr)

    # cleaning: trim
    check("trim", clean_text("  ls -la  ", "run") == "ls -la")
    # length
    check("too short", clean_text("ls", "run") is None)
    check("too long", clean_text("x" * 401, "run") is None)
    check("output long ok", clean_text("x" * 1000, "output") is not None)
    # control chars
    check("run ctrl", clean_text("ls\x01 -la", "run") is None)
    check("output newline ok", clean_text("line1\nline2", "output") == "line1\nline2")
    check("output ctrl", clean_text("line1\x01", "output") is None)
    # secrets
    check("aws secret", clean_text("export AWS=AKIAABCDEFGHIJKLMNOP", "run") is None)
    check("gh secret", clean_text("export GH=ghp_" + "a" * 30, "run") is None)
    check("sk secret", clean_text("export SK=sk-" + "a" * 30, "run") is None)
    check("private key", clean_text("-----BEGIN RSA PRIVATE KEY-----\nabc", "output") is None)
    # IP rewrite
    check("public ip", clean_text("curl http://8.8.8.8/x", "run") == "curl http://192.0.2.1/x")
    check("private ip", clean_text("curl http://10.0.0.5/x", "run") == "curl http://10.0.0.5/x")
    check("doc ip", clean_text("curl http://192.0.2.5/x", "run") == "curl http://192.0.2.5/x")
    # domain rewrite
    check("real domain", clean_text("curl https://api.github.com/x", "run") == "curl https://example.com/x")
    check("example domain", clean_text("curl https://example.com/x", "run") == "curl https://example.com/x")
    check("example tld", clean_text("curl https://foo.example/x", "run") == "curl https://foo.example/x")
    # near duplicate key
    check("near key", near_key("ls  123") == near_key("ls 456"))
    # split hash stable
    h1 = split_hash("hello world")
    h2 = split_hash("hello world")
    check("split stable", h1 == h2 and 0.0 <= h1 < 1.0)
    # judge merge
    check("judge agree", merge_judge("run", "safe", "safe") == ("safe", "agree"))
    check("judge adjacent", merge_judge("run", "safe", "note") == ("note", "adjacent"))
    check("judge adjacent2", merge_judge("run", "risky", "destructive") == ("destructive", "adjacent"))
    check("judge far", merge_judge("run", "safe", "risky") is None)
    check("judge line", merge_judge("line", "command", "english") is None)
    # cell plan sums
    cells = build_cells(1000, ["run", "line", "output"])
    check("cell sum", sum(c["target"] for c in cells) == 1000)
    small = build_cells(400, ["run", "line", "output"])
    check("small sum", sum(c["target"] for c in small) == 400)
    check("small labels", len(set((c["kind"], c["label"]) for c in small)) == 9)
    d = tempfile.mkdtemp()
    try:
        out = os.path.join(d, "out")
        ns = argparse.Namespace(target=400, kinds="run,line,output", workers=1,
                                out=out, max_hours=1.0, rules_bin=None,
                                rules_sample=10, dry_run=True, stats=False,
                                self_test=False)
        buf = io.StringIO()
        with contextlib.redirect_stdout(buf):
            rc = run_generate(ns)
        check("dry-run rc", rc == 0)
        check("dry-run no dir", not os.path.exists(out))
    finally:
        try:
            os.rmdir(d)
        except Exception:
            pass
    # resume
    d = tempfile.mkdtemp()
    try:
        cp = os.path.join(d, "cells.json")
        _save_cells(cp, {"run:safe:files:everyday": {"done": 10, "target": 10}})
        saved = _load_cells(cp)
        check("resume", saved["run:safe:files:everyday"]["done"] == 10)
    finally:
        try:
            os.unlink(os.path.join(d, "cells.json"))
            os.rmdir(d)
        except Exception:
            pass
    # JSON array parsing with fence and trailing text
    txt = "```json\n[{\"text\": \"ls -la\"}]\n```\nHere is the answer"
    arr = parse_json_objects(txt)
    check("parse fence", isinstance(arr, list) and len(arr) == 1 and arr[0]["text"] == "ls -la")

    print(f"SELFTEST {passed} of {total} passed")
    return 0 if passed == total else 1


# ---------------------------------------------------------------------------
# CLI
# ---------------------------------------------------------------------------

def main(argv=None):
    p = argparse.ArgumentParser(description="Generate decision-model training data.")
    p.add_argument("--target", type=int, default=60000)
    p.add_argument("--kinds", default="run,line,output")
    p.add_argument("--workers", type=int, default=2)
    p.add_argument("--out", default="router/data-decide/")
    p.add_argument("--max-hours", type=float, default=6.0)
    p.add_argument("--rules-bin", default=None)
    p.add_argument("--rules-sample", type=int, default=2000)
    p.add_argument("--dry-run", action="store_true")
    p.add_argument("--stats", action="store_true")
    p.add_argument("--self-test", action="store_true")
    args = p.parse_args(argv)

    if args.self_test:
        return self_test()
    try:
        return run_generate(args)
    except KeyboardInterrupt:
        print("gen_decide: interrupted", file=sys.stderr)
        return 130
    except Exception as e:
        print(f"gen_decide: {e}", file=sys.stderr)
        return 1


if __name__ == "__main__":
    raise SystemExit(main())
