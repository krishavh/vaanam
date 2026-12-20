#!/usr/bin/env python3
"""Generate training and test data for the Vaanam command router model.

    router/.venv/bin/python router/gen_data.py [--per-style 14] [--seed 7] [--refresh]

Asks the local big model for request templates per (function, style), fills the slots from
deterministic pools (train/test split, no overlap), adds shell/ask rows, and writes
router/data/templates.json, train.jsonl, test.jsonl and stats.txt.
"""
import argparse
import concurrent.futures
import json
import os
import random
import re
import sys
import threading
import time
import urllib.request
import zlib

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
if ROOT not in sys.path:
    sys.path.insert(0, ROOT)

from router import schema  # noqa: E402

DATA_DIR = os.path.join(ROOT, "router", "data")
TEMPLATES_PATH = os.path.join(DATA_DIR, "templates.json")
EXTRA_PATH = os.path.join(DATA_DIR, "extra.json")
SPLIT_PATH = os.path.join(DATA_DIR, "split.json")
TRAIN_PATH = os.path.join(DATA_DIR, "train.jsonl")
TEST_PATH = os.path.join(DATA_DIR, "test.jsonl")
STATS_PATH = os.path.join(DATA_DIR, "stats.txt")

SLOT_DEFAULTS = {"goal": "", "target": "all"}

SHELL_TOPICS = [
    "files", "text processing", "git", "docker", "networking", "packages",
    "systemd", "processes", "archives", "disks", "ssh/rsync", "python/node",
    "permissions", "monitoring",
]

ASK_TOPICS = [
    "scripting help", "explain an error", "how-to questions", "file batch jobs",
    "regex/awk/sed help", "config questions", "debugging", "programming",
    "general questions that are not about the computer at all", "chit-chat",
]

BOOST_ASK_TOPICS = [
    "requests that name a tool or file but need real work or an explanation",
    "git hooks that run tests before each commit",
    "cron lines that run a script every night",
    "awk or sed one-liners",
    "counting lines of code in a repo",
    "converting or renaming many files at once",
    "writing a docker compose file",
    "writing a python script",
    "what is the difference between two tools or concepts",
    "explaining an error message",
    "how do i do something",
    "general knowledge questions",
    "chit-chat",
]

BOOST = {
    "install": "very short and slangy requests ('get me X', 'can u get X', 'set up X', 'need X on here', 'throw X on this box')",
    "is_installed": "first-person questions ('do i have X', 'have i got X', 'is X on here', 'did i ever install X')",
    "memory_usage": "first-person and worry questions ('am i out of memory', 'why is it so high', 'ram is full?')",
    "disk_space": "first-person and worry questions ('am i running out of disk', 'how much room is left', 'disk full?')",
    "uptime": "first-person and worry questions ('when did i last reboot', 'how long has this been up', 'when did the box start')",
    "temperature": "first-person and worry questions ('why is it so hot', 'cpu temp', 'is the cpu overheating')",
    "cpu_info": "first-person and worry questions ('what cpu is this', 'how many cores', 'is the cpu fast')",
    "top_mem": "first-person and worry questions ('what is eating my ram', 'why is memory so high', 'top ram hogs')",
    "top_cpu": "first-person and worry questions ('what is burning my cpu', 'why is cpu at 100', 'top cpu hogs')",
    "ping_host": "the user names a MACHINE: is it up, alive, reachable, online, responding, dead",
    "unit_status": "the user names a SERVICE or daemon: is it running, active, up, healthy, 'check on the X service'",
    "unit_logs": "the user wants log lines or output of a service",
    "ssh": "connect, log in, hop on, get a shell on a machine",
    "grep_files": "search INSIDE files for text ('which files mention X', 'where is X used')",
    "find_files": "search for files BY NAME",
    "focus_next": "the current step is finished, go to the next step (the sprint goes on)",
    "focus_stop": "end focus mode completely",
    "focus_where": "what was I doing",
    "focus_break": "take a break now",
    "focus_skip": "skip the break / back to work",
    "focus_jot": "park a stray thought",
}


class Progress:
    """Thread-safe progress counter for model requests."""

    def __init__(self, total):
        self.total = total
        self.done = 0
        self.valid = 0
        self.lock = threading.Lock()

    def finish(self, valid_count=0):
        with self.lock:
            self.done += 1
            self.valid += valid_count
            if self.done % 20 == 0:
                print(
                    f"gen_data: {self.done}/{self.total}, valid templates so far: {self.valid}",
                    file=sys.stderr,
                )

STYLES = ["terse", "plain", "casual", "spoken", "odd"]
STYLE_HINT = {
    "terse": "1 to 4 words, as typed in a hurry, lower case (for example: 'free space?', 'ram').",
    "plain": "one normal sentence or question.",
    "casual": "slang, indirect, complaining or chatty (for example: 'ugh my drive is stuffed again, what is eating it').",
    "spoken": "speech-to-text output: lower case, no punctuation, filler words, sometimes a mis-heard word.",
    "odd": "unusual wordings, other verbs, broken grammar, typos, a non-native speaker.",
}

# ---------------------------------------------------------------------------
# Model access (same URL/model resolution as tools/ds.py)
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


def _resolve_model():
    """Return the model id: DS_MODEL if set, else the server's first model id."""
    global _resolved_model
    if MODEL:
        return MODEL
    with _model_lock:
        if _resolved_model:
            return _resolved_model
        base = URL
        if base.endswith("/chat/completions"):
            base = base[: -len("/chat/completions")]
        base = base.rstrip("/")
        try:
            req = urllib.request.Request(base + "/models", headers={"Accept": "application/json"})
            with urllib.request.urlopen(req, timeout=30) as r:
                data = json.loads(r.read().decode("utf-8", "replace"))
            for item in data.get("data") or []:
                mid = (item or {}).get("id")
                if mid:
                    _resolved_model = str(mid)
                    return _resolved_model
        except Exception as e:  # noqa: BLE001
            print(f"gen_data: model lookup failed: {e}", file=sys.stderr)
        print("set DS_MODEL to the model name of your OpenAI-compatible server", file=sys.stderr)
        sys.exit(1)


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
        URL,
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
        except Exception as e:  # noqa: BLE001
            last = str(e)
        if attempt < retries:
            time.sleep(1.0 + attempt)
    print(f"gen_data: model call failed: {last}", file=sys.stderr)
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
    # fall back: find the first [ ... ] block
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


# ---------------------------------------------------------------------------
# Pools
# ---------------------------------------------------------------------------

def _load_attr(module_name, attr, fallback):
    try:
        mod = __import__(module_name, fromlist=[attr])
        val = getattr(mod, attr)
        if val:
            return val
    except Exception:
        pass
    return fallback


