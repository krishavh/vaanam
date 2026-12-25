# Vaanam: the guide

Everything in detail. The short version is the [README](../README.md).

Vaanam means sky in Tamil. A GPU-drawn sky fills the whole window, and a real VTE terminal sits on
frosted glass above it. The backdrop reacts to typing, output and the bell. It is built for people who
live in SSH sessions and talk to local AI servers.

The main build is the **Rust window** (`rust/app`: Rust, GTK 4, VTE; Linux and macOS). The first
version, the Python window (`vaanam/`: GTK 3, Linux only), stays in the repository. The table under
"Rust window" shows what each one has.

![Vaanam: a terminal with an aurora sky, a grey suggestion after the cursor and a side panel](../site/img/hero.png)

## New in 0.9.5: the kolam stands still, and an update button

- **The big kolam does not shake any more.** With the side panel open it jumped about 150 pixels to and fro in every picture, on
  the Mac and on Linux. One wrong comparison made it step back each time it had arrived. Its turning is even now too: a late
  picture does not show, and when nobody types it turns more slowly.
- **Update with one press, restart with one press.** The button at the top right tells you when a new version is there. After the
  restart your tabs, shells and running programs are still there. See [Update](#update).
- **Text is easy to read on every sky.** The reading light, which dims the picture behind the text, lay on the wrong half of a split
  window and was too weak for a few lines. Now it lies on the text.

## New in 0.9.4: your shells do not end with the window

- **Nothing shakes the window.** The impact of the big meteors is gone, and the big meteors are off. The side panel has a fixed
  width, so its numbers cannot move the terminal.
- **A window that dies does not take your shells with it.** When the window ends with an error or is killed (`kill -9`,
  Force Quit), the programs in all tabs run on. Open Vaanam again within ten minutes and they are back in their tabs and panes, still running.
  A window that you close yourself ends its shells as before. After a restart of the computer, or when the memory is
  full, the tabs and their text come back, not the programs.
- **A clearer screen.** Each command stands on a band of light, so you find it between the output; a failed one is red. The
  search window, the settings and the table view have readable letters on a quiet ground, and the table is as high as its rows.
- **Errors that ended the window are repaired.** A command that ran for 5 seconds or more could end the window 4 seconds later. The
  same happened with a file name in Tamil or another script after `>` or after a number, with a change of tabs soon after a
  tab closed, with a click on *Size* in the table view, and when the terminal that started Vaanam was closed.
- **One broken feature stays one broken feature.** The callbacks of the window have a net now. An error goes to
  `~/.local/share/vaanam/crash.log` (private, never sent), and the window goes on.
- **Closing a tab ends its programs.** They ran on, unseen, until the window closed. And a tab that runs a shell script asks
  before it closes, the same as for other programs.
- **Your settings are safe.** An update leaves a `config.json` with a small mistake alone. A linked settings file stays a link.
  A second window does not write over the tabs of the first; it saves its own when the first one is closed. All tabs come back, not only the first twelve.
- **Passwords.** What you type at a password prompt was saved as a command in the day file in rare cases (after a repeated
  command). That is repaired, and the filter for secrets knows `DB_PASSWORD=`, `GITHUB_TOKEN=` and the like. To delete what an
  older version saved: `rm ~/.local/share/vaanam/day.jsonl` (your stars of the last 90 days go too).
- **Network folders** that stop answering do not freeze the window.
- The suggestions know the programs that are installed on your computer, and links to folders.
- Mac: **Cmd+Enter** takes the command for your words and asks the AI, in place of Ctrl+Enter. Cmd+Right goes to the end of the line. `kill port 3000` ends only the server. The side panel rests while the window
  is hidden. An update builds the published release, and the old app goes only after the new one runs.
- Vi mode: Esc goes to the shell at the first press.

## New in 0.9.3

- The side panel stands still. Its list of busy programs got longer and shorter in every second, most of all on a quiet
  Mac, and moved the kolam under it up and down. Now the four rows keep their place and the values change calmly.
- A new icon: a dotted kolam in amber, with the prompt in the middle. On Omarchy the icon stays in the colours of your theme.

## New in 0.9.2

- The update in place works for every copy on Linux: also a `.deb`, an Arch package and one that you built. See [Update](#update).

## New in 0.9.1

- Update in place: `vaanam --update`, or *Update Vaanam* in the one bar. See [Update](#update).
- macOS: the open side panel does not make the window lay itself out again every second any more. This was the
  likely cause of a jerk once a second.
- macOS: the window does not tremble any more when a big meteor passes.

## New in 0.9.0

- Omarchy: Vaanam follows the theme of the desktop, dark or light, and can be the default terminal.
  See [Vaanam on Omarchy](OMARCHY.md).
- `-e PROGRAM`, `--app-id`, `--title` and `--working-directory`, as other terminals have them.
- No title bar and no round corners on Hyprland, sway, niri and river.
- `Alt+arrow`, `Alt+digit` and `Ctrl+PageUp`/`PageDown` go to the program while Vaanam has only one pane or tab, and
  `Ctrl+Space` while a program runs.

## New in 0.8.0

- Kolam is the default sky, drawn new: a heart, a braid and a ring of petals that turn against each other. Lines go
  over and under. It turns faster while you type and while output runs (`reactive`).
- The kolam of today comes into the wheel now and then, or your own one. See [Skies and kolam](#skies-and-kolam).
- No "config reloaded" message any more when you only change the sky.
- Many repairs from a review of the whole program. The list is in the release notes.

## New in 0.7.0

- Settings window: one place for look, text, helpers, window and privacy. See [Settings window](#settings-window).
- Lens: the last output as a table. See [Lens](#lens).
- Pick a text with letters. See [Pick a text with letters](#pick-a-text-with-letters).
- Completion list. See [Completion list](#completion-list).
- Postcard. See [Postcard](#postcard).
- Nine new skies and Kolam of the day. See [Skies and kolam](#skies-and-kolam).
- One bar: project tasks and snippets. See [One bar and snippets](#one-bar-and-snippets).
- Tabs: names, order, close. See [Tabs](#tabs).
- Commands on screen: command on top, map, expected time. See [Commands on screen](#commands-on-screen).
- Marks, suggestions and badges stay on their row after `clear` and after more than 10 000 lines.
- The window is dark on a light desktop too.
- The installer now names the program `vaanam`.
- Linux packages (.deb and .tar.gz).

## What it does

- Star map, fix-it and the sky answers: the window knows each command, its result and its time.
  See "The window knows your commands" below.
- Focus mode, made for ADHD (Ctrl+Shift+G): 15 minute sprints with a calm time bar, stand-up
  breaks, one pinned goal split into small steps, one key to park a stray thought, and "where was
  I" when you come back. See "Focus mode" below.
- Kolam, the default sky: a living kolam of three parts that turn against each other and change all the time.
  Ctrl+Alt+K, Cmd+Shift+K or the button at the top switches to another sky and back.
- Big meteors are off. `"meteor_every": 6` brings one about every 6 minutes, more often on the nights of the real yearly
  showers, never in a focus sprint. The window never shakes.
- Reading light: the sky steps back where text is (`reading_light`).
- Live sky: the theme "Ursid" is an evening with a meteor shower. The theme "Sky" follows the real time of day (dawn, noon, sunset, night with moon
  and stars). Nine more scenes: Singularity, Monsoon, Aurora, Nebula, Horizon, Abyss, Ember, Void, Mecha (a machine world
  at dusk, with colossal walking machines, a gear moon and a glowing hex floor).
- Nine new skies from Tamil poems beside Kolam: Karthigai (oil lamps), Kurinji (honey light over blue flowers), Mullai (jasmine vine after rain), Marutham (lotus of light on water), Neithal (a crab draws on the beach, the wave takes it), Paalai (glowing cracks), Margazhi (rice flour before dawn), Koodal (a finger in moonlit sand), Vizha (festival street).
- Kolam of the day (Ctrl+Alt+O, Cmd+Shift+O): each day has its own kolam in the side panel; each command draws a part of its line; your usual number of commands completes it (30 to 160, from your last days; 40 at the start). Click it or press the key: the big view with the last 28 days; S saves a picture, SVG too. The day starts at 04:00. Off: `"kolam_day": false`.
- Tabs, split panes, grid layout, scrollback search, zen mode, session restore (tabs come back in their
  folders).
- SSH picker (Ctrl+Shift+S): fuzzy list from `~/.ssh/config`, recent hosts first; a colored badge on
  every pane that is in an ssh session; the accent color changes with the host.
- Clusters: a HUD panel with live reachability and latency of your servers; click a row to connect;
  open all of them in a grid; broadcast typing to all panes (Ctrl+Shift+B).
- Voice (Ctrl+Shift+M): "ping nova one", "connect to orion", "open all clusters", "split right",
  "switch to the ember theme", "status", or a free question that becomes a shell command suggestion.
  Speech runs on local Wyoming servers (faster-whisper, piper); nothing leaves your machine.
- Local AI (Ctrl+Shift+Space): ask for a command in plain words, explain the selection or the last
  output (Ctrl+Shift+X). Any OpenAI-compatible server. A suggested command is only inserted, never run
  by itself.
- Type-ahead ghost text: while you type, the rest of a known command appears in grey after the
  cursor. Tab, Right arrow or End accepts it, Ctrl+Right accepts one word, Esc hides it. The line is
  read from the screen, so passwords are never seen.
- Plain English at the prompt: type `install codex` or `what is using port 8080` and press
  Ctrl+Enter; the command is inserted, never run.
- Smooth backdrop: frames follow the display's frame clock, so motion is even and the frame rate does
  not change while you type (focused = `fps`, not focused = `idle_fps`).
- Alerts when a long command ends in a background tab or while the window has no focus.
- Small: about 60 MB of own memory, installed size about 1 MB, no pip packages. It draws no frames
  when minimized.

## The window knows your commands

- **Shell events.** The window starts bash and zsh with small hooks, so it knows each command, its
  result and its time. bash: `--rcfile` with a script that reads your `.bashrc` first. zsh:
  `ZDOTDIR` points to a start file that gives your own `ZDOTDIR` back at once. Files:
  `~/.local/share/vaanam/shell/`. Needs VTE 0.78. Other shells work as before, without these
  features. Switch: `"shell_integration": false`, or `VAANAM_SHELL_INTEGRATION=0` for one start. A
  command that starts with a space is private: the hooks send no text for it.
- **Fix-it.** After a failed command the repaired one shows in grey on the empty prompt; Tab takes
  it, Enter still runs it. Rules only, no model, no network. Examples: `gti status` -> `git status`;
  `cat ntoes.txt` -> `cat notes.txt` when that file exists; `mkdir a/b/c` -> `mkdir -p a/b/c`;
  `git push` without upstream -> the command that git prints; port in use -> the command that shows
  the program on that port; a missing Python module -> its install command. The output of a program
  is not trusted: only plain words from it can reach the suggestion. It never offers a delete and
  never adds sudo to an unknown program. `vaanam-rs --fix "LINE" --exit N < output` asks the same
  rules. Switch: `"fix_it": false`.
- **Next step.** After a command that worked, the likely next one shows in grey, learned from your
  own past on this computer (it must have followed at least twice), plus a few habits: `git add` ->
  `git commit -m "`, `git clone X` -> `cd X`. Switch: `"next_step": false`.
- **The sky answers.** A shooting star when a command of 2 s or more works; a slow warm glow from
  below when one fails; a small moon that crosses the sky and fills up while a program shows
  progress (percent, `12/340`, a bar). Switch: `"sky_moments": false`.
- **Settings window** (Ctrl+, Cmd+,): five pages: Look, Text, Helpers, Window, Privacy; a search field; pictures of all skies; a change works at once (a few say "after a restart"); it writes `config.json`, unknown keys in the file stay. A round arrow puts a value back to the default. See [Settings window](#settings-window).
- **Lens** (Ctrl+Shift+Enter, Cmd+Shift+L): the last output as a table. See [Lens](#lens).
- **Pick a text with letters** (Ctrl+Shift+R, Cmd+J): letters stand on links, paths, hashes and numbers on the screen. Type the letter: copy. Shift and the letter: put it on the line. Alt and the letter: open it. See [Pick a text with letters](#pick-a-text-with-letters).
- **Completion list** (Ctrl+Space, Ctrl+Space or Cmd+.): files, branches, sub-commands, hosts. Up, Down, Enter. See [Completion list](#completion-list).
- **Postcard** (Ctrl+Alt+P, Cmd+Shift+P): the last command and its output (or the selection) as a picture on your sky, saved in Pictures/Vaanam and on the clipboard. When the text may hold a secret it asks: press again within 4 seconds. See [Postcard](#postcard).
- **Commands on screen:** the command stays on top while you scroll its output; a small map at the right edge shows your commands, red = failed; click = go there. A command that ran three times or more before shows how long it will still take. See [Commands on screen](#commands-on-screen).
- **Tabs:** double click = a name of your own (an empty name gives the automatic one back), drag = another order, middle click = close; a small sign shows running, good, failed. See [Tabs](#tabs).
- **Star map** (Ctrl+Shift+L, Cmd+Shift+S). Each command of the day is a star, each folder a
  constellation, red = failed. Arrows walk, typing filters, Enter puts the command on the prompt,
  Ctrl+C / Cmd+C copies it, Alt+Enter goes to its folder, Page Up / Page Down shows another day.
  The day starts at 04:00. The data is one file, `~/.local/share/vaanam/day.jsonl`, mode 600, 90
  days; lines that look like they hold a secret, and private lines, are not stored. Switch:
  `"day_stars": false`.
- **Your day in the sky.** The same stars shine faintly behind the terminal, at the same places as in
  the star map. By the evening the sky holds your day. Switch: `"sky_stars": false`.
- **Where you were.** After a pause of 3 hours or more, the first prompt shows a small card: the
  folder, how long you worked, and where it stopped (a failed test, a commit without a push). Tab
  takes you back to that folder. Switch: `"recap": false`.
- **One bar** (Cmd+K, Ctrl+Shift+P). One field for actions, commands of your past, ssh hosts, folders
  and skies; it also calculates. First character chooses a kind: `>` actions, `$` commands, `@`
  hosts, `~` folders, `:` skies. It also lists the tasks of the project folder (test, build, run,
  lint) and your snippets. "Save the last command as a snippet" is an action in the bar. A snippet
  with `<name>` puts the cursor there. Switch: `"one_bar": false` gives the old list. F1 / Cmd+/
  still opens the key list.
- **Calculator.** `=3*47` shows `= 141` after the cursor; Ctrl+Enter (macOS: Cmd+Enter) copies
  it. Also `= 15% of 240`, `= 2 gib in mb`, `= 100 c in f`, `= 255 in hex`, `= now + 3 days`, a unix
  time, `= #7aa2f7`.
- **Jump and copy.** Ctrl+Shift+Up / Down (Cmd+Up / Cmd+Down) jumps between commands; Ctrl+Shift+O
  (Cmd+Shift+C) copies the last output. Small signs at the right edge show the exit code and long
  times. Switch: `"badges": false`.
- **Peek.** Hold Ctrl (Cmd) and rest the pointer on a file name: a card shows the text, picture or
  folder. Ctrl+Shift+I (Cmd+Y) does it for the last file name on the screen. Files that can hold
  secrets (`.env`, keys) are not shown. Switch: `"peek": false`.
- **Paste guard.** A paste with more than one line waits for a second paste. Switch:
  `"paste_guard": false`. **Drop** a file on the window: its path is typed; a folder on an empty
  prompt gives `cd`.
- **macOS:** a real menu bar, made from the key table.
- Not tested on a Mac yet: all of the above (kit 18). zsh hooks were written by the rules of zsh and
  read twice, but no zsh was on the build machine.

## Settings window

Open it with Ctrl+, (Cmd+,). It has five pages: Look, Text, Helpers, Window and Privacy. A search field finds a setting. The Look page shows pictures of all skies. A change works at once; a few say "after a restart". It writes `config.json`; unknown keys in the file stay. A round arrow puts a value back to the default.

## Lens

Ctrl+Shift+Enter (Cmd+Shift+L) shows the last output as a table. It reads CSV, TSV, JSON, aligned columns (df, ps, docker), Markdown tables, `ls -l` and `key: value`. Click a head to sort. Type to filter: a word, `column:word`, `cpu:>5`. Copy as CSV, Markdown or JSON. At most 20 000 rows. Esc closes.

## Pick a text with letters

Ctrl+Shift+R (Cmd+J) puts letters on links, paths, hashes and numbers on the screen. Type the letter: copy. Shift and the letter: put it on the line. Alt and the letter: open it.

## Completion list

Ctrl+Space (Ctrl+Space or Cmd+.) lists what can come next: files, branches, sub-commands, hosts. Up, Down and Enter choose.

## Postcard

Ctrl+Alt+P (Cmd+Shift+P) makes a picture of the last command and its output (or the selection) on your sky. It is saved in Pictures/Vaanam and on the clipboard. When the text may hold a secret it asks: press again within 4 seconds.

## Tabs

Double click a tab to give it a name of your own. An empty name gives the automatic one back. Drag a tab to change the order. Middle click closes it. A small sign shows running, good or failed.

## Skies and kolam

Nine new skies from Tamil poems sit beside Kolam: Karthigai (oil lamps), Kurinji (honey light over blue flowers), Mullai (jasmine vine after rain), Marutham (lotus of light on water), Neithal (a crab draws on the beach, the wave takes it), Paalai (glowing cracks), Margazhi (rice flour before dawn), Koodal (a finger in moonlit sand), Vizha (festival street).

Kolam of the day (Ctrl+Alt+O, Cmd+Shift+O): each day has its own kolam in the side panel. Each command draws a part of its line. Your usual number of commands completes it (30 to 160, from your last days; 40 at the start). Click it or press the key: the big view with the last 28 days. S saves a picture, SVG too. The day starts at 04:00. Off: `"kolam_day": false`.

**Your own kolam.** Draw one at [vaanam.genwhy.ai](https://vaanam.genwhy.ai/#draw), press *Copy code* and put the text into Settings, Look, *Your own
kolam* (config: `"my_kolam": "d3:1a90438c4"`). It is then every second design in the heart of the wheel. Without a code
the kolam of today is every fourth design; with `"kolam_day": false` there is none.

**Speed.** Settings, Look, *How fast the kolam turns* (`kolam_turn`): 1 is normal, 0 stands still, 5 is the fastest.

The code is short: a letter for the shape (`d3` diamond of radius 3, `s5x5` square, `h2` six sides), then one bit for each
gap between two dots: 1 = the line turns back, 0 = the lines cross.

## One bar and snippets

One bar lists the tasks of the project folder (test, build, run, lint) and your snippets. "Save the last command as a snippet" is an action in the bar. A snippet with `<name>` puts the cursor there.

## Commands on screen

The command stays on top while you scroll its output. A small map at the right edge shows your commands; red = failed; click = go there. A command that ran three times or more before shows how long it will still take.

## Install

### Rust window (Linux)

It needs a Rust toolchain and the GTK 4 and VTE headers (Debian / Ubuntu: `libgtk-4-dev
libvte-2.91-gtk4-dev`). Linux needs GTK 4.12 and VTE 0.76 (Ubuntu 24.04, Debian 13 or newer).
`./install.sh` installs the Rust window as `vaanam`; an old Python window is kept as `vaanam-py`.

```
git clone https://github.com/krishavh/vaanam && cd vaanam
cd rust/app && cargo build --release && cd ../..
./install.sh --rust     # installs vaanam-rs and takes over font and shell from your current terminal
vaanam-rs
```

On Omarchy: [Vaanam on Omarchy](OMARCHY.md).

### Rust window (macOS)

See "macOS" below: `./install-mac.sh` builds it and installs `Vaanam.app`.

### Python window (Linux)

| Distro | Packages |
| --- | --- |
| Debian / Ubuntu | `python3-gi gir1.2-gtk-3.0 gir1.2-vte-2.91 python3-cairo libepoxy0` |
| Fedora | `python3-gobject gtk3 vte291 python3-cairo libepoxy` |
| Arch | `python-gobject gtk3 vte3 python-cairo libepoxy` |

```
./install.sh            # copies the app to ~/.local/share/vaanam, adds a launcher and a menu entry
vaanam --doctor         # shows which optional features work on this machine
```

`./install.sh --link` is developer mode (the installed launcher points at the checkout).
`./install.sh --uninstall` removes the app again but keeps your focus notes (`focus.json` and
`parking-lot.md` in `~/.local/share/vaanam`). `./install.sh --uninstall --purge` removes those too.
To run without installing: `./bin/vaanam`. `--no-import` keeps the installer from reading your
current terminal's settings.

## Update

`vaanam --update` installs the newest release in the place of this one. *Update Vaanam* in the one bar, and in the Help
menu on a Mac, does the same in a new tab. `vaanam --update check` only tells you if there is a newer one.

**The button.** At the top right there is a small arrow. When a newer version is there it becomes *Update to 1.2.3*: press it, and
the installer works in a tab. Then it says *Restart to 1.2.3*: press it, and the new version opens with your tabs, your shells and
the programs in them, still running.

- Your windows and the programs in them go on. A new window has the new version, an open one keeps the old version until
  you press *Restart* or close it. Settings and notes stay.
- A copy of the installer (`get.sh`): replaced in `~/.local` on Linux, built again on a Mac (a few minutes).
- A copy that you built with `install.sh`: the program of the release takes its place.
- A `.deb`: `apt` installs the new one. An Arch package (`vaanam` or `vaanam-bin`): `makepkg` makes the new one and
  `pacman` installs it. These two ask for your password with `sudo`; the others do not need it.
- Every download is checked with its checksum. If something stops with an error, the old version stays and you see why.
- 0.9.0 and older do not have it: use the install line once more. 0.9.1 has it for a copy of the installer only.

## Quick links

Start straight into a session from the command line or the dock icon (right-click):

- `vaanam --ssh HOST` - first terminal already connected (ssh alias, `user@host` or `ssh://[user@]host[:port]`).
- `vaanam --clusters` - open the cluster grid, one pane per configured cluster.
- `vaanam --ssh-picker` - open the SSH picker.

The desktop entry has matching right-click actions: "Connect over SSH" and "Open Cluster Grid".

`python3-gi-cairo` is not needed.

## Plain English, on your machine

Type a request in plain words at the prompt and press Ctrl+Enter (Mac: Cmd+Enter). Vaanam turns it into a shell
command and inserts it. You still press Enter yourself.

| You type | You get |
| --- | --- |
| `what is using port 8080` | `ss -ltnp 'sport = :8080'` |
| `install ripgrep` | `sudo apt install ripgrep` |
| `how big is this folder` | `du -sh .` |
| `find all python files` | `find . -name '*.py'` |
| `show the last 50 lines of app.log` | `tail -n 50 app.log` |
| `which process is eating memory` | `ps aux --sort=-%mem \| head -n 10` |
| `battery status` | `upower -i "$(upower -e \| grep -m1 BAT)"` |
| `flush dns` | `sudo resolvectl flush-caches` |
| `keep the mac awake` | `systemd-inhibit --what=idle:sleep --why=vaanam sleep infinity` |
| `copy notes.txt to clipboard` | `wl-copy < notes.txt` |

Three tiers, tried in this order:

1. Rules and recipes (`vaanam/nl.py`, `vaanam/recipes.py`): patterns and a reviewed recipe book.
   Instant, no model.
2. The on-device router model: FunctionGemma 270M, fine-tuned on 57 request types, run by the
   `vaanam-router` helper (Rust, candle, pure CPU). It picks one function call from a fixed schema.
3. Your AI model, if one is configured (`ai.base_url`).

Safety rules:

- The model never writes a command. It only picks a function name and fills slots.
- The decoder walks the call grammar: a valid function name, and values that are whole words copied
  from the request (ports are digits, themes are theme names).
- `vaanam/routermap.py` builds the command from a reviewed table and the recipes.
- Nothing is run without you pressing Enter.

Numbers (4-core laptop CPU, no GPU):

- Stock FunctionGemma 270M before tuning: 23.1 % exact on a hand-made check set of 169 requests.
- Final model (round 2) with the grammar-locked decoder in `vaanam-router`: 95.6 % exact on the
  final exam (135 hand-made requests, written before round 2, never used for training or for
  tuning the decoder, run once); 95.3 % on 1,784 held-out generated rows (templates and slot
  values not in the training data). Two earlier hand-made sets (153 and 169 requests) score
  94.1 % and 95.9 %, but they were used to tune the decoder rules, so they are not clean.
- 13 of the 135 exam requests are short phrases that also occur word for word in the generated
  training data (for example `wifi scan`); without them the score is 95.1 % on 122. Of the 6 exam
  misses, 3 fall back to `ask` (the request goes to the next tier), 2 lose a value (a focus goal,
  a cluster name) and 1 reads a typed shell command as a request.
- Training data: 4,949 request templates, filled by program into 17,250 training rows and 1,784
  held-out rows (different templates, different slot values). Full fine-tune with frozen token
  embedding, on the CPU: round 1 = 13,248 rows, 828 steps in 88 minutes; round 2 = 17,250 rows,
  1,079 steps in 105 minutes, started from round 1 at half the learning rate. The final model is
  round 2, stored as 16-bit floats (511 MB file).
- Runtime: load 1.0 s, median 0.16 s per request, 90 % under 0.37 s; about 520 MB of memory after
  load, up to about 660 MB in use (the tokenizer alone is 244 MB). The helper stops after 10 idle
  minutes and frees it.

Switch it off with `"suggest": {"model": "off"}` in `~/.config/vaanam/config.json`. Plain English
then uses rules and recipes, and your AI model if one is configured.

## Rust window

The window also exists in Rust (GTK 4, VTE, OpenGL): `rust/app`, binary `vaanam-rs`. It is the
build for macOS, and it will replace the Python window on Linux when it has every feature.

| | Rust window | Python window |
| --- | --- | --- |
| Tabs, 8 skies, zoom, copy / paste | yes | yes |
| Split panes | yes | yes |
| Type-ahead suggestion (Tab takes it) | yes | yes |
| Shortcuts overlay (F1): type, Enter runs the action | yes (with arrow keys) | yes |
| Plain English: rules, recipes, on-device model | yes | yes |
| Side panel (CPU, memory, disk, network) | yes | yes |
| Focus mode (sprints, breaks, parked thoughts) | yes (no sound yet) | yes |
| "Press again to close" when a program runs | yes | not yet |
| Find in scrollback, Ctrl+click links | yes | yes |
| Ask AI for a command, explain the last output | yes | yes |
| ssh picker (hosts from `~/.ssh/config`) | yes | yes |
| Zen mode, broadcast, session restore, first-run hint | yes | yes |
| Persistence: split layout, folder and last screen text of each pane come back | yes | tabs only |
| Shortcut coach ("NEXT TIME · key" after a slow way; stops when learned) | yes | tip only |
| Top bar: tab pills, sky name, buttons for ssh, palette, sky, side panel | yes | yes |
| Takes over font, size, scrollback, cursor from your old terminal | yes | no |
| Quick decisions (`--decide`): is this command destructive? | yes | no |
| Voice commands (local speech to text; a spoken command is typed, never run) | yes | yes |
| Asks before a destructive command runs ("Enter again to run") | yes | no |
| Reloads `config.json` when it changes | yes | no |
| Fix-it and next step | yes | no |
| Star map | yes | no |
| One bar | yes | no |
| "Where you were" card after a pause | yes | no |
| Calculator | yes | no |
| Jump between commands and copy output | yes | no |
| Peek | yes | no |
| Paste guard | yes | no |
| Menu bar (macOS) | yes | no |

Cost on Linux (Iris Xe, 1320x783 window, aurora sky, side panel on): first frame after about
220 ms. The sky draws 30 frames a second while you type, 12 after 8 s of rest (about 2 % of one
core), and stands still after 3 minutes without activity (under 1 %; `still_after` in
`config.json`, 0 = never). A key or new output wakes it. It stops when the window is hidden or
the screen is locked.

Check everything in one go: `bash tools/rscheck.sh` (160 scripted checks, about 9 minutes).

Build on Linux:

```
curl https://sh.rustup.rs | sh
sudo apt install libgtk-4-dev libvte-2.91-gtk4-dev
cd rust/app && cargo build --release && ./target/release/vaanam-rs --self-test
```

`vaanam-rs --help` lists the options. `--script "wait:1500;ghost;keys:echo hi;..."` drives the
window for tests (see `docs/TESTING.md`). The key table, the command table and the recipes are
exported from the Python sources: run `python3 tools/gen_rust_data.py` after you change
`vaanam/keymap.py`, `vaanam/recipes.py` or the command table (`--check` only compares).

`rust/router` is the helper for the on-device model.

### Bring your terminal with you

Vaanam can read the settings of the terminal you use today: font, text size, scrollback,
cursor shape and blink, shell. It reads GNOME Terminal, Ptyxis, kitty, Alacritty, Ghostty,
WezTerm, foot and Konsole on Linux, and iTerm2, Ghostty, WezTerm, kitty and Alacritty on macOS.
It reads local files only; nothing leaves your computer.

```
vaanam-rs --discover            # shows what it found; changes nothing
vaanam-rs --import-terminals    # writes them to config.json, only keys you have not set
vaanam-rs --import-terminals --force   # also replaces keys you set (the old file stays as config.json.bak)
```

### Quick decisions

One small rule engine answers the yes / no questions a terminal meets all day, in a few
microseconds, with no model and no network: is this command destructive, is this paste safe,
does this text hold a secret, does this output look like an error, does a program still run.
Other programs can ask it too (a script, or a coding agent before it runs a shell command):

```
vaanam-rs --decide-run "rm -rf ~"        # prints: confirm rm-root: deletes your home folder (exit code 3)
vaanam-rs --decide-run "ls -la"          # prints: allow (exit code 0)
echo '{"kind":"run","line":"git push --force origin main","strict":true}' | vaanam-rs --decide -
echo '{"kind":"share","text":"export TOKEN=..."}' | vaanam-rs --decide -     # byte ranges to hide
```

Kinds: `run` (levels: 0 none, 1 note, 2 risky, 3 destructive), `paste`, `share`, `output`,
`close`. `"strict": true` turns level 3 into `block`. The rules are in `rust/app/src/decide.rs`.

## macOS

The Mac build is the Rust window. Tested on an M3 Pro (macOS 27, GTK 4.24 and VTE from Homebrew).

```
brew install gtk4 vte3 rust
./install-mac.sh --check     # changes nothing, says what is missing
./install-mac.sh             # builds, installs ~/Applications/Vaanam.app and ~/.local/bin/vaanam
```

Shortcuts use Cmd (Cmd+T, Cmd+W, Cmd+C, Cmd+/ for the overlay). The app is not signed with a
developer certificate: macOS asks once at the first start. Details and known limits:
`docs/MACOS.md`.

Mac text keys: Option+Left and Option+Right move one word, Option+Backspace deletes the word before
the cursor, Option+Delete deletes the word after the cursor. Cmd+Left and Cmd+Right go to the start
or end of the line, Cmd+Backspace deletes to the start of the line. Option+Right takes one word of
the grey suggestion when one shows. Moving between panes by direction is Cmd+Option+Arrow.
`"mac_text_keys": false` turns this off and Option+Arrow moves between panes as before.

Type-ahead knows 40 macOS commands (`open`, `pbcopy`, `defaults`, `mdfind`, `diskutil`, `launchctl`,
`say`, `security` and more), with their common subcommands and options. Plain English has 11 new
macOS requests, each with a Linux command too: `battery status`, `flush dns`, `keep the mac awake`,
`copy notes.txt to clipboard` and others; `macos version` now gives `sw_vers`. Commands that need a
second Enter now include `diskutil zeroDisk /dev/disk4`, `csrutil disable` and `rm -rf ~/Library`.

## Keys

Press **F1** (or type `shortcuts` at the prompt and press Enter) to see this list in the app, with
a search field. On macOS, Ctrl+Shift becomes Cmd for most keys. The table is made from
`vaanam/keymap.py`.

### Start here
| Action | Keys |
| --- | --- |
| Show this list | Ctrl+Shift+/ or F1 |
| Command palette: every action | Ctrl+Shift+P |
| Ask AI for a command | Ctrl+Shift+Space |
| Explain the last output | Ctrl+Shift+X |
| Settings | Ctrl+, |

### Tabs and panes
| Action | Keys |
| --- | --- |
| New tab | Ctrl+Shift+T |
| Close pane or tab | Ctrl+Shift+W |
| Split right | Ctrl+Shift+D |
| Split down | Ctrl+Shift+E |
| Next pane | Alt+Right or Alt+Down |
| Previous pane | Alt+Left or Alt+Up |
| Next tab | Ctrl+PageDown or Ctrl+Tab |
| Previous tab | Ctrl+PageUp or Ctrl+Shift+Tab |
| Go to tab 1 to 9 | Alt+1..9 |

### Type-ahead and plain English
| Action | Keys |
| --- | --- |
| Accept the grey suggestion | Tab or Right or End |
| Accept one word | Ctrl+Right |
| Hide the suggestion | Esc |
| List what can come next | Ctrl+Space |
| Save the last command as a snippet | (no key) |
| Type a request in plain English | (no key) |
| Take the command for your words | Ctrl+Enter |

### Copy, find, zoom
| Action | Keys |
| --- | --- |
| Copy | Ctrl+Shift+C |
| Paste | Ctrl+Shift+V |
| Select all | Ctrl+Shift+A |
| Find in scrollback | Ctrl+Shift+F |
| Open a link | Ctrl+Click |
| Pick a text with letters | Ctrl+Shift+R |
| Postcard of the last command | Ctrl+Alt+P |
| Lens: the last output as a table | Ctrl+Shift+Enter |
| Bigger text | Ctrl++ |
| Smaller text | Ctrl+- |
| Normal text size | Ctrl+0 |

### Look
| Action | Keys |
| --- | --- |
| Next sky | Ctrl+Shift+Y |
| Kolam of the day | Ctrl+Alt+O |
| Kolam mode: living kolams | Ctrl+Alt+K |
| Show or hide the side panel | Ctrl+Shift+H |
| Zen mode: only terminal and sky | Ctrl+Shift+Z |
| Full screen | F11 |

### Focus mode
| Action | Keys |
| --- | --- |
| Start a 15 minute sprint | Ctrl+Shift+G |
| Break now / back to work | Ctrl+Shift+K |
| Park a thought | Ctrl+Shift+J |

### Remote and voice
| Action | Keys |
| --- | --- |
| Connect to a host with SSH | Ctrl+Shift+S |
| Type in all panes at once | Ctrl+Shift+B |
| Voice command | Ctrl+Shift+M |

## Configuration

The file is `~/.config/vaanam/config.json`. Only the keys you change are stored.

```json
{
  "theme": "sky",
  "ai": {
    "base_url": "http://localhost:8000/v1",
    "health_url": "http://localhost:8000/health",
    "label": "LOCAL AI"
  },
  "clusters": [
    {"name": "nova1", "host": "10.0.0.11", "port": 22, "ssh": "nova1",
     "health_url": "http://10.0.0.11:8000/health"},
    {"name": "nova2", "host": "10.0.0.12", "port": 22, "ssh": "nova2"}
  ],
  "voice": {
    "stt_url": "tcp://127.0.0.1:10300",
    "tts_url": "tcp://127.0.0.1:10200",
    "speak": true
  },
  "ssh": {"command": "ssh"},
  "notify_after": 10,
  "sky_time": null
}
```

| Key | Default |
| --- | --- |
| `font` | `"Ubuntu Mono 13"` |
| `font_scale` | `1.0` |
| `fps` | `30` |
| `idle_fps` | `15` |
| `render_scale` | `1.0` (Python window: `0.5`) |
| `meteor_every` (Rust window) | `0`: no big meteors; else the minutes between two |
| `reading_light` (Rust window) | `true` |
| `glass_blur` | `5.0` |
| `dim` | `null` |
| `opacity` | `1.0` |
| `hud` | `true` |
| `reactive` | `true` |
| `scrollback` | `10000` |
| `shell` | `null` |
| `cursor_shape` | `"ibeam"` |
| `cursor_blink` | `true` |
| `restore_session` | `true` |
| `update_check` (Rust window) | `true`: ask GitHub once a day for the newest version number |
| `keep_shells` (Rust window) | `true`: shells live on for ten minutes when the window dies |
| `restore_scrollback` (Rust window) | `true` |
| `restore_lines` (Rust window) | `2000` |
| `confirm_risky` (Rust window) | `true` |
| `mac_text_keys` (Rust window, macOS) | `true` |
| `clusters_interval` | `10` |
| `suggest.enabled` | `true` |
| `suggest.plain_english` | `true` |
| `suggest.tab_accepts` | `true` |
| `suggest.y_nudge` | `0` |
| `shell_integration` (Rust window) | `true` |
| `fix_it` (Rust window) | `true` |
| `next_step` (Rust window) | `true` |
| `sky_moments` (Rust window) | `true` |
| `day_stars` (Rust window) | `true` |
| `sky_stars` (Rust window) | `true` |
| `kolam_day` (Rust window) | `true` |
| `my_kolam` (Rust window) | empty (the kolam of today) |
| `kolam_turn` (Rust window) | 1.0 (0 to 5) |
| `recap` (Rust window) | `true` |
| `one_bar` (Rust window) | `true` |
| `badges` (Rust window) | `true` |
| `peek` (Rust window) | `true` |
| `paste_guard` (Rust window) | `true` |
| `titlebar` (Rust window) | `"sky"`, or `"system"` for the bar of the desktop. On Hyprland, sway, niri and river there is none. |
| `top_row` (Rust window) | `"always"`, or `"tabs"`: the row with tabs and buttons only with two tabs or more |

On Omarchy some defaults are different, so that Vaanam looks like the other terminals there: `theme` `"omarchy"`,
`font` the font of the system, `cursor_shape` `"block"`, `cursor_blink` `false`, `hud` `false`, `top_row` `"tabs"`,
`confirm_close` `false`. See [Vaanam on Omarchy](OMARCHY.md).

`~/.config/vaanam/local.json` is a second, read-only settings file in the same folder. It takes the
same keys as `config.json` and is merged on top of it (dicts deep-merge, lists replace). The app
never writes it, so values managed by hand or by a provisioning script survive when Vaanam rewrites
`config.json`. Example: `{"clusters": [{"name": "nova1", "host": "10.0.0.11", "port": 22}],
"ai": {"base_url": "http://localhost:8000/v1"}}`.

Environment: `VAANAM_AI_URL` / `OPENAI_BASE_URL` and `VAANAM_AI_KEY` / `OPENAI_API_KEY` are used when
the config has no value.

## Voice setup

Voice needs a recorder (`pw-record`, `parecord` or `arecord`) and a speech-to-text server: Wyoming
faster-whisper on port 10300 (the same one Home Assistant uses) or any OpenAI-style
`/audio/transcriptions` endpoint (`voice.stt_url` set to an http URL). Text-to-speech is optional
(Wyoming piper, port 10200). The microphone is open only between Ctrl+Shift+M and the end of the
sentence; a pill at the bottom shows it. `voice.enabled: false` turns it off.

## Focus mode (made for ADHD)

- 15 minute sprints with a calm time bar; the bar never blinks or shouts.
- Stand-up breaks with a breathing card and a spoken line.
- One pinned goal, and small steps (the AI can split the goal into steps).
- Park a stray thought with one key; it goes to a plain text file, never lost.
- "Where was I" after you were away: goal, current step, last command and folder.
- Hyperfocus guard: a gentle reminder after 90 minutes without a real break.
- Optional brown noise while you work.
- Calm visuals: the backdrop dims and the HUD stays out of the way.
- Everything stays on this machine.

Keys: Ctrl+Shift+G focus / goal, Ctrl+Shift+J park a thought, Ctrl+Shift+K break now / back to work.

Voice: "start focus", "focus on write the report", "take a break", "skip break",
"back to work", "stop focus", "where was I", "note buy milk", "next step".

Start in focus mode: `vaanam --focus` (or `vaanam --goal "write the report"`).

Config keys (defaults): `focus.sprint_minutes` 15, `focus.break_minutes` 2,
`focus.long_break_minutes` 10, `focus.sprints_per_set` 4, `focus.auto_break` true,
`focus.auto_next` true, `focus.away_minutes` 5, `focus.hyperfocus_minutes` 90,
`focus.time_scale` 1.0, `focus.sound` true.

## Privacy and safety

No telemetry. The app talks only to the servers in your config and to GitHub. Once a day it asks GitHub for the number of the
newest version, for the update button; the question says nothing about you or your computer (GitHub sees your IP address, as
every web server does). `"update_check": false` switches this off.
AI commands are inserted, not run.
Voice can run window actions and start an ssh session to a host from your own ssh config, nothing
else. Cluster checks are one TCP connect per interval.

The Rust window saves the session to `session.json` in the config folder (mode 600): tabs, split
layout, the folder of each pane and its last screen text (`restore_lines` rows, default 2000).
Text that looks like a key, a token or a private key is replaced with `[hidden]` before it is
written. This is a filter, not a promise: set `"restore_scrollback": false` to save no screen
text, or `"restore_session": false` to save nothing. Shells end when you close the
window. When the window dies, a second small process keeps them for ten minutes and the next window takes them back
(`"keep_shells": false` switches this off); the restored text is shown dim, above a new prompt.

## Performance

Tips: `render_scale` 0.35 and `fps` 20 on weak GPUs; `hud: false`; `reactive: false`. The frame rate
is `fps` when focused and `idle_fps` when not focused; it stops when minimized.

## How it is built

- `app.py` - Gtk.Application, CLI, `--doctor`, `--screenshot`, `--demo`.
- `window.py` - the window: overlay, tabs, panes, HUD, palette, search, voice, intents.
- `shaderbg.py` + `shaders/` - two-pass GL renderer: scene to an offscreen texture, then post.
- `gl.py` - OpenGL 3.3 / GLES 3.0 through ctypes over libepoxy.
- `cairoshim.py` - GTK to pycairo bridge, so `python3-gi-cairo` is not needed.
- `terminal.py` - one VTE terminal pane, transparent, with activity and bell signals.
- `panes.py` - split tree of terminal panes, one per tab.
- `topbar.py` - custom drawn tabs and window buttons.
- `hud.py` - cairo-drawn side panel: machine, clusters, remote host.
- `palette.py` - command palette: actions, AI command, explain, ssh.
- `searchbar.py` - scrollback search bar.
- `hosts.py` - ssh config parsing, recent hosts, ssh argv helpers.
- `clusters.py` - cluster reachability and latency monitor.
- `intents.py` - spoken text to intent (ping, ssh, theme, action, ask).
- `voice.py` - microphone capture, Wyoming / OpenAI speech-to-text, piper TTS.
- `voiceorb.py` - the floating pill that shows the microphone state.
- `ai.py` - OpenAI-compatible streaming client on threads.
- `suggest.py` - type-ahead suggestions (history, PATH, command table, paths, ssh hosts).
- `cmdtable.py` - table of 248 commands with sub commands and flags.
- `ghost.py` - draws the ghost text over the terminal and handles the accept keys.
- `nl.py` - plain-English decision layer (patterns, recipes, package lookups).
- `recipes.py` - reviewed recipe book and request patterns.
- `routermodel.py` - talks to the `vaanam-router` helper over a pipe.
- `routermap.py` - turns a router function call into a shell command.
- `sysmon.py` - `/proc` sampler and cluster health poller.
- `themes.py` - theme colors and scene names.
- `config.py` - JSON config with dotted keys.
- `doctor.py` - checks which optional features work on this machine.

Scenes are plain GLSL files: copy one in `vaanam/shaders/`, add a theme in `themes.py`. Tests:
`tools/checkall.sh`.

## Credits

Vaanam is a home project by a dad and his son (Krishav & Haarith). Most of the code was written
by an open-weight AI model that runs on two small computers at home, from written
specifications, one file or one patch per request. People and an AI assistant wrote the
specifications, the tests and the reviews, and decided what to keep.

Contact: support@genwhy.ai

## License

MIT. See `LICENSE`.
