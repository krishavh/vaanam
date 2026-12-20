"""Third check set = the FINAL exam. Written by hand by the supervisor on 2026-12-19 while round 2 was
training, before any round-2 output was seen. Not used for training, not used to tune the decoder rules,
not quoted in any hint to the data writer. Run it once, at the end."""
import json, os, sys
sys.path.insert(0, os.path.dirname(os.path.dirname(os.path.abspath(__file__))))
import schema
R = [
 ("add htop pls", "install", {"name": "htop"}), ("i need sqlite3 here", "install", {"name": "sqlite3"}),
 ("could you install Visual Studio Code", "install", {"name": "visual studio code"}), ("grab fzf for me", "install", {"name": "fzf"}),
 ("delete vlc from my system", "uninstall", {"name": "vlc"}), ("remove the zoom app", "uninstall", {"name": "zoom"}),
 ("update gemini to the newest", "update_tool", {"name": "gemini"}), ("upgrade only docker", "update_tool", {"name": "docker"}),
 ("is curl installed", "is_installed", {"name": "curl"}), ("do we have kubectl on this box", "is_installed", {"name": "kubectl"}),
 ("run all system updates", "update_system", {}), ("update my packages", "update_system", {}),
 ("please reboot", "reboot", {}), ("restart the machine", "reboot", {}),
 ("what is running on 6379", "port_user", {"port": "6379"}), ("find out who uses port 9000", "port_user", {"port": "9000"}),
 ("kill the process on port 4200", "kill_port", {"port": "4200"}), ("port 7860 is stuck free it", "kill_port", {"port": "7860"}),
 ("show open ports", "open_ports", {}), ("which ports are bound", "open_ports", {}),
 ("my ip address", "my_ip", {}), ("what is this machines ip", "my_ip", {}),
 ("public ip please", "public_ip", {}), ("my internet facing address", "public_ip", {}),
 ("default gateway?", "default_route", {}), ("show me my default route", "default_route", {}),
 ("wifi scan", "wifi_networks", {}), ("what wireless networks can i see", "wifi_networks", {}),
 ("is nova4 online", "ping_host", {"host": "nova4"}), ("can you ping 192.0.2.99", "ping_host", {"host": "192.0.2.99"}),
 ("check that web01.lab.example is reachable", "ping_host", {"host": "web01.lab.example"}),
 ("how full is my disk", "disk_space", {}), ("remaining storage", "disk_space", {}),
 ("show the largest files here", "biggest_files", {}), ("what are the heaviest files in this folder", "biggest_files", {}),
 ("sizes of the folders here", "folder_sizes", {}), ("which directory is the biggest in here", "folder_sizes", {}),
 ("free memory", "memory_usage", {}), ("how much ram do i have left", "memory_usage", {}),
 ("cpu model", "cpu_info", {}), ("number of cpu threads", "cpu_info", {}),
 ("check the gpu", "gpu_status", {}), ("gpu memory and load", "gpu_status", {}),
 ("how warm is the cpu", "temperature", {}), ("show temperatures", "temperature", {}),
 ("how long since the last restart", "uptime", {}), ("system uptime", "uptime", {}),
 ("show kernel version", "kernel_version", {}), ("which linux kernel is this", "kernel_version", {}),
 ("what version of ubuntu am i running", "os_version", {}), ("distro info", "os_version", {}),
 ("which programs use the most ram", "top_mem", {}), ("memory hogs", "top_mem", {}),
 ("what is using all the cpu", "top_cpu", {}), ("top cpu processes", "top_cpu", {}),
 ("extract archive.zip", "extract", {"file": "archive.zip"}), ("unpack ~/Downloads/theme-pack_v2.tar.gz", "extract", {"file": "~/Downloads/theme-pack_v2.tar.gz"}),
 ("can you open models.tar.xz", "extract", {"file": "models.tar.xz"}),
 ("is postgresql running", "unit_status", {"unit": "postgresql"}), ("check the nginx service", "unit_status", {"unit": "nginx"}),
 ("restart docker", "unit_restart", {"unit": "docker"}), ("restart the grafana service please", "unit_restart", {"unit": "grafana"}),
 ("show logs for docker", "unit_logs", {"unit": "docker"}), ("what does the journal say about nginx", "unit_logs", {"unit": "nginx"}),
 ("list failed units", "failed_services", {}), ("did any service fail", "failed_services", {}),
 ("show running services", "list_services", {}), ("which services are active", "list_services", {}),
 ("who else is logged in", "who", {}), ("show logged in users", "who", {}),
 ("show usb devices", "list_usb", {}), ("whats connected over usb", "list_usb", {}),
 ("list my disks", "list_disks", {}), ("show partitions", "list_disks", {}),
 ("print my PATH", "show_path", {}), ("what is in my path variable", "show_path", {}),
 ("undo last commit", "git_undo_commit", {}), ("take back my last commit but keep the code", "git_undo_commit", {}),
 ("what changed in the repo", "git_changes", {}), ("show my local changes", "git_changes", {}),
 ("show the last 10 commits", "git_log", {"n": "10"}), ("last 3 commits please", "git_log", {"n": "3"}),
 ("find files named report", "find_files", {"name": "report"}), ("look for a file called config.yaml", "find_files", {"name": "config.yaml"}),
 ("search the files for password", "grep_files", {"name": "password"}), ("which files contain the word deprecated", "grep_files", {"name": "deprecated"}),
 ("show running containers", "docker_ps", {}), ("what docker containers are up", "docker_ps", {}),
 ("show all docker containers", "docker_ps_all", {}), ("list containers including stopped", "docker_ps_all", {}),
 ("docker prune", "docker_cleanup", {}), ("clean up unused docker stuff", "docker_cleanup", {}),
 ("create a venv", "python_venv", {}), ("make a python virtual env here", "python_venv", {}),
 ("start focus", "focus_start", {"goal": ""}), ("start a sprint", "focus_start", {"goal": ""}),
 ("focus on the quarterly report", "focus_start", {"goal": "the quarterly report"}), ("lets do a sprint on refactoring auth", "focus_start", {"goal": "refactoring auth"}),
 ("take a break", "focus_break", {}), ("i want my break now", "focus_break", {}),
 ("skip this break", "focus_skip", {}), ("no break, back to it", "focus_skip", {}),
 ("stop focusing", "focus_stop", {}), ("exit focus mode", "focus_stop", {}),
 ("what am i supposed to be doing", "focus_where", {}), ("what was my goal again", "focus_where", {}),
 ("park this thought: order new headphones", "focus_jot", {"text": "order new headphones"}), ("note for later water the plants", "focus_jot", {"text": "water the plants"}),
 ("finished this step", "focus_next", {}), ("go to the next step", "focus_next", {}),
 ("set theme to nebula", "theme", {"name": "nebula"}), ("ember theme please", "theme", {"name": "ember"}), ("i want the aurora one", "theme", {"name": "aurora"}),
 ("ssh to orion", "ssh", {"host": "orion"}), ("open a session on nova1", "ssh", {"host": "nova1"}), ("connect me to db.lab.example", "ssh", {"host": "db.lab.example"}),
 ("check my clusters", "ping_clusters", {"target": "all"}), ("ping all clusters", "ping_clusters", {"target": "all"}), ("is cluster orion up", "ping_clusters", {"target": "orion"}),
 ("cd ..", "shell", {}), ("git diff HEAD~1", "shell", {}), ("docker compose up -d", "shell", {}), ("python3 app.py --port 8080", "shell", {}),
 ("ls | wc -l", "shell", {}), ("sudo systemctl restart nginx", "shell", {}), ("cargo build --release", "shell", {}), ("top", "shell", {}),
 ("how do i exit vim", "ask", {}), ("write a script that backs up my home folder to an external drive", "ask", {}),
 ("why is my wifi slow", "ask", {}), ("convert video.mov to mp4", "ask", {}),
 ("what does this awk command do", "ask", {}), ("set up nginx as a reverse proxy for port 3000", "ask", {}),
 ("whats the weather like", "ask", {}), ("generate an ssh key and add it to github", "ask", {}),
]
out = os.path.join(os.path.dirname(os.path.abspath(__file__)), "human3.jsonl")
names = set()
with open(out, "w") as f:
    for text, fn, args in R:
        assert fn in schema.NAMES, fn
        spec = [x for x in schema.FUNCTIONS if x["name"] == fn][0]
        assert list(args) == list(spec["args"]), (text, fn, args, spec["args"])
        names.add(fn)
        f.write(json.dumps({"text": text, "fn": fn, "args": args, "call": schema.format_call(fn, args), "style": "human3", "tid": "human3"}) + "\n")
print(len(R), "rows,", len(names), "of", len(schema.NAMES), "functions; missing:", sorted(schema.NAMES - names))