def _tool_pool():
    recipes = _load_attr("vaanam.recipes", "RECIPES", {})
    real = list(recipes.keys()) if isinstance(recipes, dict) else []
    extra = [
        "git", "curl", "wget", "vim", "neovim", "nano", "htop", "btop", "tmux", "screen",
        "docker", "podman", "kubectl", "helm", "terraform", "ansible", "python3", "pip",
        "node", "npm", "yarn", "pnpm", "cargo", "rustc", "go", "java", "gcc", "clang",
        "make", "cmake", "ffmpeg", "convert", "jq", "yq", "ripgrep", "fd", "fzf", "bat",
        "eza", "zoxide", "tree", "rsync", "openssh", "openssl", "nginx", "apache2",
        "postgresql", "mysql", "mariadb", "redis", "sqlite3", "mongodb", "elasticsearch",
        "grafana", "prometheus", "fail2ban", "ufw", "firewalld", "iptables", "nmap",
        "netcat", "tcpdump", "wireshark", "tshark", "socat", "sshfs", "rclone", "restic",
        "borgbackup", "duplicity", "timeshift", "snapd", "flatpak", "apt", "dnf", "pacman",
        "yay", "zypper", "brew", "xclip", "wl-clipboard", "waybar", "rofi", "dunst",
        "kitty", "alacritty", "wezterm", "foot", "zsh", "fish", "bash", "starship",
        "neofetch", "fastfetch", "gtop", "nvtop", "lsof", "strace", "ltrace", "gdb",
        "valgrind", "perf", "sysstat", "iotop", "iftop", "nethogs", "dstat", "glances",
        "cmatrix", "sl", "cowsay", "lolcat", "figlet", "toilet", "fortune", "espeak",
        "festival", "piper", "whisper", "ollama", "vllm", "blender", "gimp", "inkscape",
        "krita", "kdenlive", "obs-studio", "vlc", "mpv", "spotify", "discord", "slack",
        "telegram", "signal", "firefox", "chromium", "google-chrome", "brave", "code",
        "sublime-text", "pycharm", "intellij", "android-studio", "postman", "insomnia",
        "dbeaver", "virtualbox", "qemu", "libvirt", "vagrant", "packer", "docker-compose",
        "lazydocker", "k9s", "stern", "kubectx", "kubens", "argocd", "flux", "istio",
        "linkerd", "cilium", "calico", "traefik", "caddy", "haproxy", "envoy", "kong",
        "vault", "consul", "nomad", "boundary", "waypoint", "zellij", "lazygit", "gitui",
        "delta", "tig", "gh", "glab", "hub", "aws", "azure", "gcloud", "doctl", "flyctl",
        "heroku", "vercel", "netlify", "wrangler", "supabase", "firebase", "expo", "flutter",
        "dart", "kotlin", "scala", "sbt", "gradle", "maven", "ant", "bazel", "ninja",
        "meson", "autoconf", "automake", "libtool", "pkg-config", "ld", "as", "objdump",
        "readelf", "nm", "strings", "hexdump", "xxd", "od", "file", "stat", "find", "locate",
        "updatedb", "mlocate", "plocate", "grep", "sed", "awk", "cut", "sort", "uniq", "wc",
        "head", "tail", "less", "more", "cat", "tac", "rev", "tr", "tee", "xargs", "parallel",
        "watch", "timeout", "nice", "renice", "ionice", "taskset", "chrt", "nohup", "disown",
        "bg", "fg", "jobs", "kill", "pkill", "killall", "pgrep", "pidof", "ps", "top", "free",
        "vmstat", "iostat", "mpstat", "sar", "uptime", "w", "who", "last", "lastlog", "id",
        "groups", "users", "logname", "tty", "stty", "mesg", "write", "wall", "talk", "mail",
        "mailx", "mutt", "neomutt", "alpine", "pine", "elm", "mh", "sendmail", "postfix",
        "exim", "dovecot", "spamassassin", "clamav", "rspamd", "opendkim", "opendmarc",
        "bind9", "dnsmasq", "unbound", "coredns", "dhcpd", "radvd", "ntpd", "chronyd",
        "timesyncd", "systemd", "systemctl", "journalctl", "loginctl", "timedatectl",
        "hostnamectl", "localectl", "networkctl", "resolvectl", "busctl", "coredumpctl",
        "systemd-analyze", "systemd-run", "systemd-cgtop", "systemd-path", "systemd-escape",
        "systemd-id128", "systemd-machine-id-setup", "systemd-tmpfiles", "systemd-sysusers",
        "systemd-sysctl", "systemd-binfmt", "systemd-modules-load", "systemd-random-seed",
        "systemd-remount-fs", "systemd-update-utmp", "systemd-user-sessions", "systemd-vconsole-setup",
        "systemd-firstboot", "systemd-hwdb", "systemd-cryptenroll", "systemd-cryptsetup",
        "systemd-repart", "systemd-gpt-auto-generator", "systemd-fstab-generator",
        "systemd-cryptsetup-generator", "systemd-debug-generator", "systemd-hibernate-resume-generator",
        "systemd-journald", "systemd-logind", "systemd-networkd", "systemd-resolved",
        "systemd-timesyncd", "systemd-udevd", "systemd-userdbd", "systemd-oomd", "systemd-homed",
        "systemd-portabled", "systemd-machined", "systemd-boot", "systemd-bootctl",
        "systemd-stdio-bridge", "systemd-socket-activate", "systemd-socket-proxyd",
        "systemd-ac-power", "systemd-detect-virt", "systemd-dissect", "systemd-mount",
        "systemd-nspawn", "systemd-run", "systemd-tty-ask-password-agent", "systemd-update-done",
        "systemd-bless-boot", "systemd-boot-check-no-failures", "systemd-boot-random-seed",
        "systemd-creds", "systemd-cryptenroll", "systemd-escape", "systemd-firstboot",
        "systemd-fsck", "systemd-growfs", "systemd-hwdb", "systemd-id128", "systemd-inhibit",
        "systemd-machine-id-setup", "systemd-makefs", "systemd-pcrlock", "systemd-pcrphase",
        "systemd-repart", "systemd-sysext", "systemd-sysupdate", "systemd-tmpfiles",
        "systemd-tpm2-setup", "systemd-umount", "systemd-vpick", "systemd-volatile-root",
        "systemd-xdg-autostart-generator", "systemd-analyze", "systemd-cat", "systemd-cgls",
        "systemd-cgtop", "systemd-delta", "systemd-escape", "systemd-id128", "systemd-inhibit",
        "systemd-mount", "systemd-path", "systemd-run", "systemd-tmpfiles", "systemd-umount",
    ]
    seen = set()
    out = []
    for name in real + extra:
        n = str(name).strip().lower()
        if n and n not in seen:
            seen.add(n)
            out.append(n)
        if len(out) >= 160:
            break
    two_word = [
        "claude code", "visual studio code", "github cli", "docker desktop", "android studio",
        "google chrome", "microsoft teams", "slack desktop", "brave browser", "libre office",
        "only office", "obs studio", "vs code", "intellij idea", "pycharm community",
        "sublime text", "postman desktop", "virtual box", "node js", "rust toolchain",
    ]
    made_up = [
        "zephyr", "quasar", "nimbus", "lumen", "orbit", "pulse", "vertex", "cobalt",
        "emberly", "fathom", "glimmer", "halcyon", "ionize", "juniper", "kestrel",
        "lattice", "mirage", "nectar", "onyx", "prism", "quill", "rivet", "sable",
        "tundra", "umbra",
    ]
    for n in two_word + made_up:
        if n not in seen:
            seen.add(n)
            out.append(n)
    return out


def _port_pool(rng):
    common = [22, 80, 443, 3000, 3306, 5000, 5432, 6379, 8000, 8080, 8443, 9000, 9090,
              27017, 11211, 2181, 5672, 15672, 9200, 9300, 2375, 2376, 6443, 10250,
              30000, 50051, 7000, 7001, 8888, 10000]
    vals = list(common)
    seen = set(vals)
    while len(vals) < 200:
        p = rng.randint(2, 65535)
        if p not in seen:
            seen.add(p)
            vals.append(p)
    return vals


def _file_pool(rng):
    bases = ["backup", "archive", "project", "data", "logs", "release", "source", "bundle",
             "snapshot", "export", "dump", "package", "site", "app", "build", "dist",
             "assets", "media", "docs", "config", "db", "home", "work", "old", "new",
             "final", "draft", "v1", "v2", "2024", "2025", "report", "invoice", "photos",
             "music", "videos", "notes", "code", "src", "tmp", "cache", "test", "sample"]
    exts = [".zip", ".tar.gz", ".tgz", ".tar.xz", ".tar.bz2", ".tar"]
    prefixes = ["", "~/Downloads/", "/tmp/", "backups/", "~/Desktop/", "data/", "var/"]
    out = []
    seen = set()
    while len(out) < 120:
        b = rng.choice(bases)
        if rng.random() < 0.4:
            b = b + "-" + str(rng.randint(1, 99))
        if rng.random() < 0.3:
            b = b + "_" + rng.choice(["old", "new", "final", "v2", "bak"])
        name = rng.choice(prefixes) + b + rng.choice(exts)
        if name not in seen:
            seen.add(name)
            out.append(name)
    return out


