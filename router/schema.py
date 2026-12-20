"""Shared contract for the Vaanam command router model."""

DEV = "You are the command router of a Linux terminal. Answer with one function call."

FUNCTIONS = [
    {"name": "install", "args": ["name"], "slots": {"name": "tool"}, "desc": "install a program"},
    {"name": "uninstall", "args": ["name"], "slots": {"name": "tool"}, "desc": "uninstall a program"},
    {"name": "update_tool", "args": ["name"], "slots": {"name": "tool"}, "desc": "update one program"},
    {"name": "is_installed", "args": ["name"], "slots": {"name": "tool"}, "desc": "is it installed / where is it"},
    {"name": "update_system", "args": [], "slots": {}, "desc": "update all packages"},
    {"name": "reboot", "args": [], "slots": {}, "desc": "reboot the machine"},
    {"name": "port_user", "args": ["port"], "slots": {"port": "port"}, "desc": "what uses a port"},
    {"name": "kill_port", "args": ["port"], "slots": {"port": "port"}, "desc": "stop what uses a port"},
    {"name": "open_ports", "args": [], "slots": {}, "desc": "listening ports"},
    {"name": "my_ip", "args": [], "slots": {}, "desc": "local address"},
    {"name": "public_ip", "args": [], "slots": {}, "desc": "public address"},
    {"name": "default_route", "args": [], "slots": {}, "desc": "gateway"},
    {"name": "wifi_networks", "args": [], "slots": {}, "desc": "list wifi networks"},
    {"name": "ping_host", "args": ["host"], "slots": {"host": "host"}, "desc": "is a host reachable"},
    {"name": "disk_space", "args": [], "slots": {}, "desc": "free disk space"},
    {"name": "biggest_files", "args": [], "slots": {}, "desc": "largest files here"},
    {"name": "folder_sizes", "args": [], "slots": {}, "desc": "size of each folder here"},
    {"name": "memory_usage", "args": [], "slots": {}, "desc": "memory usage"},
    {"name": "cpu_info", "args": [], "slots": {}, "desc": "cpu information"},
    {"name": "gpu_status", "args": [], "slots": {}, "desc": "gpu status"},
    {"name": "temperature", "args": [], "slots": {}, "desc": "temperature sensors"},
    {"name": "uptime", "args": [], "slots": {}, "desc": "uptime"},
    {"name": "kernel_version", "args": [], "slots": {}, "desc": "kernel version"},
    {"name": "os_version", "args": [], "slots": {}, "desc": "os version"},
    {"name": "top_mem", "args": [], "slots": {}, "desc": "processes that use the most memory"},
    {"name": "top_cpu", "args": [], "slots": {}, "desc": "processes that use the most CPU"},
    {"name": "extract", "args": ["file"], "slots": {"file": "file"}, "desc": "unpack an archive"},
    {"name": "unit_status", "args": ["unit"], "slots": {"unit": "unit"}, "desc": "is a service running"},
    {"name": "unit_restart", "args": ["unit"], "slots": {"unit": "unit"}, "desc": "restart a service"},
    {"name": "unit_logs", "args": ["unit"], "slots": {"unit": "unit"}, "desc": "logs of a service"},
    {"name": "failed_services", "args": [], "slots": {}, "desc": "failed services"},
    {"name": "list_services", "args": [], "slots": {}, "desc": "running services"},
    {"name": "who", "args": [], "slots": {}, "desc": "who is logged in"},
    {"name": "list_usb", "args": [], "slots": {}, "desc": "list usb devices"},
    {"name": "list_disks", "args": [], "slots": {}, "desc": "list disks"},
    {"name": "show_path", "args": [], "slots": {}, "desc": "show the PATH variable"},
    {"name": "git_undo_commit", "args": [], "slots": {}, "desc": "undo the last commit, keep the changes"},
    {"name": "git_changes", "args": [], "slots": {}, "desc": "what changed"},
    {"name": "git_log", "args": ["n"], "slots": {"n": "n"}, "desc": "last n commits"},
    {"name": "find_files", "args": ["name"], "slots": {"name": "word"}, "desc": "find files by name"},
    {"name": "grep_files", "args": ["name"], "slots": {"name": "word"}, "desc": "search text in files"},
    {"name": "docker_ps", "args": [], "slots": {}, "desc": "running containers"},
    {"name": "docker_ps_all", "args": [], "slots": {}, "desc": "all containers"},
    {"name": "docker_cleanup", "args": [], "slots": {}, "desc": "remove unused docker data"},
    {"name": "python_venv", "args": [], "slots": {}, "desc": "make and activate a Python virtual environment"},
    {"name": "focus_start", "args": ["goal"], "slots": {"goal": "goal"}, "desc": "start a focus sprint; goal is \"\" when none is given"},
    {"name": "focus_break", "args": [], "slots": {}, "desc": "take a break now"},
    {"name": "focus_skip", "args": [], "slots": {}, "desc": "skip the break / back to work"},
    {"name": "focus_stop", "args": [], "slots": {}, "desc": "leave focus mode"},
    {"name": "focus_where", "args": [], "slots": {}, "desc": "what was I doing"},
    {"name": "focus_jot", "args": ["text"], "slots": {"text": "text"}, "desc": "park a stray thought"},
    {"name": "focus_next", "args": [], "slots": {}, "desc": "the current step is done"},
    {"name": "theme", "args": ["name"], "slots": {"name": "theme"}, "desc": "switch the backdrop theme"},
    {"name": "ssh", "args": ["host"], "slots": {"host": "host"}, "desc": "open an ssh session to a host"},
    {"name": "ping_clusters", "args": ["target"], "slots": {"target": "host"}, "desc": "check the user's clusters; target is \"all\" when none is named"},
    {"name": "shell", "args": [], "slots": {}, "desc": "the line is ALREADY a shell command: pass it on untouched"},
    {"name": "ask", "args": [], "slots": {}, "desc": "a real request that no function above covers"},
]

