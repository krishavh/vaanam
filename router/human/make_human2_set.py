"""Second independent check set, written by hand by the supervisor on 2026-12-19 BEFORE round 2 of the
training, and never shown to the model that writes the training data (the first set leaked: I quoted
some of its lines as hints for the data writer). Never used for training."""
import json, os, sys
sys.path.insert(0, os.path.dirname(os.path.dirname(os.path.abspath(__file__))))
import schema
R = [
 ("throw lazygit on here", "install", {"name": "lazygit"}), ("i want neovim", "install", {"name": "neovim"}),
 ("pls install the gh cli", "install", {"name": "gh"}), ("need Postman", "install", {"name": "postman"}),
 ("can you put tailscale on this laptop", "install", {"name": "tailscale"}),
 ("nuke firefox from this machine", "uninstall", {"name": "firefox"}), ("take gimp off", "uninstall", {"name": "gimp"}),
 ("purge mysql-server", "uninstall", {"name": "mysql-server"}),
 ("get the latest codex", "update_tool", {"name": "codex"}), ("my rustup is old update it", "update_tool", {"name": "rustup"}),
 ("refresh yt-dlp to newest", "update_tool", {"name": "yt-dlp"}),
 ("have i got pandoc", "is_installed", {"name": "pandoc"}), ("is there a go compiler here, check for go", "is_installed", {"name": "go"}),
 ("which ffprobe", "shell", {}), ("did i ever install bun", "is_installed", {"name": "bun"}),
 ("patch the whole system", "update_system", {}), ("apply all pending updates", "update_system", {}),
 ("power cycle this pc", "reboot", {}), ("reboot it", "reboot", {}),
 ("who is squatting on 5000", "port_user", {"port": "5000"}), ("what process owns port 11434", "port_user", {"port": "11434"}),
 ("port 443 is taken by what", "port_user", {"port": "443"}),
 ("shoot whatever holds 3001", "kill_port", {"port": "3001"}), ("close port 8888 kill the owner", "kill_port", {"port": "8888"}),
 ("ports in use", "open_ports", {}), ("what is listening right now", "open_ports", {}),
 ("local ip?", "my_ip", {}), ("what address did dhcp give me", "my_ip", {}),
 ("wan ip", "public_ip", {}), ("how does the outside world see my address", "public_ip", {}),
 ("which router am i going through", "default_route", {}), ("gateway address", "default_route", {}),
 ("list nearby access points", "wifi_networks", {}), ("any wifi here", "wifi_networks", {}),
 ("does vega answer", "ping_host", {"host": "vega"}), ("is 198.51.100.7 reachable", "ping_host", {"host": "198.51.100.7"}),
 ("see if build02 responds", "ping_host", {"host": "build02"}), ("ping cache.lab.example for me", "ping_host", {"host": "cache.lab.example"}),
 ("disk full?", "disk_space", {}), ("how many gigs do i have left", "disk_space", {}), ("space left on the drives", "disk_space", {}),
 ("top 20 biggest files in here", "biggest_files", {}), ("which files are huge in this dir", "biggest_files", {}),
 ("folder by folder how much space", "folder_sizes", {}), ("du of each subfolder", "folder_sizes", {}),
 ("ram usage", "memory_usage", {}), ("how much memory am i using", "memory_usage", {}), ("is swap being used", "memory_usage", {}),
 ("processor details", "cpu_info", {}), ("what chip is in this thing", "cpu_info", {}),
 ("nvidia status", "gpu_status", {}), ("vram usage", "gpu_status", {}),
 ("is it overheating", "temperature", {}), ("temps please", "temperature", {}),
 ("how many days since boot", "uptime", {}), ("uptime?", "uptime", {}),
 ("linux kernel?", "kernel_version", {}), ("what kernel release is running", "kernel_version", {}),
 ("os release", "os_version", {}), ("am i on 24.04 or 26.04", "os_version", {}),
 ("biggest memory users", "top_mem", {}), ("something is leaking memory which process", "top_mem", {}),
 ("what is pegging the cores", "top_cpu", {}), ("highest cpu processes", "top_cpu", {}),
 ("decompress photos_2025.tar.bz2", "extract", {"file": "photos_2025.tar.bz2"}), ("pull apart ./dist/app-v3.zip", "extract", {"file": "./dist/app-v3.zip"}),
 ("unpack /tmp/dump.tar", "extract", {"file": "/tmp/dump.tar"}),
 ("is the redis daemon alive", "unit_status", {"unit": "redis"}), ("sshd status", "unit_status", {"unit": "sshd"}),
 ("did tailscaled start", "unit_status", {"unit": "tailscaled"}),
 ("reload and restart prometheus", "unit_restart", {"unit": "prometheus"}), ("give bluetooth a restart", "unit_restart", {"unit": "bluetooth"}),
 ("restart the cups service", "unit_restart", {"unit": "cups"}),
 ("journal for sshd", "unit_logs", {"unit": "sshd"}), ("why did certbot.timer fail show its log", "unit_logs", {"unit": "certbot.timer"}),
 ("tail the output of my-app.service", "unit_logs", {"unit": "my-app.service"}),
 ("which units are in failed state", "failed_services", {}), ("show broken services", "failed_services", {}),
 ("all running daemons", "list_services", {}), ("what systemd services are up", "list_services", {}),
 ("logged in users", "who", {}), ("is someone else connected to this machine", "who", {}),
 ("usb devices", "list_usb", {}), ("did my usb stick show up", "list_usb", {}),
 ("block devices", "list_disks", {}), ("list drives and partitions", "list_disks", {}),
 ("print PATH one per line", "show_path", {}), ("what dirs are on my path", "show_path", {}),
 ("uncommit the last one keep the files", "git_undo_commit", {}), ("i committed too early undo it", "git_undo_commit", {}),
 ("whats modified in this repo", "git_changes", {}), ("anything uncommitted", "git_changes", {}),
 ("recent 8 commits", "git_log", {"n": "8"}), ("give me the last 30 commits", "git_log", {"n": "30"}),
 ("locate files called settings", "find_files", {"name": "settings"}), ("is there a file named Makefile.bak around here", "find_files", {"name": "Makefile.bak"}),
 ("grep the tree for FIXME", "grep_files", {"name": "FIXME"}), ("where do we use get_user in this code", "grep_files", {"name": "get_user"}),
 ("docker containers up right now", "docker_ps", {}), ("which containers are live", "docker_ps", {}),
 ("every container incl exited", "docker_ps_all", {}), ("containers, also the stopped ones", "docker_ps_all", {}),
 ("free docker space", "docker_cleanup", {}), ("prune old docker junk", "docker_cleanup", {}),
 ("new venv here", "python_venv", {}), ("set up a virtualenv for this project and turn it on", "python_venv", {}),
 ("time to focus", "focus_start", {"goal": ""}), ("begin a sprint", "focus_start", {"goal": ""}),
 ("focus sprint on the tax forms", "focus_start", {"goal": "the tax forms"}), ("start a sprint for cleaning the inbox", "focus_start", {"goal": "cleaning the inbox"}),
 ("break time", "focus_break", {}), ("i need to stand up for a bit", "focus_break", {}),
 ("skip break keep going", "focus_skip", {}), ("dont want a break continue", "focus_skip", {}),
 ("end the focus session", "focus_stop", {}), ("quit focus mode", "focus_stop", {}),
 ("remind me what i was working on", "focus_where", {}), ("whats my current task", "focus_where", {}),
 ("jot down buy printer paper", "focus_jot", {"text": "buy printer paper"}), ("remember for later: email the landlord", "focus_jot", {"text": "email the landlord"}),
 ("that step is finished move on", "focus_next", {}), ("step done whats next", "focus_next", {}),
 ("give me the void backdrop", "theme", {"name": "void"}), ("horizon theme", "theme", {"name": "horizon"}), ("change sky to abyss", "theme", {"name": "abyss"}),
 ("log me into vega", "ssh", {"host": "vega"}), ("get a shell on 192.0.2.10", "ssh", {"host": "192.0.2.10"}), ("hop onto atlas-db", "ssh", {"host": "atlas-db"}),
 ("cluster health check", "ping_clusters", {"target": "all"}), ("are all the clusters alive", "ping_clusters", {"target": "all"}),
 ("ping cluster nova", "ping_clusters", {"target": "nova"}),
 ("pwd", "shell", {}), ("git pull --rebase", "shell", {}), ("ps aux | grep python", "shell", {}), ("npm run dev", "shell", {}),
 ("systemctl --user status pipewire", "shell", {}), ("du -sh *", "shell", {}), ("ssh ops@orion", "shell", {}), ("make -j8", "shell", {}),
 ("curl -I https://example.org", "shell", {}), ("vim ~/.bashrc", "shell", {}), ("chmod +x run.sh && ./run.sh", "shell", {}), ("journalctl -xe", "shell", {}),
 ("how do i squash my last three commits", "ask", {}), ("write a bash loop that pings 10 hosts from a file", "ask", {}),
 ("why is my docker build so slow", "ask", {}), ("resize every photo in this folder to 1080p", "ask", {}),
 ("explain the difference between a hard link and a symlink", "ask", {}), ("make me a systemd timer that runs a script hourly", "ask", {}),
 ("find duplicate files and delete the copies", "ask", {}), ("whats a good name for my cat", "ask", {}),
 ("translate this error into plain english: segmentation fault core dumped", "ask", {}), ("add my user to the docker group", "ask", {}),
]
out = os.path.join(os.path.dirname(os.path.abspath(__file__)), "human2.jsonl")
names = set()
with open(out, "w") as f:
    for text, fn, args in R:
        assert fn in schema.NAMES, fn
        spec = [x for x in schema.FUNCTIONS if x["name"] == fn][0]
        assert list(args) == list(spec["args"]), (text, fn, args, spec["args"])
        names.add(fn)
        f.write(json.dumps({"text": text, "fn": fn, "args": args, "call": schema.format_call(fn, args), "style": "human2", "tid": "human2"}) + "\n")
print(len(R), "rows,", len(names), "of", len(schema.NAMES), "functions; missing:", sorted(schema.NAMES - names))