def _unit_pool():
    common = ["nginx", "ssh", "docker", "cloudflared", "postgresql", "mysql", "mariadb",
              "redis", "mongodb", "elasticsearch", "grafana", "prometheus", "fail2ban",
              "ufw", "firewalld", "systemd-networkd", "systemd-resolved", "systemd-timesyncd",
              "cron", "rsyslog", "journald", "dbus", "NetworkManager", "bluetooth", "cups",
              "avahi-daemon", "snapd", "flatpak", "containerd", "kubelet", "tailscale",
              "wireguard", "openvpn", "tor", "apache2", "php-fpm", "gunicorn", "uwsgi",
              "supervisor", "pm2", "node", "python3", "java", "tomcat", "jenkins", "gitlab",
              "gitea", "drone", "registry", "traefik", "caddy", "haproxy", "varnish",
              "squid", "dnsmasq", "bind9", "unbound", "chrony", "ntp", "postfix", "dovecot",
              "spamassassin", "clamav", "rspamd", "opendkim", "opendmarc", "samba", "nfs",
              "iscsi", "zfs", "mdadm", "smartd", "lm-sensors", "thermald", "irqbalance",
              "watchdog", "kdump", "apparmor", "selinux", "auditd", "sysstat", "atd",
              "anacron", "logrotate", "unattended-upgrades", "apt-daily", "apt-daily-upgrade",
              "snapd.socket", "docker.socket", "ssh.socket", "cups.socket", "avahi-daemon.socket"]
    user_made = ["my-app.service", "web-server.service", "backup-job.service", "data-sync.service",
                 "api-gateway.service", "worker-1.service", "cache.service", "monitor-agent.service",
                 "log-shipper.service", "vpn-tunnel.service", "media-server.service",
                 "file-sync.service", "db-replica.service", "queue-worker.service",
                 "scheduler.service", "proxy.service", "auth.service", "billing.service",
                 "search.service", "notify.service", "metrics.service", "tracing.service",
                 "ingest.service", "export.service", "import.service", "cleanup.service",
                 "health-check.service", "watchdog.service", "update-agent.service",
                 "sync-daemon.service"]
    out = []
    seen = set()
    for n in common + user_made:
        if n not in seen:
            seen.add(n)
            out.append(n)
    return out


def _host_pool():
    single = ["server", "laptop", "router", "gateway", "nas", "pi", "desktop", "workstation",
              "media", "backup", "monitor", "proxy", "cache", "db", "web", "mail", "git",
              "ci", "registry", "vpn", "files", "storage", "compute", "edge", "core"]
    digits = ["node1", "node2", "node3", "web01", "web02", "db01", "db02", "cache01",
              "cache02", "worker01", "worker02", "build01", "test01", "prod01", "staging01",
              "dev01", "backup01", "monitor01", "logs01", "api01", "api02", "gpu01", "gpu02"]
    fqdn = ["api.example.org", "web.example.org", "db.example.org", "cache.example.org",
            "mail.example.org", "git.example.org", "ci.example.org", "registry.example.org",
            "vpn.example.org", "files.example.org", "node1.lab.example", "node2.lab.example",
            "gpu1.lab.example", "gpu2.lab.example", "storage.lab.example",
            "compute.lab.example", "edge.lab.example", "core.lab.example"]
    ips = ["192.0.2.1", "192.0.2.10", "192.0.2.25", "192.0.2.100", "192.0.2.200",
           "198.51.100.1", "198.51.100.5", "198.51.100.20", "198.51.100.50",
           "198.51.100.99", "198.51.100.150"]
    out = []
    seen = set()
    for n in single + digits + fqdn + ips:
        if n not in seen:
            seen.add(n)
            out.append(n)
    return out


def _word_pool():
    words = ["config", "backup", "report", "invoice", "readme", "notes", "todo", "secret",
             "password", "key", "log", "error", "warning", "debug", "test", "main", "index",
             "app", "server", "client", "data", "model", "image", "video", "audio",
             "document", "spreadsheet", "presentation", "script", "library", "module",
             "package", "vendor", "node_modules", "dist", "build", "tmp", "cache", "old",
             "new", "final", "draft", "v1", "v2", "2024", "2025", "project", "thesis",
             "paper", "resume", "cv", "budget", "plan", "roadmap", "design", "mockup",
             "screenshot", "photo", "music", "podcast", "ebook", "manual", "guide",
             "tutorial", "example", "sample", "template", "boilerplate", "starter", "kit",
             "sdk", "api", "cli", "gui", "web", "mobile", "desktop", "cloud", "local",
             "remote", "sync", "async", "queue", "worker", "scheduler", "cron", "daemon",
             "service", "socket", "pipe", "stream", "buffer", "session", "token", "cookie",
             "header", "body", "query", "param", "route", "handler", "middleware",
             "controller", "view", "component", "widget", "layout", "style", "theme",
             "font", "icon", "svg", "png", "jpg", "gif", "mp3", "mp4", "pdf", "doc",
             "docx", "xls", "xlsx", "ppt", "pptx", "csv", "json", "xml", "yaml", "toml",
             "ini", "conf", "cfg", "env", "lock", "bak", "orig", "patch", "diff", "tar",
             "zip", "gz", "bz2", "xz", "7z", "rar"]
    return words


def _goal_pool():
    goals = [
        "finish the report", "fix the login bug", "write unit tests", "review the pull request",
        "update the documentation", "refactor the parser", "clean up the database",
        "deploy the staging build", "prepare the demo", "answer emails", "plan the sprint",
        "study for the exam", "read a chapter", "practice guitar", "write a blog post",
        "design the landing page", "fix the build pipeline", "migrate the server",
        "backup the files", "organize the desktop", "learn rust", "learn go", "learn python",
        "build a prototype", "sketch the architecture", "debug the memory leak",
        "optimize the query", "add dark mode", "implement search", "fix the layout",
        "write the proposal", "call the client", "update the roadmap", "review the budget",
        "prepare the slides", "record a video", "edit the podcast", "translate the page",
        "proofread the article", "test the new feature", "fix the crash",
        "handle the support ticket", "update the dependencies", "clean the logs",
        "rotate the keys", "check the backups", "monitor the servers",
        "patch the vulnerability", "audit the permissions", "write the changelog",
        "tag the release", "merge the branches", "resolve the conflict", "rebase the branch",
        "squash the commits", "push the changes", "open a pull request", "review the code",
        "approve the merge", "close the issue", "triage the bugs", "plan the refactor",
        "document the api", "write the readme", "add examples", "fix the typo",
        "update the screenshots", "record the demo", "prepare the release notes",
        "check the metrics", "analyze the logs", "profile the app", "reduce the bundle size",
        "lazy load images", "add caching", "improve the seo", "fix the accessibility",
        "test on mobile", "test on firefox", "test on safari", "check the contrast",
        "add keyboard shortcuts", "write the onboarding", "update the faq",
        "answer the forum", "help a colleague", "pair on the task", "review the design",
        "give feedback", "plan the meeting", "take notes", "summarize the call",
        "follow up on the email", "schedule the interview", "prepare the agenda",
        "book the flight", "renew the domain", "pay the invoice", "file the taxes",
        "organize the photos", "clean the inbox", "unsubscribe from newsletters",
        "cancel the subscriptions", "update the password manager", "enable two factor",
        "check the firewall", "update the router", "test the vpn", "configure the backup",
        "restore the snapshot", "verify the restore", "document the incident",
        "write the postmortem", "update the runbook", "train the new hire",
        "mentor the intern", "review the resume", "prepare the portfolio",
        "practice the interview", "learn a new framework", "build a side project",
        "contribute to open source", "write a tutorial", "record a screencast",
        "design a logo", "create a brand guide", "plan the launch", "write the press release",
        "post on social media", "reply to comments", "grow the newsletter",
        "analyze the competitors", "research the market", "interview users",
        "collect feedback", "prioritize the backlog", "estimate the tasks",
        "assign the tickets", "track the progress", "report the status",
        "celebrate the win", "take a break", "stretch", "drink water", "walk around",
        "meditate", "sleep early", "wake up early", "exercise", "cook dinner",
        "clean the kitchen", "do the laundry", "water the plants", "feed the cat",
        "walk the dog", "call mom", "text a friend", "plan the weekend", "book the tickets",
        "pack the bags", "check the weather", "charge the laptop", "update the system",
        "restart the router", "clean the desk", "organize the cables", "label the boxes",
        "sort the books", "donate old clothes", "sell the old bike", "fix the chair",
        "paint the wall", "hang the shelf", "assemble the desk", "install the lamp",
        "replace the bulb", "fix the leak", "unclog the drain", "mow the lawn",
        "trim the hedge", "plant the seeds", "harvest the herbs", "bake bread",
        "brew coffee", "try a new recipe", "learn a language", "practice vocabulary",
        "read the news", "watch a documentary", "listen to a podcast", "play a game",
        "watch a movie", "read a book", "write a journal", "draw a sketch",
        "paint a picture", "play an instrument", "sing a song", "dance", "run", "swim",
        "cycle", "hike", "camp", "fish", "photograph", "edit a video", "compose music",
        "write a poem", "write a story", "design a game", "build a robot", "code a bot",
        "automate a task", "script a backup", "monitor a service", "secure a server",
        "optimize a query", "refactor a module", "test a feature", "deploy a service",
        "scale a cluster", "debug a crash", "profile a function", "document a process",
        "review a design", "plan a sprint", "lead a meeting", "write a report",
        "present a demo", "teach a class", "mentor a peer", "learn a tool",
        "master a skill", "finish a project", "start a habit", "break a habit",
        "save money", "pay debt", "invest", "budget", "plan a trip",
    ]
    out = []
    seen = set()
    for g in goals:
        if g not in seen:
            seen.add(g)
            out.append(g)
        if len(out) >= 120:
            break
    return out