NAMES = {f["name"] for f in FUNCTIONS}

_BY_NAME = {f["name"]: f for f in FUNCTIONS}


def build_prompt(request: str) -> str:
    """Build the exact prompt text for the router model (no <bos>)."""
    return (
        "<start_of_turn>developer\n" + DEV + "<end_of_turn>\n"
        "<start_of_turn>user\n" + request + "<end_of_turn>\n"
        "<start_of_turn>model\n"
    )


def format_call(name: str, args: dict) -> str:
    """Format one function call in FunctionGemma's native syntax."""
    spec = _BY_NAME.get(name)
    if spec is not None:
        order = spec["args"]
    else:
        order = list(args.keys())
    parts = []
    for key in order:
        value = args.get(key, "")
        if value is None:
            value = ""
        text = str(value).replace("<escape>", "")
        parts.append(key + ":<escape>" + text + "<escape>")
    return "<start_function_call>call:" + name + "{" + ",".join(parts) + "}<end_function_call>"


def parse_call(text: str):
    """Find the first function call in generated text; None if absent or unknown."""
    if not isinstance(text, str):
        return None
    start = text.find("<start_function_call>")
    if start != -1:
        body_start = start + len("<start_function_call>")
    else:
        body_start = 0
    ci = text.find("call:", body_start)
    if ci == -1:
        return None
    name_start = ci + 5
    brace = text.find("{", name_start)
    if brace == -1:
        return None
    name = text[name_start:brace].strip()
    if not name or not all(c.isalnum() or c == "_" for c in name):
        return None
    if name not in NAMES:
        return None
    end_tag = text.find("<end_function_call>", brace + 1)
    limit = end_tag if end_tag != -1 else len(text)
    args = {}
    i = brace + 1
    while i < limit:
        while i < limit and text[i] in " \t\r\n,":
            i += 1
        if i >= limit or text[i] == "}":
            break
        colon = text.find(":", i, limit)
        if colon == -1:
            break
        arg = text[i:colon].strip()
        i = colon + 1
        while i < limit and text[i] in " \t\r\n":
            i += 1
        if text.startswith("<escape>", i):
            i += len("<escape>")
            end_esc = text.find("<escape>", i, limit)
            if end_esc == -1:
                value = text[i:limit]
                i = limit
            else:
                value = text[i:end_esc]
                i = end_esc + len("<escape>")
        else:
            j = i
            while j < limit and text[j] not in ",}":
                j += 1
            value = text[i:j].strip()
            i = j
        if arg:
            args[arg] = value
        while i < limit and text[i] not in ",}":
            i += 1
        if i < limit and text[i] == ",":
            i += 1
        elif i < limit and text[i] == "}":
            break
    return name, args


def _norm_value(value) -> str:
    return " ".join(str(value).strip().lower().split())


def same_call(a, b) -> bool:
    """Compare two (name, args) calls with tolerant value normalization."""
    if a is None or b is None:
        return False
    try:
        name_a, args_a = a
        name_b, args_b = b
    except (TypeError, ValueError):
        return False
    if name_a != name_b:
        return False
    if not isinstance(args_a, dict) or not isinstance(args_b, dict):
        return False
    if set(args_a.keys()) != set(args_b.keys()):
        return False
    for key in args_a:
        if _norm_value(args_a[key]) != _norm_value(args_b[key]):
            return False
    return True
