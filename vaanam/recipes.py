"""vaanam/recipes.py: reviewed install recipes and request patterns."""

from . import platform as _platform


def pattern_cmd(p, mac=None):
    """Return the command for a pattern, choosing the macOS variant when appropriate."""
    if mac is None:
        try:
            mac = _platform.is_mac()
        except Exception:
            mac = False
    if mac and "mac" in p:
        return p.get("mac")
    return p.get("cmd", "")


RECIPES = {
    "codex": {
        "names": ["codex", "codex cli", "openai codex", "codecs", "code x", "kodex"],
        "desc": "OpenAI Codex CLI",
        "check": "codex",
        "methods": [
            {"need": "npm", "cmd": "npm install -g @openai/codex"},
        ],
        "uninstall": [
            {"need": "npm", "cmd": "npm uninstall -g @openai/codex"},
        ],
        "update": [
            {"need": "npm", "cmd": "npm install -g @openai/codex@latest"},
        ],
    },
    "claude": {
        "names": ["claude", "claude code", "claude cli", "claude-code", "claud", "clawd", "clod code"],
        "desc": "Claude Code",
        "check": "claude",
        "methods": [
            {"need": "curl", "cmd": "curl -fsSL https://claude.ai/install.sh | bash"},
            {"need": "npm", "cmd": "npm install -g @anthropic-ai/claude-code"},
        ],
        "update": [
            {"need": "claude", "cmd": "claude update"},
        ],
    },
    "ollama": {
        "names": ["ollama"],
        "desc": "Ollama",
        "check": "ollama",
        "methods": [
            {"need": "curl", "cmd": "curl -fsSL https://ollama.com/install.sh | sh"},
        ],
    },
    "uv": {
        "names": ["uv"],
        "desc": "uv",
        "check": "uv",
        "methods": [
            {"need": "curl", "cmd": "curl -LsSf https://astral.sh/uv/install.sh | sh"},
        ],
        "update": [
            {"need": "uv", "cmd": "uv self update"},
        ],
    },
    "rust": {
        "names": ["rust", "rustup", "cargo"],
        "desc": "Rust toolchain",
        "check": "rustup",
        "methods": [
            {"need": "curl", "cmd": "curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh"},
        ],
        "update": [
            {"need": "rustup", "cmd": "rustup update"},
        ],
    },
    "tailscale": {
        "names": ["tailscale"],
        "desc": "Tailscale",
        "check": "tailscale",
        "methods": [
            {"need": "curl", "cmd": "curl -fsSL https://tailscale.com/install.sh | sh"},
            {"need": "brew", "cmd": "brew install --cask tailscale"},
        ],
        "uninstall": [
            {"need": "brew", "cmd": "brew uninstall --cask tailscale"},
        ],
        "update": [
            {"need": "brew", "cmd": "brew upgrade --cask tailscale"},
        ],
    },
    "gemini": {
        "names": ["gemini", "gemini cli"],
        "desc": "Gemini CLI",
        "check": "gemini",
        "methods": [
            {"need": "npm", "cmd": "npm install -g @google/gemini-cli"},
        ],
    },
    "opencode": {
        "names": ["opencode"],
        "desc": "OpenCode",
        "check": "opencode",
        "methods": [
            {"need": "curl", "cmd": "curl -fsSL https://opencode.ai/install | bash"},
        ],
    },
    "git": {
        "names": ["git"],
        "desc": "Git",
        "check": "git",
        "methods": [
            {"need": "apt", "cmd": "sudo apt install git"},
            {"need": "brew", "cmd": "brew install git"},
        ],
        "uninstall": [
            {"need": "apt", "cmd": "sudo apt remove git"},
            {"need": "brew", "cmd": "brew uninstall git"},
        ],
        "update": [
            {"need": "apt", "cmd": "sudo apt install --only-upgrade git"},
            {"need": "brew", "cmd": "brew upgrade git"},
        ],
    },
    "curl": {
        "names": ["curl"],
        "desc": "curl",
        "check": "curl",
        "methods": [
            {"need": "apt", "cmd": "sudo apt install curl"},
            {"need": "brew", "cmd": "brew install curl"},
        ],
        "uninstall": [
            {"need": "apt", "cmd": "sudo apt remove curl"},
            {"need": "brew", "cmd": "brew uninstall curl"},
        ],
        "update": [
            {"need": "apt", "cmd": "sudo apt install --only-upgrade curl"},
            {"need": "brew", "cmd": "brew upgrade curl"},
        ],
    },
    "wget": {
        "names": ["wget"],
        "desc": "wget",
        "check": "wget",
        "methods": [
            {"need": "apt", "cmd": "sudo apt install wget"},
            {"need": "brew", "cmd": "brew install wget"},
        ],
        "uninstall": [
            {"need": "apt", "cmd": "sudo apt remove wget"},
            {"need": "brew", "cmd": "brew uninstall wget"},
        ],
        "update": [
            {"need": "apt", "cmd": "sudo apt install --only-upgrade wget"},
            {"need": "brew", "cmd": "brew upgrade wget"},
        ],
    },
    "htop": {
        "names": ["htop"],
        "desc": "htop",
        "check": "htop",
        "methods": [
            {"need": "apt", "cmd": "sudo apt install htop"},
            {"need": "brew", "cmd": "brew install htop"},
        ],
        "uninstall": [
            {"need": "apt", "cmd": "sudo apt remove htop"},
            {"need": "brew", "cmd": "brew uninstall htop"},
        ],
        "update": [
            {"need": "apt", "cmd": "sudo apt install --only-upgrade htop"},
            {"need": "brew", "cmd": "brew upgrade htop"},
        ],
    },
    "btop": {
        "names": ["btop"],
        "desc": "btop",
        "check": "btop",
        "methods": [{"need": "apt", "cmd": "sudo apt install btop"}],
        "uninstall": [{"need": "apt", "cmd": "sudo apt remove btop"}],
        "update": [{"need": "apt", "cmd": "sudo apt install --only-upgrade btop"}],
    },
    "tmux": {
        "names": ["tmux"],
        "desc": "tmux",
        "check": "tmux",
        "methods": [
            {"need": "apt", "cmd": "sudo apt install tmux"},
            {"need": "brew", "cmd": "brew install tmux"},
        ],
        "uninstall": [
            {"need": "apt", "cmd": "sudo apt remove tmux"},
            {"need": "brew", "cmd": "brew uninstall tmux"},
        ],
        "update": [
            {"need": "apt", "cmd": "sudo apt install --only-upgrade tmux"},
            {"need": "brew", "cmd": "brew upgrade tmux"},
        ],
    },
    "jq": {
        "names": ["jq"],
        "desc": "jq",
        "check": "jq",
        "methods": [
            {"need": "apt", "cmd": "sudo apt install jq"},
            {"need": "brew", "cmd": "brew install jq"},
        ],
        "uninstall": [
            {"need": "apt", "cmd": "sudo apt remove jq"},
            {"need": "brew", "cmd": "brew uninstall jq"},
        ],
        "update": [
            {"need": "apt", "cmd": "sudo apt install --only-upgrade jq"},
            {"need": "brew", "cmd": "brew upgrade jq"},
        ],
    },
    "ripgrep": {
        "names": ["ripgrep", "rg"],
        "desc": "ripgrep",
        "check": "rg",
        "methods": [
            {"need": "apt", "cmd": "sudo apt install ripgrep"},
            {"need": "brew", "cmd": "brew install ripgrep"},
        ],
        "uninstall": [
            {"need": "apt", "cmd": "sudo apt remove ripgrep"},
            {"need": "brew", "cmd": "brew uninstall ripgrep"},
        ],
        "update": [
            {"need": "apt", "cmd": "sudo apt install --only-upgrade ripgrep"},
            {"need": "brew", "cmd": "brew upgrade ripgrep"},
        ],
    },
    "fd": {
        "names": ["fd", "fd-find"],
        "desc": "fd",
        "check": "fdfind",
        "methods": [
            {"need": "apt", "cmd": "sudo apt install fd-find"},
            {"need": "brew", "cmd": "brew install fd"},
        ],
        "uninstall": [
            {"need": "apt", "cmd": "sudo apt remove fd-find"},
            {"need": "brew", "cmd": "brew uninstall fd"},
        ],
        "update": [
            {"need": "apt", "cmd": "sudo apt install --only-upgrade fd-find"},
            {"need": "brew", "cmd": "brew upgrade fd"},
        ],
    },
    "ffmpeg": {
        "names": ["ffmpeg"],
        "desc": "FFmpeg",
        "check": "ffmpeg",
        "methods": [
            {"need": "apt", "cmd": "sudo apt install ffmpeg"},
            {"need": "brew", "cmd": "brew install ffmpeg"},
        ],
        "uninstall": [
            {"need": "apt", "cmd": "sudo apt remove ffmpeg"},
            {"need": "brew", "cmd": "brew uninstall ffmpeg"},
        ],
        "update": [
            {"need": "apt", "cmd": "sudo apt install --only-upgrade ffmpeg"},
            {"need": "brew", "cmd": "brew upgrade ffmpeg"},
        ],
    },
    "vim": {
        "names": ["vim"],
        "desc": "Vim",
        "check": "vim",
        "methods": [{"need": "apt", "cmd": "sudo apt install vim"}],
        "uninstall": [{"need": "apt", "cmd": "sudo apt remove vim"}],
        "update": [{"need": "apt", "cmd": "sudo apt install --only-upgrade vim"}],
    },
    "neovim": {
        "names": ["neovim", "nvim"],
        "desc": "Neovim",
        "check": "nvim",
        "methods": [
            {"need": "apt", "cmd": "sudo apt install neovim"},
            {"need": "brew", "cmd": "brew install neovim"},
        ],
        "uninstall": [
            {"need": "apt", "cmd": "sudo apt remove neovim"},
            {"need": "brew", "cmd": "brew uninstall neovim"},
        ],
        "update": [
            {"need": "apt", "cmd": "sudo apt install --only-upgrade neovim"},
            {"need": "brew", "cmd": "brew upgrade neovim"},
        ],
    },
    "build-tools": {
        "names": ["build tools", "build essential", "compiler", "gcc"],
        "desc": "build tools",
        "check": "gcc",
        "methods": [{"need": "apt", "cmd": "sudo apt install build-essential"}],
        "uninstall": [{"need": "apt", "cmd": "sudo apt remove build-essential"}],
        "update": [{"need": "apt", "cmd": "sudo apt install --only-upgrade build-essential"}],
    },
    "python-venv": {
        "names": ["python venv", "python3 venv", "python3-venv"],
        "desc": "Python venv",
        "check": "",
        "methods": [{"need": "apt", "cmd": "sudo apt install python3-venv"}],
        "uninstall": [{"need": "apt", "cmd": "sudo apt remove python3-venv"}],
        "update": [{"need": "apt", "cmd": "sudo apt install --only-upgrade python3-venv"}],
    },
    "pipx": {
        "names": ["pipx"],
        "desc": "pipx",
        "check": "pipx",
        "methods": [{"need": "apt", "cmd": "sudo apt install pipx"}],
        "uninstall": [{"need": "apt", "cmd": "sudo apt remove pipx"}],
        "update": [{"need": "apt", "cmd": "sudo apt install --only-upgrade pipx"}],
    },
    "nodejs": {
        "names": ["node", "nodejs", "node.js"],
        "desc": "Node.js",
        "check": "node",
        "methods": [
            {"need": "apt", "cmd": "sudo apt install nodejs npm"},
            {"need": "brew", "cmd": "brew install node"},
        ],
        "uninstall": [
            {"need": "apt", "cmd": "sudo apt remove nodejs npm"},
            {"need": "brew", "cmd": "brew uninstall node"},
        ],
        "update": [
            {"need": "apt", "cmd": "sudo apt install --only-upgrade nodejs npm"},
            {"need": "brew", "cmd": "brew upgrade node"},
        ],
    },
    "docker": {
        "names": ["docker"],
        "desc": "Docker",
        "check": "docker",
        "methods": [
            {"need": "apt", "cmd": "sudo apt install docker.io"},
            {"need": "brew", "cmd": "brew install --cask docker"},
        ],
        "uninstall": [
            {"need": "apt", "cmd": "sudo apt remove docker.io"},
            {"need": "brew", "cmd": "brew uninstall --cask docker"},
        ],
        "update": [
            {"need": "apt", "cmd": "sudo apt install --only-upgrade docker.io"},
            {"need": "brew", "cmd": "brew upgrade --cask docker"},
        ],
        "note": "add yourself to the docker group to run it without sudo",
    },
    "gh": {
        "names": ["gh", "github cli"],
        "desc": "GitHub CLI",
        "check": "gh",
        "methods": [
            {"need": "apt", "cmd": "sudo apt install gh"},
            {"need": "brew", "cmd": "brew install gh"},
        ],
        "uninstall": [
            {"need": "apt", "cmd": "sudo apt remove gh"},
            {"need": "brew", "cmd": "brew uninstall gh"},
        ],
        "update": [
            {"need": "apt", "cmd": "sudo apt install --only-upgrade gh"},
            {"need": "brew", "cmd": "brew upgrade gh"},
        ],
    },
    "nvtop": {
        "names": ["nvtop"],
        "desc": "nvtop",
        "check": "nvtop",
        "methods": [{"need": "apt", "cmd": "sudo apt install nvtop"}],
        "uninstall": [{"need": "apt", "cmd": "sudo apt remove nvtop"}],
        "update": [{"need": "apt", "cmd": "sudo apt install --only-upgrade nvtop"}],
    },
    "net-tools": {
        "names": ["ifconfig", "net-tools"],
        "desc": "net-tools",
        "check": "ifconfig",
        "methods": [{"need": "apt", "cmd": "sudo apt install net-tools"}],
        "uninstall": [{"need": "apt", "cmd": "sudo apt remove net-tools"}],
        "update": [{"need": "apt", "cmd": "sudo apt install --only-upgrade net-tools"}],
    },
    "tree": {
        "names": ["tree"],
        "desc": "tree",
        "check": "tree",
        "methods": [
            {"need": "apt", "cmd": "sudo apt install tree"},
            {"need": "brew", "cmd": "brew install tree"},
        ],
        "uninstall": [
            {"need": "apt", "cmd": "sudo apt remove tree"},
            {"need": "brew", "cmd": "brew uninstall tree"},
        ],
        "update": [
            {"need": "apt", "cmd": "sudo apt install --only-upgrade tree"},
            {"need": "brew", "cmd": "brew upgrade tree"},
        ],
    },
    "sqlite": {
        "names": ["sqlite", "sqlite3"],
        "desc": "SQLite",
        "check": "sqlite3",
        "methods": [{"need": "apt", "cmd": "sudo apt install sqlite3"}],
        "uninstall": [{"need": "apt", "cmd": "sudo apt remove sqlite3"}],
        "update": [{"need": "apt", "cmd": "sudo apt install --only-upgrade sqlite3"}],
    },
    "nmap": {
        "names": ["nmap"],
        "desc": "Nmap",
        "check": "nmap",
        "methods": [{"need": "apt", "cmd": "sudo apt install nmap"}],
        "uninstall": [{"need": "apt", "cmd": "sudo apt remove nmap"}],
        "update": [{"need": "apt", "cmd": "sudo apt install --only-upgrade nmap"}],
    },
    "rsync": {
        "names": ["rsync"],
        "desc": "rsync",
        "check": "rsync",
        "methods": [{"need": "apt", "cmd": "sudo apt install rsync"}],
        "uninstall": [{"need": "apt", "cmd": "sudo apt remove rsync"}],
        "update": [{"need": "apt", "cmd": "sudo apt install --only-upgrade rsync"}],
    },
    "zstd": {
        "names": ["zstd"],
        "desc": "Zstandard",
        "check": "zstd",
        "methods": [{"need": "apt", "cmd": "sudo apt install zstd"}],
        "uninstall": [{"need": "apt", "cmd": "sudo apt remove zstd"}],
        "update": [{"need": "apt", "cmd": "sudo apt install --only-upgrade zstd"}],
    },
    "unzip": {
        "names": ["unzip"],
        "desc": "unzip",
        "check": "unzip",
        "methods": [{"need": "apt", "cmd": "sudo apt install unzip"}],
        "uninstall": [{"need": "apt", "cmd": "sudo apt remove unzip"}],
        "update": [{"need": "apt", "cmd": "sudo apt install --only-upgrade unzip"}],
    },
    "vscode": {
        "names": ["vscode", "vs code", "visual studio code", "code"],
        "desc": "Visual Studio Code",
        "check": "code",
        "methods": [
            {"need": "snap", "cmd": "sudo snap install code --classic"},
            {"need": "brew", "cmd": "brew install --cask visual-studio-code"},
        ],
        "uninstall": [
            {"need": "snap", "cmd": "sudo snap remove code"},
            {"need": "brew", "cmd": "brew uninstall --cask visual-studio-code"},
        ],
        "update": [
            {"need": "snap", "cmd": "sudo snap refresh code"},
            {"need": "brew", "cmd": "brew upgrade --cask visual-studio-code"},
        ],
    },
}