def _note_pool():
    notes = [
        "call the plumber", "buy milk", "fix the bike", "email the landlord",
        "renew the passport", "book the dentist", "pay the rent", "water the plants",
        "feed the cat", "walk the dog", "take the trash out", "clean the fridge",
        "fix the door", "replace the filter", "check the tires", "change the oil",
        "top up the coolant", "charge the battery", "update the router",
        "reset the password", "backup the photos", "organize the closet",
        "sort the mail", "file the receipts", "pay the bills", "cancel the subscription",
        "renew the insurance", "schedule the checkup", "buy groceries", "cook dinner",
        "do the dishes", "fold the laundry", "iron the shirts", "mop the floor",
        "vacuum the rug", "dust the shelves", "wash the windows", "clean the bathroom",
        "scrub the sink", "fix the leak", "unclog the drain", "paint the fence",
        "mow the lawn", "trim the hedge", "plant the seeds", "harvest the herbs",
        "bake bread", "brew coffee", "try a new recipe", "learn a language",
        "practice vocabulary", "read the news", "watch a documentary",
        "listen to a podcast", "play a game", "watch a movie", "read a book",
        "write a journal", "draw a sketch", "paint a picture", "play an instrument",
        "sing a song", "dance", "run", "swim", "cycle", "hike", "camp", "fish",
        "photograph", "edit a video", "compose music", "write a poem", "write a story",
        "design a game", "build a robot", "code a bot", "automate a task",
        "script a backup", "monitor a service", "secure a server", "optimize a query",
        "refactor a module", "test a feature", "deploy a service", "scale a cluster",
        "debug a crash", "profile a function", "document a process", "review a design",
        "plan a sprint", "lead a meeting", "write a report", "present a demo",
        "teach a class", "mentor a peer", "learn a tool", "master a skill",
        "finish a project", "start a habit", "break a habit", "save money",
        "pay debt", "invest", "budget", "plan a trip", "learn to cook",
        "learn to drive", "learn to swim", "learn to code", "learn to draw",
        "learn to dance", "learn to sing", "learn to play", "learn to speak",
        "learn to write", "learn to read", "learn to listen", "learn to focus",
        "learn to relax", "learn to sleep", "learn to breathe", "learn to stretch",
        "learn to walk", "learn to run", "learn to jump", "learn to climb",
    ]
    out = []
    seen = set()
    for n in notes:
        if n not in seen:
            seen.add(n)
            out.append(n)
        if len(out) >= 120:
            break
    return out


def _theme_pool():
    order = _load_attr("vaanam.themes", "ORDER", ["aurora", "nebula", "horizon", "abyss", "ember", "void", "sky"])
    return list(order)


def build_pools(rng):
    """Return {slot: (train_list, test_list)} with no overlap."""
    tools = _tool_pool()
    rng.shuffle(tools)
    test_tools = tools[:40]
    train_tools = tools[40:]

    ports = _port_pool(rng)
    rng.shuffle(ports)
    test_ports = ports[:40]
    train_ports = ports[40:]

    files = _file_pool(rng)
    rng.shuffle(files)
    test_files = files[:24]
    train_files = files[24:]

    units = _unit_pool()
    rng.shuffle(units)
    test_units = units[:16]
    train_units = units[16:]

    hosts = _host_pool()
    rng.shuffle(hosts)
    test_hosts = hosts[:16]
    train_hosts = hosts[16:]

    ns = list(range(1, 51))
    rng.shuffle(ns)
    test_ns = ns[:10]
    train_ns = ns[10:]

    words = _word_pool()
    rng.shuffle(words)
    test_words = words[:24]
    train_words = words[24:]

    goals = _goal_pool()
    rng.shuffle(goals)
    test_goals = goals[:24]
    train_goals = goals[24:]

    notes = _note_pool()
    rng.shuffle(notes)
    test_notes = notes[:24]
    train_notes = notes[24:]

    themes = _theme_pool()
    rng.shuffle(themes)
    test_themes = themes[:2]
    train_themes = themes[2:]

    return {
        "tool": (train_tools, test_tools),
        "port": ([str(p) for p in train_ports], [str(p) for p in test_ports]),
        "file": (train_files, test_files),
        "unit": (train_units, test_units),
        "host": (train_hosts, test_hosts),
        "n": ([str(n) for n in train_ns], [str(n) for n in test_ns]),
        "word": (train_words, test_words),
        "goal": (train_goals, test_goals),
        "text": (train_notes, test_notes),
        "theme": (train_themes, test_themes),
    }


# ---------------------------------------------------------------------------
# Template generation
# ---------------------------------------------------------------------------

def _function_list_text(exclude=None):
    lines = []
    for f in schema.FUNCTIONS:
        if f["name"] in ("shell", "ask"):
            continue
        if exclude and f["name"] == exclude:
            continue
        lines.append(f"- {f['name']}: {f['desc']}")
    return "\n".join(lines)


def _template_system(fn_spec, kind="with", exclude_self=True, hint=None, existing=None):
    others = _function_list_text(exclude=fn_spec["name"] if exclude_self else None)
    args = fn_spec["args"]
    if kind == "without":
        slot_rule = "This request omits the slot: do not use any { } placeholders."
    elif args:
        slot_rule = "Each slot appears exactly once as {" + "}, {".join(args) + "}."
    else:
        slot_rule = "This function has no slots: do not use any { } placeholders."
    parts = [
        "You write short user requests for a Linux terminal command router.",
        f"Target function: {fn_spec['name']} - {fn_spec['desc']}.",
    ]
    if hint:
        parts.append(f"Hint: {hint}")
    parts.append("Other functions (so your request does not fit them better):")
    parts.append(others)
    if existing:
        parts.append("Already written, do not repeat or paraphrase closely:")
        for t in existing[:25]:
            parts.append(f"- {t}")
    parts.append("")
    parts.append("Rules:")
    parts.append(f"- {slot_rule}")
    parts.append("- No other braces.")
    parts.append("- Do not name a concrete tool, port, file or host in place of a slot.")
    parts.append("- Do not write a shell command.")
    parts.append("- Every template must differ in wording, not only in one word.")
    parts.append("- Answer with a JSON array of strings only, nothing else.")
    return "\n".join(parts)


def _template_user(fn_spec, style, count, kind):
    hint = STYLE_HINT[style]
    args = fn_spec["args"]
    if kind == "without":
        slot_note = "Write requests that do NOT contain any placeholder (the slot is omitted)."
    elif args:
        slot_note = "Every request must contain the placeholder(s): " + ", ".join("{" + a + "}" for a in args) + "."
    else:
        slot_note = "No placeholders."
    return (
        f"Write {count} different user requests for the function `{fn_spec['name']}`.\n"
        f"Style: {hint}\n"
        f"{slot_note}\n"
        "Return a JSON array of strings."
    )


def validate_template(text, fn_spec, kind):
    if not isinstance(text, str):
        return False
    t = text.strip()
    if not (1 <= len(t) <= 160):
        return False
    if "{" in t or "}" in t:
        # check placeholders
        found = re.findall(r"\{([^{}]*)\}", t)
        if "".join("{" + x + "}" for x in found) != "".join(re.findall(r"\{[^{}]*\}", t)):
            return False
        # no stray braces
        stripped = re.sub(r"\{[^{}]*\}", "", t)
        if "{" in stripped or "}" in stripped:
            return False
        if kind == "without":
            return False
        required = fn_spec["args"]
        if sorted(found) != sorted(required):
            return False
        if len(found) != len(set(found)):
            return False
    else:
        if kind == "without":
            return True
        if fn_spec["args"]:
            return False
    return True


def request_templates(fn_spec, style, count, kind, progress=None, hint=None, existing=None):
    """Ask the model for templates; retry on parse errors.

    Returns (valid_list, rejected_count).
    """
    system = _template_system(fn_spec, kind=kind, hint=hint, existing=existing)
    user = _template_user(fn_spec, style, count, kind)
    rejected = 0
    for attempt in range(3):
        text = ask_model(system, user, retries=0)
        if text is None:
            continue
        arr = parse_json_array(text)
        if arr is None:
            continue
        out = []
        seen = set()
        for item in arr:
            t = item.strip()
            if not validate_template(t, fn_spec, kind):
                rejected += 1
                continue
            key = t.lower()
            if key in seen:
                rejected += 1
                continue
            seen.add(key)
            out.append(t)
        if out:
            if progress is not None:
                progress.finish(len(out))
            return out, rejected
    if progress is not None:
        progress.finish(0)
    return [], rejected


def _load_templates_cache():
    if os.path.exists(TEMPLATES_PATH):
        try:
            with open(TEMPLATES_PATH, encoding="utf-8") as f:
                cached = json.load(f)
            if isinstance(cached, dict) and cached:
                return cached
        except Exception as e:  # noqa: BLE001
            print(f"gen_data: cache unreadable: {e}", file=sys.stderr)
    return None


def _save_templates_cache(result):
    os.makedirs(DATA_DIR, exist_ok=True)
    try:
        with open(TEMPLATES_PATH, "w", encoding="utf-8") as f:
            json.dump(result, f, ensure_ascii=True, indent=1)
    except Exception as e:  # noqa: BLE001
        print(f"gen_data: cannot write cache: {e}", file=sys.stderr)


def _load_extra_cache():
    if os.path.exists(EXTRA_PATH):
        try:
            with open(EXTRA_PATH, encoding="utf-8") as f:
                cached = json.load(f)
            if isinstance(cached, dict) and "shell" in cached and "ask" in cached:
                return cached
        except Exception as e:  # noqa: BLE001
            print(f"gen_data: extra cache unreadable: {e}", file=sys.stderr)
    return None


def _load_split():
    if os.path.exists(SPLIT_PATH):
        try:
            with open(SPLIT_PATH, encoding="utf-8") as f:
                data = json.load(f)
            if isinstance(data, dict):
                return data
        except Exception as e:  # noqa: BLE001
            print(f"gen_data: split unreadable: {e}", file=sys.stderr)
    return None


def _row_split_key(row):
    """Key used in split.json for a row: tid for templates, text for shell/ask."""
    fn = row.get("fn") or ""
    if fn in ("shell", "ask"):
        return row.get("text") or ""
    return row.get("tid") or ""


def _load_split_from(directory):
    """Read DIR/train.jsonl and DIR/test.jsonl; return (split_dict, old_tids, old_texts).

    split_dict maps tid (templates) or text (shell/ask) to "train"/"test".
    old_tids is the set of template tids seen in either file.
    old_texts is the set of shell/ask texts seen in either file.
    """
    split = {}
    old_tids = set()
    old_texts = set()
    for fname, label in (("train.jsonl", "train"), ("test.jsonl", "test")):
        path = os.path.join(directory, fname)
        if not os.path.exists(path):
            print(f"gen_data: split-from: missing {path}", file=sys.stderr)
            continue
        try:
            with open(path, encoding="utf-8") as f:
                for line in f:
                    line = line.strip()
                    if not line:
                        continue
                    try:
                        row = json.loads(line)
                    except Exception:
                        continue
                    key = _row_split_key(row)
                    if not key:
                        continue
                    split[key] = label
                    fn = row.get("fn") or ""
                    if fn in ("shell", "ask"):
                        old_texts.add(key)
                    else:
                        old_tids.add(key)
        except Exception as e:  # noqa: BLE001
            print(f"gen_data: split-from: cannot read {path}: {e}", file=sys.stderr)
    return split, old_tids, old_texts


def _save_split(split):
    os.makedirs(DATA_DIR, exist_ok=True)
    try:
        with open(SPLIT_PATH, "w", encoding="utf-8") as f:
            json.dump(split, f, ensure_ascii=True, indent=1)
    except Exception as e:  # noqa: BLE001
        print(f"gen_data: cannot write split: {e}", file=sys.stderr)


def _save_extra_cache(extra):
    os.makedirs(DATA_DIR, exist_ok=True)
    try:
        with open(EXTRA_PATH, "w", encoding="utf-8") as f:
            json.dump(extra, f, ensure_ascii=True, indent=1)
    except Exception as e:  # noqa: BLE001
        print(f"gen_data: cannot write extra cache: {e}", file=sys.stderr)


def _dedupe_templates(result):
    """Dedupe inside each function and remove cross-function duplicates."""
    seen_global = {}
    for name, styles in result.items():
        for style, items in list(styles.items()):
            uniq = []
            seen = set()
            for t in items:
                k = t.strip().lower()
                if k and k not in seen:
                    seen.add(k)
                    uniq.append(t)
            styles[style] = uniq
            for t in uniq:
                k = t.strip().lower()
                seen_global.setdefault(k, set()).add(name)
    for name, styles in result.items():
        for style, items in list(styles.items()):
            styles[style] = [t for t in items if len(seen_global.get(t.strip().lower(), set())) == 1]
    return result