PATTERNS = [
    {
        "id": "update-system",
        "re": r"^(?:update|upgrade)(?: (?:my|the|all))? (?:system|everything|packages|all packages|all)$",
        "cmd": "sudo apt update && sudo apt upgrade",
        "mac": "brew update && brew upgrade",
        "desc": "update the system",
    },
    {
        "id": "port-user",
        "re": r"^(?:what|who|which)(?: process| program)?(?: is|'s| are)? (?:using|on|listening on) port (?P<port>\d{1,5})$",
        "cmd": "sudo ss -ltnp 'sport = :{port}'",
        "mac": "lsof -nP -iTCP:{port} -sTCP:LISTEN",
        "desc": "show the process that listens on a port",
    },
    {
        "id": "kill-port",
        "re": r"^kill (?:what|who|which|the process|process)(?: is|'s)? (?:on|using|listening on) port (?P<port>\d{1,5})$",
        "cmd": "sudo fuser -k {port}/tcp",
        "mac": "lsof -ti tcp:{port} -sTCP:LISTEN | xargs kill",
        "desc": "kill the process on a port",
    },
    {
        "id": "kill-port-short",
        "re": r"^kill (?:the )?(?:process )?(?:on |using )?port (?P<port>\d{1,5})$",
        "cmd": "sudo fuser -k {port}/tcp",
        "mac": "lsof -ti tcp:{port} -sTCP:LISTEN | xargs kill",
        "desc": "kill the process on a port",
    },
    {
        "id": "open-ports",
        "re": r"^(?:show |list )?(?:open|listening) ports$",
        "cmd": "ss -ltnp",
        "mac": "lsof -nP -iTCP -sTCP:LISTEN",
        "desc": "list listening TCP ports",
    },
    {
        "id": "my-ip",
        "re": r"^(?:my |what is my |show my |what's my )ip(?: address| addr)?$",
        "cmd": "ip -brief addr",
        "mac": "ifconfig | grep 'inet ' | grep -v 127.0.0.1",
        "desc": "show local IP addresses",
    },
    {
        "id": "public-ip",
        "re": r"^(?:my |what is my |show my |what's my )?public ip(?: address)?$",
        "cmd": "curl -s https://ifconfig.me",
        "desc": "show the public IP address",
    },
    {
        "id": "default-route",
        "re": r"^(?:my |show my |what is my |what's my )?(?:default route|gateway|default gateway)$",
        "cmd": "ip route show default",
        "mac": "route -n get default",
        "desc": "show the default route",
    },
    {
        "id": "disk-space",
        "re": r"^(?:show |check )?(?:disk space|free space|disk usage|free disk space)$",
        "cmd": "df -h",
        "desc": "show free disk space",
    },
    {
        "id": "biggest-files",
        "re": r"^(?:show |find |list )?(?:biggest|largest) files(?: here| in this folder| in this directory)?$",
        "cmd": "du -ah . 2>/dev/null | sort -rh | head -n 20",
        "desc": "show the largest files here",
    },
    {
        "id": "folder-sizes",
        "re": r"^(?:show |list )?(?:folder|directory) sizes(?: here| in this folder| in this directory)?$",
        "cmd": "du -h --max-depth=1 . | sort -rh",
        "mac": "du -h -d 1 . | sort -rh",
        "desc": "show folder sizes here",
    },
    {
        "id": "memory-usage",
        "re": r"^(?:show |check )?(?:memory usage|free memory|memory|ram usage|ram)$",
        "cmd": "free -h",
        "mac": "top -l 1 -s 0 | grep PhysMem; vm_stat",
        "desc": "show memory usage",
    },
    {
        "id": "cpu-info",
        "re": r"^(?:show |check )?cpu(?: info| information| details)?$",
        "cmd": "lscpu",
        "mac": "sysctl -n machdep.cpu.brand_string; sysctl hw.ncpu hw.memsize",
        "desc": "show CPU information",
    },
    {
        "id": "gpu-status",
        "re": r"^(?:show |check )?gpu(?: status| usage| info)?$",
        "cmd": "nvidia-smi",
        "mac": "system_profiler SPDisplaysDataType",
        "desc": "show GPU status",
    },
    {
        "id": "temperature",
        "re": r"^(?:show |check )?(?:temperature|temperatures|temp|sensors)$",
        "cmd": "sensors",
        "mac": "sudo powermetrics --samplers thermal -n 1",
        "desc": "show temperatures",
    },
    {
        "id": "uptime",
        "re": r"^(?:show |check )?uptime$",
        "cmd": "uptime",
        "desc": "show uptime",
    },
    {
        "id": "kernel-version",
        "re": r"^(?:show |check )?kernel version$",
        "cmd": "uname -r",
        "desc": "show the kernel version",
    },
    {
        "id": "os-version",
        "re": r"^(?:(?:show |check )?(?:os|ubuntu|linux|system|macos|mac) version|(?:what|which) (?:version of )?macos(?: version)?)$",
        "cmd": "lsb_release -a",
        "mac": "sw_vers",
        "desc": "show the OS version",
    },
    {
        "id": "top-mem",
        "re": r"^(?:show |list )?(?:top )?(?:processes by memory|memory processes|memory hogs)$",
        "cmd": "ps aux --sort=-%mem | head -n 15",
        "mac": "ps aux -m | head -n 15",
        "desc": "show top processes by memory",
    },
    {
        "id": "top-cpu",
        "re": r"^(?:show |list )?(?:top )?(?:processes by cpu|cpu processes|cpu hogs)$",
        "cmd": "ps aux --sort=-%cpu | head -n 15",
        "mac": "ps aux -r | head -n 15",
        "desc": "show top processes by CPU",
    },
    {
        "id": "extract-zip",
        "re": r"^(?:extract|unpack|unzip) (?P<file>\S+\.zip)$",
        "cmd": "unzip {file}",
        "desc": "extract a zip archive",
    },
    {
        "id": "extract-file",
        "re": r"^(?:extract|unpack|unzip) (?P<file>\S+)$",
        "cmd": "tar -xf {file}",
        "desc": "extract an archive",
    },
    {
        "id": "unit-status",
        "re": r"^status of (?P<unit>[a-z0-9][a-z0-9._+@-]*)$",
        "cmd": "systemctl status {unit}",
        "mac": "brew services info {unit}",
        "desc": "show a systemd unit status",
    },
    {
        "id": "unit-status-is",
        "re": r"^is (?P<unit>[a-z0-9][a-z0-9._+@-]*) running$",
        "cmd": "systemctl status {unit}",
        "mac": "brew services info {unit}",
        "desc": "show a systemd unit status",
    },
    {
        "id": "unit-restart",
        "re": r"^restart (?P<unit>[a-z0-9][a-z0-9._+@-]*)$",
        "cmd": "sudo systemctl restart {unit}",
        "mac": "brew services restart {unit}",
        "desc": "restart a systemd unit",
    },
    {
        "id": "unit-logs",
        "re": r"^logs (?:of |for )?(?P<unit>[a-z0-9][a-z0-9._+@-]*)$",
        "cmd": "journalctl -u {unit} -n 100 --no-pager",
        "mac": "log show --last 10m --predicate 'process == \"{unit}\"' --style compact | tail -n 100",
        "desc": "show logs of a systemd unit",
    },
    {
        "id": "failed-services",
        "re": r"^(?:show |list )?failed (?:services|units)$",
        "cmd": "systemctl --failed",
        "mac": "brew services list | grep -v started",
        "desc": "list failed systemd units",
    },
    {
        "id": "ping-host",
        "re": r"^is (?P<host>[a-z0-9][a-z0-9._+@-]*) (?:up|reachable)$",
        "cmd": "ping -c 4 {host}",
        "desc": "ping a host",
    },
    {
        "id": "ping-host-reach",
        "re": r"^can i reach (?P<host>[a-z0-9][a-z0-9._+@-]*)$",
        "cmd": "ping -c 4 {host}",
        "desc": "ping a host",
    },
    {
        "id": "who-logged-in",
        "re": r"^who(?: is logged in| is logged on)?$",
        "cmd": "who",
        "desc": "show who is logged in",
    },
    {
        "id": "reboot",
        "re": r"^(?:reboot|restart (?:the )?(?:system|machine|computer))$",
        "cmd": "sudo reboot",
        "mac": "sudo shutdown -r now",
        "desc": "reboot the system",
    },
    {
        "id": "list-usb",
        "re": r"^(?:list |show )?usb devices$",
        "cmd": "lsusb",
        "mac": "system_profiler SPUSBDataType",
        "desc": "list USB devices",
    },
    {
        "id": "list-disks",
        "re": r"^(?:list |show )?(?:disks|drives|block devices)$",
        "cmd": "lsblk",
        "mac": "diskutil list",
        "desc": "list disks and partitions",
    },
    {
        "id": "wifi-networks",
        "re": r"^(?:list |show )?(?:wifi|wi-fi) networks$",
        "cmd": "nmcli device wifi list",
        "mac": "system_profiler SPAirPortDataType",
        "desc": "list Wi-Fi networks",
    },
    {
        "id": "git-undo-commit",
        "re": r"^git undo (?:the )?last commit$",
        "cmd": "git reset --soft HEAD~1",
        "desc": "undo the last git commit",
    },
    {
        "id": "git-changes",
        "re": r"^(?:git )?(?:what changed|show changes|show git changes)$",
        "cmd": "git status && git diff --stat",
        "desc": "show git status and changed files",
    },
    {
        "id": "git-log",
        "re": r"^git (?:last|show last) (?P<n>\d{1,4}) commits$",
        "cmd": "git log --oneline -n {n}",
        "desc": "show the last N commits",
    },
    {
        "id": "find-files",
        "re": r"^find files named (?P<name>[a-z0-9][a-z0-9._+@-]*)$",
        "cmd": "find . -iname '*{name}*'",
        "desc": "find files by name",
    },
    {
        "id": "grep-files",
        "re": r"^(?:search for|grep for) (?P<name>[a-z0-9][a-z0-9._+@-]*) in files$",
        "cmd": "grep -rn -- {name} .",
        "desc": "search for text in files",
    },
    {
        "id": "docker-ps",
        "re": r"^(?:show |list )?(?:docker )?running containers$",
        "cmd": "docker ps",
        "desc": "list running containers",
    },
    {
        "id": "docker-ps-all",
        "re": r"^(?:show |list )?(?:docker )?all containers$",
        "cmd": "docker ps -a",
        "desc": "list all containers",
    },
    {
        "id": "docker-cleanup",
        "re": r"^docker (?:cleanup|prune)$",
        "cmd": "docker system prune",
        "desc": "remove unused docker data",
    },
    {
        "id": "python-venv",
        "re": r"^(?:make|create) (?:a )?(?:python )?(?:venv|virtual env|virtual environment)$",
        "cmd": "python3 -m venv .venv && source .venv/bin/activate",
        "desc": "create and activate a Python venv",
    },
    {
        "id": "show-path",
        "re": r"^(?:show |print )?(?:my )?path$",
        "cmd": "echo \"$PATH\" | tr ':' '\\n'",
        "desc": "show PATH entries",
    },
    {
        "id": "list-services",
        "re": r"^(?:list |show )?(?:running )?services$",
        "cmd": "systemctl list-units --type=service --state=running",
        "mac": "brew services list",
        "desc": "list running services",
    },
    {
        "id": "battery-status",
        "re": r"^(?:(?:show |check )?battery(?: status| level)?|how much battery (?:is left|do i have))$",
        "cmd": "upower -i \"$(upower -e | grep -m1 BAT)\"",
        "mac": "pmset -g batt",
        "desc": "show battery status",
    },
    {
        "id": "open-folder",
        "re": r"^(?:open (?:this folder|the current folder|this directory|folder|here|in finder|in files)|show this folder in finder|reveal in finder)$",
        "cmd": "xdg-open .",
        "mac": "open .",
        "desc": "open the current folder",
    },
    {
        "id": "flush-dns",
        "re": r"^(?:flush (?:dns|the dns cache)|(?:clear|reset) (?:the )?dns cache)$",
        "cmd": "sudo resolvectl flush-caches",
        "mac": "sudo dscacheutil -flushcache; sudo killall -HUP mDNSResponder",
        "desc": "flush the dns cache",
    },
    {
        "id": "dns-servers",
        "re": r"^(?:(?:show )?(?:my )?dns servers|what are my dns servers|which dns am i using)$",
        "cmd": "resolvectl dns",
        "mac": "scutil --dns | grep 'nameserver\\[' | sort -u",
        "desc": "show dns servers",
    },
    {
        "id": "stay-awake",
        "re": r"^(?:stay awake|keep awake|keep (?:the )?(?:mac|computer) awake|keep the screen on|prevent sleep|(?:dont|don't|do not) sleep)$",
        "cmd": "systemd-inhibit --what=idle:sleep --why=vaanam sleep infinity",
        "mac": "caffeinate -di",
        "desc": "keep the computer awake",
    },
    {
        "id": "hardware-info",
        "re": r"^(?:(?:show )?(?:hardware|system) (?:info|information)|what (?:mac|machine|computer) is this|about this mac)$",
        "cmd": "hostnamectl",
        "mac": "system_profiler SPHardwareDataType",
        "desc": "show hardware information",
    },
    {
        "id": "installed-packages",
        "re": r"^(?:(?:list |show )?installed (?:packages|apps)|what packages are installed|what is installed)$",
        "cmd": "apt list --installed 2>/dev/null | head -n 50",
        "mac": "brew list",
        "desc": "list installed packages",
    },
    {
        "id": "outdated-packages",
        "re": r"^(?:(?:list |show )?outdated(?: packages)?|what is outdated|which packages are outdated|what can be upgraded)$",
        "cmd": "apt list --upgradable",
        "mac": "brew outdated",
        "desc": "list outdated packages",
    },
    {
        "id": "package-cleanup",
        "re": r"^(?:clean (?:package cache|up packages|up the package cache)|clear package cache|remove unused packages)$",
        "cmd": "sudo apt autoremove && sudo apt clean",
        "mac": "brew cleanup",
        "desc": "clean the package cache",
    },
    {
        "id": "system-updates",
        "re": r"^(?:(?:check for )?(?:system|macos|software) updates|check for updates|list system updates)$",
        "cmd": "apt list --upgradable",
        "mac": "softwareupdate -l",
        "desc": "check for system updates",
    },
    {
        "id": "copy-file-clipboard",
        "re": r"^(?:copy (?:the )?(?:file )?|put )(?P<file>\S+) (?:to|on) (?:the )?clipboard$",
        "cmd": "wl-copy < {file}",
        "mac": "pbcopy < {file}",
        "desc": "copy a file to clipboard",
    },
]