def build_template_tasks(per_style):
    tasks = []
    for fn_spec in schema.FUNCTIONS:
        name = fn_spec["name"]
        if name in ("shell", "ask"):
            continue
        for style in STYLES:
            if name in ("focus_start", "ping_clusters"):
                half = max(1, per_style // 2)
                tasks.append((fn_spec, style, half, "with"))
                tasks.append((fn_spec, style, per_style - half, "without"))
            else:
                tasks.append((fn_spec, style, per_style, "with"))
    return tasks


# ---------------------------------------------------------------------------
# shell and ask rows
# ---------------------------------------------------------------------------

def _shell_program_rows(rng, count=1800):
    cmds = _load_attr("vaanam.cmdtable", "COMMANDS", {})
    names = list(cmds.keys()) if isinstance(cmds, dict) else []
    if not names:
        names = ["ls", "cd", "pwd", "echo", "cat", "grep", "find", "git", "docker", "systemctl"]
    paths = ["/tmp", "/var/log", "~/Downloads", "~/projects", ".", "..", "src", "build"]
    files = ["notes.txt", "config.yaml", "app.py", "data.csv", "README.md", "main.go", "test.sh"]
    rows = []
    seen = set()
    while len(rows) < count:
        name = rng.choice(names)
        spec = cmds.get(name, {}) if isinstance(cmds, dict) else {}
        subs = []
        flags = []
        if isinstance(spec, dict):
            raw_subs = spec.get("subs") or {}
            raw_flags = spec.get("flags") or {}
            if isinstance(raw_subs, dict):
                subs = list(raw_subs.keys())
            elif isinstance(raw_subs, (list, tuple)):
                subs = list(raw_subs)
            if isinstance(raw_flags, dict):
                flags = list(raw_flags.keys())
            elif isinstance(raw_flags, (list, tuple)):
                flags = list(raw_flags)
        r = rng.random()
        if r < 0.25:
            line = name
        elif r < 0.45 and subs:
            line = name + " " + rng.choice(subs)
        elif r < 0.65 and flags:
            line = name + " " + rng.choice(flags)
        elif r < 0.80:
            line = name + " " + rng.choice(paths)
        elif r < 0.90:
            line = name + " " + rng.choice(files)
        elif r < 0.95:
            line = name + " | grep " + rng.choice(["error", "warning", "main", "test", "config"])
        else:
            line = "sudo " + name + " " + rng.choice(paths)
        if rng.random() < 0.1:
            line = line + " && echo done"
        if rng.random() < 0.05:
            line = line + " > /tmp/out.txt"
        if line not in seen:
            seen.add(line)
            rows.append(line)
    return rows


def _shell_model_request(topic):
    system = (
        "You write realistic one-line shell commands a Linux user might type in a terminal. "
        "Answer with a JSON array of strings only, nothing else."
    )
    user = (
        f"Write 60 different realistic shell command lines about {topic}. "
        "Mix everyday commands, pipes, redirects, sudo. JSON array only."
    )
    text = ask_model(system, user, retries=2)
    if not text:
        return []
    arr = parse_json_array(text)
    if not arr:
        return []
    return [str(x).strip() for x in arr if str(x).strip()]


def _ask_model_request(topic):
    funcs = _function_list_text()
    system = (
        "You write open-ended requests a Linux user might type in a terminal that no listed function can do. "
        "Mix terse, plain, casual, spoken and odd styles. Answer with a JSON array of strings only, nothing else."
    )
    user = (
        "Functions already covered:\n" + funcs + "\n\n"
        f"Write 60 different requests about {topic} that none of these functions can do. JSON array only."
    )
    text = ask_model(system, user, retries=2)
    if not text:
        return []
    arr = parse_json_array(text)
    if not arr:
        return []
    return [str(x).strip() for x in arr if str(x).strip()]


def _cmdtable_names():
    cmds = _load_attr("vaanam.cmdtable", "COMMANDS", {})
    if isinstance(cmds, dict):
        return set(cmds.keys())
    return set()


def _filter_shell_rows(items, seen, limit):
    out = []
    for t in items:
        t = t.strip()
        if not t or t.endswith("?"):
            continue
        if t in seen:
            continue
        seen.add(t)
        out.append(t)
        if len(out) >= limit:
            break
    return out


def _filter_ask_rows(items, seen, limit, cmd_names):
    out = []
    for t in items:
        t = t.strip()
        if not t:
            continue
        first = t.split()[0].lower() if t.split() else ""
        if first in cmd_names:
            continue
        if t in seen:
            continue
        seen.add(t)
        out.append(t)
        if len(out) >= limit:
            break
    return out


# ---------------------------------------------------------------------------
# Filling and noise
# ---------------------------------------------------------------------------

def apply_noise_to_template(template, rng):
    """Apply train-only noise to the TEMPLATE text parts, never to slot values."""
    if rng.random() >= 0.12:
        return template
    kind = rng.choice(["lower", "punct", "typo", "prefix", "suffix"])
    parts = re.split(r"(\{[^{}]*\})", template)
    text_indices = [i for i in range(0, len(parts), 2)]
    if kind == "lower":
        for i in text_indices:
            parts[i] = parts[i].lower()
    elif kind == "punct":
        for i in text_indices:
            parts[i] = re.sub(r"[^\w\s]", "", parts[i])
    elif kind == "typo":
        candidates = []
        for i in text_indices:
            words = parts[i].split(" ")
            for j, w in enumerate(words):
                if len(w) > 3:
                    candidates.append((i, j))
        if candidates:
            i, j = rng.choice(candidates)
            words = parts[i].split(" ")
            w = words[j]
            pos = rng.randint(0, len(w) - 2)
            if rng.random() < 0.5:
                w = w[:pos] + w[pos + 1] + w[pos] + w[pos + 2:]
            else:
                w = w[:pos] + w[pos + 1:]
            words[j] = w
            parts[i] = " ".join(words)
    elif kind == "prefix":
        parts[0] = rng.choice(["please ", "hey ", "can you "]) + parts[0]
    elif kind == "suffix":
        parts[-1] = parts[-1] + rng.choice(["?", " thanks"])
    return "".join(parts)


def fill_template(template, fn_spec, pools, split, rng):
    """Fill placeholders. Missing placeholders get their default (goal='', target='all').

    Returns (text, args) or (None, None) when a required placeholder is missing.
    """
    args = {}
    text = template
    for arg in fn_spec["args"]:
        placeholder = "{" + arg + "}"
        if placeholder not in template:
            default = SLOT_DEFAULTS.get(arg)
            if default is None:
                return None, None
            args[arg] = default
            continue
        slot = fn_spec["slots"].get(arg, "word")
        train_vals, test_vals = pools.get(slot, pools["word"])
        vals = test_vals if split == "test" else train_vals
        if not vals:
            vals = train_vals or test_vals
        val = rng.choice(vals)
        args[arg] = val
        text_val = val
        if slot == "tool" and rng.random() < 0.15:
            text_val = " ".join(w[:1].upper() + w[1:] for w in val.split(" "))
        text = text.replace(placeholder, text_val)
    return text, args


def check_slot_values(text, args, fn_spec):
    """Verify every non-empty slot value appears in the text (tool may be capitalized).

    Default values (goal='', target='all') are skipped: they are not written in the
    template text when the placeholder is omitted.
    """
    for arg, val in args.items():
        if not val:
            continue
        if val == SLOT_DEFAULTS.get(arg):
            continue
        slot = fn_spec["slots"].get(arg, "word")
        if slot == "tool":
            cap = " ".join(w[:1].upper() + w[1:] for w in val.split(" "))
            if val not in text and cap not in text:
                return False
        else:
            if val not in text:
                return False
    return True


def _tid(name, style, t):
    return f"{name}:{style}:{zlib.crc32(t.encode('utf-8')) & 0xffffff:x}"


def _boost_tasks(templates, boost_per_style):
    """Build (fn_spec, style, count, kind, hint, existing) tasks for --boost."""
    tasks = []
    by_name = {f["name"]: f for f in schema.FUNCTIONS}
    for name, hint in BOOST.items():
        fn_spec = by_name.get(name)
        if fn_spec is None:
            continue
        existing = []
        for style in STYLES:
            existing.extend(templates.get(name, {}).get(style, []))
        for style in STYLES:
            tasks.append((fn_spec, style, boost_per_style, "with", hint, existing))
    pc = by_name.get("ping_clusters")
    if pc is not None:
        existing = []
        for style in STYLES:
            existing.extend(templates.get("ping_clusters", {}).get(style, []))
        for style in STYLES:
            tasks.append((pc, style, 12, "without", None, existing))
    return tasks


def _split_lookup(split, name, style, t):
    """Return the split key for a template, or None when it has no entry.

    New split.json files are keyed by tid (name:style:crc32(template)). Old
    split.json files were keyed by the lowercased template text; keep that as
    a fallback so round-1 entries still resolve.
    """
    tid = _tid(name, style, t)
    if tid in split:
        return tid
    low = t.strip().lower()
    if low in split:
        return low
    return None


def _assign_split(name, all_t, split, rng):
    """Assign each (style, template) to train or test using split.json.

    Existing entries keep their split; new templates get an 85/15 seeded draw.
    At least 6 test templates per function are enforced, but old train entries
    are never moved to test (so old_train_now_test stays 0).
    """
    train_t = []
    test_t = []
    new_t = []
    old_train_t = []
    for style, t in all_t:
        key = _split_lookup(split, name, style, t)
        if key is not None:
            if split[key] == "test":
                test_t.append((style, t))
            else:
                train_t.append((style, t))
                old_train_t.append((style, t))
        else:
            new_t.append((style, t))
    new_train_t = []
    for style, t in new_t:
        tid = _tid(name, style, t)
        if rng.random() < 0.15:
            split[tid] = "test"
            test_t.append((style, t))
        else:
            split[tid] = "train"
            train_t.append((style, t))
            new_train_t.append((style, t))
    if len(test_t) < 6 and len(all_t) >= 6:
        need = 6 - len(test_t)
        rng.shuffle(new_train_t)
        for _ in range(min(need, len(new_train_t))):
            style, t = new_train_t.pop()
            train_t.remove((style, t))
            split[_tid(name, style, t)] = "test"
            test_t.append((style, t))
    return train_t, test_t


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--per-style", type=int, default=14)
    ap.add_argument("--seed", type=int, default=7)
    ap.add_argument("--refresh", action="store_true")
    ap.add_argument("--boost", action="store_true")
    ap.add_argument("--boost-per-style", type=int, default=10)
    ap.add_argument("--ask-count", type=int, default=1500)
    ap.add_argument("--workers", type=int, default=2)
    ap.add_argument("--split-from", default=None,
                    help="directory with old train.jsonl/test.jsonl to seed split.json")
    a = ap.parse_args()

    workers = min(3, max(1, a.workers))
    rng = random.Random(a.seed)
    pools = build_pools(rng)

    templates = None if a.refresh else _load_templates_cache()
    extra = None if a.refresh else _load_extra_cache()

    split = _load_split()
    if split is None:
        split = {}
    old_split_from = {}
    old_tids = set()
    old_texts = set()
    if a.split_from:
        old_split_from, old_tids, old_texts = _load_split_from(a.split_from)
        for k, v in old_split_from.items():
            split[k] = v

    template_tasks = [] if templates is not None else build_template_tasks(a.per_style)
    shell_topics = [] if extra is not None else [SHELL_TOPICS[i % len(SHELL_TOPICS)] for i in range(14)]
    ask_topics = [] if extra is not None else [ASK_TOPICS[i % len(ASK_TOPICS)] for i in range(14)]

    boost_tasks = []
    boost_ask_topics = []
    if a.boost:
        if templates is None:
            templates = {}
        boost_tasks = _boost_tasks(templates, a.boost_per_style)
        existing_ask = len((extra or {}).get("ask") or [])
        need_ask = max(0, a.ask_count - existing_ask)
        n_ask_req = (need_ask + 59) // 60
        boost_ask_topics = [BOOST_ASK_TOPICS[i % len(BOOST_ASK_TOPICS)] for i in range(n_ask_req)]

    total_requests = len(template_tasks) + len(shell_topics) + len(ask_topics) + len(boost_tasks) + len(boost_ask_topics)
    if total_requests == 0:
        print("model requests: 0")
    progress = Progress(total_requests)

    rejected = 0
    result = {}
    shell_model_items = []
    ask_model_items = []
    boost_result = {}
    boost_ask_items = []

    with concurrent.futures.ThreadPoolExecutor(max_workers=workers) as ex:
        futs = {}
        for fn, style, count, kind in template_tasks:
            fut = ex.submit(request_templates, fn, style, count, kind, progress)
            futs[fut] = ("template", fn["name"], style, kind)
        for topic in shell_topics:
            fut = ex.submit(_shell_model_request, topic)
            futs[fut] = ("shell", topic)
        for topic in ask_topics:
            fut = ex.submit(_ask_model_request, topic)
            futs[fut] = ("ask", topic)
        for fn, style, count, kind, hint, existing in boost_tasks:
            fut = ex.submit(request_templates, fn, style, count, kind, progress, hint, existing)
            futs[fut] = ("boost", fn["name"], style, kind)
        for topic in boost_ask_topics:
            fut = ex.submit(_ask_model_request, topic)
            futs[fut] = ("boost_ask", topic)

        for fut in concurrent.futures.as_completed(futs):
            info = futs[fut]
            try:
                res = fut.result()
            except Exception as e:  # noqa: BLE001
                print(f"gen_data: request failed: {e}", file=sys.stderr)
                if info[0] in ("template", "boost"):
                    progress.finish(0)
                continue
            if info[0] == "template":
                _, name, style, kind = info
                items, rej = res
                rejected += rej
                result.setdefault(name, {}).setdefault(style, [])
                result[name][style].extend(items)
            elif info[0] == "boost":
                _, name, style, kind = info
                items, rej = res
                rejected += rej
                boost_result.setdefault(name, {}).setdefault(style, [])
                boost_result[name][style].extend(items)
            elif info[0] == "shell":
                shell_model_items.extend(res)
                progress.finish(0)
            elif info[0] == "ask":
                ask_model_items.extend(res)
                progress.finish(0)
            elif info[0] == "boost_ask":
                boost_ask_items.extend(res)
                progress.finish(0)

    if templates is None:
        result = _dedupe_templates(result)
        _save_templates_cache(result)
        templates = result

    added_counts = {}
    if a.boost:
        for name, styles in boost_result.items():
            templates.setdefault(name, {})
            for style, items in styles.items():
                templates[name].setdefault(style, [])
                templates[name][style].extend(items)
        templates = _dedupe_templates(templates)
        _save_templates_cache(templates)
        for name in boost_result:
            added_counts[name] = sum(len(v) for v in boost_result[name].values())

    if extra is None:
        cmd_names = _cmdtable_names()
        shell_seen = set()
        shell_model = _filter_shell_rows(shell_model_items, shell_seen, 300)
        ask_seen = set()
        ask_model = _filter_ask_rows(ask_model_items, ask_seen, 500, cmd_names)
        extra = {"shell": shell_model, "ask": ask_model}
        _save_extra_cache(extra)
    else:
        shell_model = list(extra.get("shell") or [])
        ask_model = list(extra.get("ask") or [])

    if a.boost and boost_ask_items:
        cmd_names = _cmdtable_names()
        ask_seen = set(ask_model)
        new_ask = _filter_ask_rows(boost_ask_items, ask_seen, a.ask_count - len(ask_model), cmd_names)
        ask_model = ask_model + new_ask
        extra["ask"] = ask_model
        _save_extra_cache(extra)

    train_rows = []
    test_rows = []
    template_counts = {}
    skipped_rows = 0

    for fn_spec in schema.FUNCTIONS:
        name = fn_spec["name"]
        if name in ("shell", "ask"):
            continue
        styles = templates.get(name, {})
        all_t = []
        for style in STYLES:
            for t in styles.get(style, []):
                all_t.append((style, t))
        template_counts[name] = len(all_t)
        if not all_t:
            continue
        train_t, test_t = _assign_split(name, all_t, split, rng)

        for style, t in train_t:
            reps = 4 if fn_spec["args"] else 1
            for _ in range(reps):
                noisy = apply_noise_to_template(t, rng)
                text, args = fill_template(noisy, fn_spec, pools, "train", rng)
                if text is None:
                    skipped_rows += 1
                    continue
                if not check_slot_values(text, args, fn_spec):
                    skipped_rows += 1
                    continue
                call = schema.format_call(name, args)
                train_rows.append({
                    "text": text, "fn": name, "args": args, "call": call,
                    "style": style, "tid": _tid(name, style, t),
                })
            if not fn_spec["args"]:
                for _ in range(2):
                    noisy = apply_noise_to_template(t, rng)
                    text, args = fill_template(noisy, fn_spec, pools, "train", rng)
                    if text is None:
                        skipped_rows += 1
                        continue
                    if not check_slot_values(text, args, fn_spec):
                        skipped_rows += 1
                        continue
                    call = schema.format_call(name, args)
                    train_rows.append({
                        "text": text, "fn": name, "args": args, "call": call,
                        "style": style, "tid": _tid(name, style, t),
                    })

        for style, t in test_t:
            for _ in range(2):
                text, args = fill_template(t, fn_spec, pools, "test", rng)
                if text is None:
                    skipped_rows += 1
                    continue
                if not check_slot_values(text, args, fn_spec):
                    skipped_rows += 1
                    continue
                call = schema.format_call(name, args)
                test_rows.append({
                    "text": text, "fn": name, "args": args, "call": call,
                    "style": style, "tid": _tid(name, style, t),
                })

    # shell rows: split by text via split.json (stable across runs)
    shell_prog = _shell_program_rows(rng, 1800)
    shell_all = list(dict.fromkeys(shell_prog + shell_model))
    shell_train = []
    shell_test = []
    shell_new = []
    for line in shell_all:
        if line in split:
            if split[line] == "test":
                shell_test.append(line)
            else:
                shell_train.append(line)
        else:
            shell_new.append(line)
    for line in shell_new:
        if rng.random() < 0.15:
            split[line] = "test"
            shell_test.append(line)
        else:
            split[line] = "train"
            shell_train.append(line)
    for line in shell_test:
        test_rows.append({"text": line, "fn": "shell", "args": {}, "call": schema.format_call("shell", {}),
                          "style": "shell", "tid": "shell:prog"})
    for line in shell_train:
        train_rows.append({"text": line, "fn": "shell", "args": {}, "call": schema.format_call("shell", {}),
                           "style": "shell", "tid": "shell:prog"})

    # ask rows: split by text via split.json (stable across runs)
    ask_all = list(dict.fromkeys(ask_model))
    ask_train = []
    ask_test = []
    ask_new = []
    for line in ask_all:
        if line in split:
            if split[line] == "test":
                ask_test.append(line)
            else:
                ask_train.append(line)
        else:
            ask_new.append(line)
    for line in ask_new:
        if rng.random() < 0.15:
            split[line] = "test"
            ask_test.append(line)
        else:
            split[line] = "train"
            ask_train.append(line)
    for line in ask_test:
        test_rows.append({"text": line, "fn": "ask", "args": {}, "call": schema.format_call("ask", {}),
                          "style": "ask", "tid": "ask:model"})
    for line in ask_train:
        train_rows.append({"text": line, "fn": "ask", "args": {}, "call": schema.format_call("ask", {}),
                           "style": "ask", "tid": "ask:model"})

    # remove test rows whose text is identical to a train text
    train_texts = {row["text"] for row in train_rows}
    before = len(test_rows)
    test_rows = [row for row in test_rows if row["text"] not in train_texts]
    dup_removed = before - len(test_rows)

    _save_split(split)

    # split stability check against --split-from
    old_test_now_train = 0
    old_train_now_test = 0
    tid_share = 1.0
    tid_found = 0
    tid_total = len(old_tids)
    if a.split_from:
        old_test_keys = {k for k, v in old_split_from.items() if v == "test"}
        old_train_keys = {k for k, v in old_split_from.items() if v == "train"}
        train_keys = {_row_split_key(r) for r in train_rows}
        test_keys = {_row_split_key(r) for r in test_rows}
        old_test_now_train = len(old_test_keys & train_keys)
        old_train_now_test = len(old_train_keys & test_keys)
        current_tids = set()
        for name, styles in templates.items():
            for style, items in styles.items():
                for t in items:
                    current_tids.add(_tid(name, style, t))
        tid_found = len(old_tids & current_tids)
        tid_share = (tid_found / tid_total) if tid_total else 1.0
        print(f"old tids found among current templates: {tid_found}/{tid_total} ({tid_share:.1%})")
        if tid_share < 0.95:
            print(f"gen_data: WARNING: only {tid_share:.1%} of old tids found", file=sys.stderr)
        print(f"old_test_now_train={old_test_now_train} old_train_now_test={old_train_now_test}")

    rng.shuffle(train_rows)
    rng.shuffle(test_rows)

    os.makedirs(DATA_DIR, exist_ok=True)
    with open(TRAIN_PATH, "w", encoding="utf-8") as f:
        for row in train_rows:
            f.write(json.dumps(row, ensure_ascii=True) + "\n")
    with open(TEST_PATH, "w", encoding="utf-8") as f:
        for row in test_rows:
            f.write(json.dumps(row, ensure_ascii=True) + "\n")

    # stats
    train_counts = {}
    test_counts = {}
    for row in train_rows:
        train_counts[row["fn"]] = train_counts.get(row["fn"], 0) + 1
    for row in test_rows:
        test_counts[row["fn"]] = test_counts.get(row["fn"], 0) + 1

    # slot value overlap: test slot values that also appear in a train row of the same function
    train_slot_values = {}
    for row in train_rows:
        fn = row["fn"]
        for arg, val in (row.get("args") or {}).items():
            if val:
                train_slot_values.setdefault(fn, set()).add(str(val))
    overlap = 0
    for row in test_rows:
        fn = row["fn"]
        for arg, val in (row.get("args") or {}).items():
            if val and str(val) in train_slot_values.get(fn, set()):
                overlap += 1
                break

    pc_train_all = sum(1 for r in train_rows if r["fn"] == "ping_clusters" and (r.get("args") or {}).get("target") == "all")
    pc_test_all = sum(1 for r in test_rows if r["fn"] == "ping_clusters" and (r.get("args") or {}).get("target") == "all")

    lines = []
    lines.append("function\ttemplates\tadded\ttrain\ttest\tnote")
    for fn_spec in schema.FUNCTIONS:
        name = fn_spec["name"]
        tc = template_counts.get(name, 0)
        ad = added_counts.get(name, 0)
        tr = train_counts.get(name, 0)
        te = test_counts.get(name, 0)
        note = "LOW" if name not in ("shell", "ask") and tc < 30 else ""
        lines.append(f"{name}\t{tc}\t{ad}\t{tr}\t{te}\t{note}")
    lines.append(f"ping_clusters_target_all_train\t{pc_train_all}")
    lines.append(f"ping_clusters_target_all_test\t{pc_test_all}")
    lines.append(f"old_test_now_train\t{old_test_now_train}")
    lines.append(f"old_train_now_test\t{old_train_now_test}")
    lines.append(f"old_tids_found\t{tid_found}/{tid_total}")
    lines.append(f"old_tids_share\t{tid_share:.4f}")
    lines.append(f"rejected\t{rejected}")
    lines.append(f"skipped_rows\t{skipped_rows}")
    lines.append(f"test_slot_overlap\t{overlap}")
    lines.append(f"test_dup_texts_removed\t{dup_removed}")
    lines.append(f"total_train\t{len(train_rows)}")
    lines.append(f"total_test\t{len(test_rows)}")
    with open(STATS_PATH, "w", encoding="utf-8") as f:
        f.write("\n".join(lines) + "\n")

    print(f"train={len(train_rows)} test={len(test_rows)} templates={sum(template_counts.values())} rejected={rejected}")
    print(f"ping_clusters target=all: train={pc_train_all} test={pc_test_all}")
    if a.split_from:
        print(f"old_test_now_train={old_test_now_train} old_train_now_test={old_train_now_test}")
    if added_counts:
        print("added: " + ", ".join(f"{k}={v}" for k, v in sorted(added_counts.items())))
    return 0


if __name__ == "__main__":
    sys.exit(main())
