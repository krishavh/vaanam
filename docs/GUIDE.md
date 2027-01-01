# Vaanam: the guide

Everything in detail. The short version is the [README](../README.md).

Vaanam means sky in Tamil. A GPU-drawn sky fills the whole window, and a real VTE terminal sits on
frosted glass above it. The backdrop reacts to typing, output and the bell. It is built for people who
live in SSH sessions and talk to local AI servers.

The main build is the **Rust window** (`rust/app`: Rust, GTK 4, VTE; Linux and macOS). The first
version, the Python window (`vaanam/`: GTK 3, Linux only), stays in the repository. The table under
"Rust window" shows what each one has.

![Vaanam: a terminal with an aurora sky, a grey suggestion after the cursor and a side panel](../site/img/hero.png)

## New in 0.10.1: a repair for the Mac

- On a Mac, 0.10.0 ended about two seconds after the start, at its first note. That is repaired.
- After two crashes in a row macOS asks about old windows and holds the start. The Mac installer now switches that question off for Vaanam only; `./install-mac.sh --uninstall` takes the setting away again.

## New in 0.10.0: a full terminal

- Zoom one pane with Ctrl+Alt+Z, move a border, make all panes the same size, swap or turn the layout, or move a pane to a tab of its own. See [Tabs, panes and workspaces](#tabs-panes-and-workspaces).
- Find a tab by title, folder or program with Ctrl+Alt+G, open the last closed tab or pane again with Ctrl+Alt+U, move a tab to another window by key or by dragging, and double click a tab to give it a name. See [Tabs, panes and workspaces](#tabs-panes-and-workspaces).
- Save all windows under a name as a workspace and open them again later; nothing runs before you press Enter. Settings, page Profiles, lists the workspaces and can give each one a key. See [Tabs, panes and workspaces](#tabs-panes-and-workspaces).
- Copy mode with Ctrl+Alt+C lets you select text with keys, and search has options over the whole scrollback and all tabs. A copy of a million lines goes on in the background: a sign shows how far it is, and Esc stops it. See [Copy mode and search](#copy-mode-and-search).
- Set scrollback without a limit, open it in a pager with Ctrl+Alt+S, save it as a file, or turn on the session log of a tab. See [Scrollback, pager and session log](#scrollback-pager-and-session-log).
- Choose from 28 text colour schemes with a live preview (Ctrl+Alt+,), import schemes from other terminals, and follow a light or dark desktop. See [Text colours, fonts and profiles](#text-colours-fonts-and-profiles).
- Start a profile with Ctrl+Alt+. and change colours by host or folder with a rule. Settings can make a profile from the tab in front or copy one, and a new tab can keep the profile. See [Text colours, fonts and profiles](#text-colours-fonts-and-profiles).
- Change any key in Settings, page Keys, and add a tmux-style key set with `"key_set": "tmux"`. See [Your own keys](#your-own-keys).
- `vaanam --quick` opens one window that comes and goes, and its shells run on while it is hidden. See [The quick window](#the-quick-window).
- Programs can show pictures in the text: packed data, a part of a picture, above or below the text, and inside tmux. `clear` takes them away. They can also show progress and notes and copy to the clipboard, but a program can never read the clipboard. See [Programs that talk to Vaanam](#programs-that-talk-to-vaanam).
- Programs can ask for every key exactly (the kitty keyboard protocol, all five flags) and for the size of the window in pixels. When such a program dies, the shell gets normal keys again. See [Exact keys and sizes](#exact-keys-and-sizes). On a Mac these are off until you set `"relay": true`; they are not tried there yet.
- On another computer or in a container, the tab shows host and folder, a new tab writes the ssh line, Teach this shell loads the marks into that shell, and `vaanam ssh HOST` does the same from the start. See [Other computers, containers and root shells](#other-computers-containers-and-root-shells).
- Control from scripts with `vaanam ctl` is off until you switch it on. See [Control from scripts](#control-from-scripts).
- Without a mouse, every card has names and roles, Ctrl+F6 moves between areas, and you can choose less motion and high contrast; no real screen reader was run. See [Without a mouse, with a screen reader](#without-a-mouse-with-a-screen-reader).
- `vaanam --completions bash|zsh|fish` prints completions for your shell, and `vaanam --man` prints the man page. See [Install](#install).
- The prompt comes first and the sky opens a moment later, so the window starts faster. See [Rust window](#rust-window).
- Selected text has a dark or light colour that stands out, the marks of commands are readable on light colours, and the last command on top no longer covers the prompt after Ctrl+L or the first row of programs such as `top` and `git log`; the marks go away while a full-screen program is open. Marks of commands that you typed ahead stand on their own rows. See [Commands on screen](#commands-on-screen).
- In a narrow window the tabs keep their place, and the name of the sky and some buttons go away; the one bar has all of them. See [One bar and snippets](#one-bar-and-snippets).
- A closed tab or pane gives its memory back, and a long flood of output holds the window for a shorter time. See [Rust window](#rust-window).
- Marks of commands follow the text while you scroll back, the current search match has a frame and is easy to read, and the sky behind new text gets dark within half a second.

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
  "switch to the ember theme", "status", or a free question that becomes a shell command on the prompt.
  Say "run it" or "yes" and a line that only looks runs; "cancel that" clears it; "tell me when this is
  done", "did it work", "read that" and "what can I say" answer back. Speech runs on local Wyoming
  servers (faster-whisper, piper); nothing leaves your machine.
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

- **Shell events.** The window starts bash, zsh and fish with small hooks, so it knows each command,
  its result and its time. bash: `--rcfile` with a script that reads your `.bashrc` first. zsh:
  `ZDOTDIR` points to a start file that gives your own `ZDOTDIR` back at once. fish starts with
  `--init-command` and the same events (not tested). Files: `~/.local/share/vaanam/shell/`. Needs
  VTE 0.78. Other shells work as before, without these features. Switch:
  `"shell_integration": false`, or `VAANAM_SHELL_INTEGRATION=0` for one start. A command that starts
  with a space is private: the hooks send no text for it.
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
- **Settings window** (Ctrl+, Cmd+,): seven pages: Look, Text, Helpers, Keys, Profiles, Window, Privacy; a search field; pictures of all skies; a change works at once (a few say "after a restart"); it writes `config.json`, unknown keys in the file stay. A round arrow puts a value back to the default. See [Settings window](#settings-window).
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
  (Cmd+Shift+C) copies the last output, however long. Small signs at the right edge show the exit code and long
  times. Switch: `"badges": false`.
- **Bands and badges stay put.** A command that you typed ahead, and a command that ran while its
  window died or changed its size, keep their band and badge on their own row.
- **Peek.** Hold Ctrl (Cmd) and rest the pointer on a file name: a card shows the text, picture or
  folder. Ctrl+Shift+I (Cmd+Y) does it for the last file name on the screen. Files that can hold
  secrets (`.env`, keys) are not shown. Switch: `"peek": false`.
- **Paste guard.** A paste with more than one line waits for a second paste. Switch:
  `"paste_guard": false`. **Drop** a file on the window: its path is typed; a folder on an empty
  prompt gives `cd`.
- **macOS:** a real menu bar, made from the key table.
- Not tested on a Mac yet: all of the above (kit 18). zsh hooks were written by the rules of zsh and
  read twice, but no zsh was on the build machine.

## Other computers, containers and root shells

A pane can run a shell on another computer. Vaanam keeps track of where that shell is.

- **What a pane knows.** The title and the tab show host and folder: `prod1 · app`. The host comes
  from the ssh program that runs in the pane. Vaanam does not take it from what the far side says.
  The folder is a text of the far side. Vaanam cleans it and only shows it.
- **New tab, split or window.** From such a pane, a new tab or a split opens a LOCAL shell in the
  folder where you started ssh. It writes
  `ssh prod1 "cd /srv/app && exec \$SHELL -l"` on its prompt. Press Enter to connect. A new window
  opens only the local shell in the folder where you started ssh; it writes no line. Your own
  options (`-p`, `-i`, `-J`, `-F`) are kept. Port forwards are left out. A folder with signs that a
  shell could read is left out. In a container the line is
  `docker exec -w FOLDER -it NAME ...`. After `docker run`, with mosh and a folder, or in tmux,
  there is no folder or no line.
- **What is off there.** Peek, open file, letters on paths, completion and git signs are off.
  Vaanam does not look for a remote name on your own disk.
- **Teach this shell.** Press Ctrl+Alt+A (Mac: Ctrl+Cmd+A), or use the bar. Vaanam puts one line on
  the prompt. Read it. Press Enter to load it into this shell only. No file is written on the far
  side. It is gone when the shell ends. The line starts with a space, so a shell that ignores such
  lines keeps it out of its history. It works over ssh, in `docker exec -it`, `podman exec`, after
  `sudo -s` and `su`. In tmux it works only when tmux lets it through:
  `set -g allow-passthrough on`. Jumping between commands does not work inside tmux, because tmux
  draws its own screen. You get commands with exit code and time, jump, copy the last output, lens,
  badges and the star map. Vaanam takes the marks only after this action or with `vaanam ssh`; marks
  that a far side sends by itself are ignored. A fix for a mistyped command (`gti` -> `git`) shows
  there too, but Vaanam does not guess file names.
- **`vaanam ssh HOST ...`.** This does the same from the start, with your own ssh and all its
  options. It works with bash and fish. zsh and other shells get their normal login: use Teach this
  shell there. With a command, `-N`, `-T` and so on, it is plain ssh. A server that shows a message
  of the day does not show it this way.
- **Safety.** Marks from the far side run nothing, open nothing and switch no question off. For a
  command with a risk, Vaanam looks at the local folder and at the far folder and takes the
  stricter answer.
- **What was tested.** bash 5 for real over ssh (own sshd), in a container (`docker exec`), after
  `su` in a container, and in tmux. Not tested: `sudo -s` on a real computer, podman, mosh, zsh and
  fish (these shells are not on the test computer), macOS.

## Settings window

Open it with Ctrl+, (Cmd+,). It has seven pages: Look, Text, Helpers, Keys, Profiles, Window and Privacy. A search field finds a setting. The Look page shows pictures of all skies. The Profiles page adds, changes and deletes profiles. It has one step back, a key for a profile, and rules for hosts and folders. The Profiles page also lists the workspaces. A wrong entry is named and not written. A value that looks like a secret gets a warning. The text colours are a list with a small preview. A change works at once; a few say "after a restart". It writes `config.json`; unknown keys in the file stay. A round arrow puts a value back to the default.

## Without a mouse, with a screen reader

Every card has names and roles. The chosen row, search results, toasts, the end of a command in the background and the questions of the safety guard are said. This needs GTK 4.14 or newer.

Ctrl+F6 (Mac: Cmd+F6) goes terminal, top row, side panel, terminal. F6 alone does this when no program runs. In an area, Tab and the arrows move, Enter chooses, Delete closes a tab, F2 names it, Shift+Left or Shift+Right moves it, and Esc goes back. Tab in the terminal stays with the shell. Ctrl+Shift+PageUp or Ctrl+Shift+PageDown (Mac: Cmd+Shift+Left or Cmd+Shift+Right) moves the tab. For panes, use the keys of the table.

In an open card, Tab stays inside the card. Esc closes the card and gives the keyboard back to the terminal. The Profiles page of the settings works with the keyboard alone.

`reduce_motion` is `auto`, `on` or `off`. `high_contrast` is `auto`, `on` or `off`. It uses Clear Dark and Clear Light, and never changes your own colours. The text of the cards follows the text scale of the desktop. In a tab, failed is a cross and done is a dot. With less motion the sky stands still, cards appear at once, and there are no shooting stars.

Limits: VTE makes the text of the terminal readable. A screen reader was not run. The tree and the messages were tested. On a Mac, GTK gives no tree to VoiceOver.

## Lens

Ctrl+Shift+Enter (Cmd+Shift+L) shows the last output as a table. It reads CSV, TSV, JSON, aligned columns (df, ps, docker), Markdown tables, `ls -l` and `key: value`. Click a head to sort. Type to filter: a word, `column:word`, `cpu:>5`. Copy as CSV, Markdown or JSON. At most 20 000 rows. Esc closes.

## Copy mode and search

Ctrl+Alt+C (Cmd+Shift+X) opens copy mode. The terminal stops taking keys: every key moves the cursor or selects text. Esc or q leaves.

| Key | Does |
| --- | --- |
| h j k l or arrows | move the cursor |
| w b e W B E | next word, previous word, end of word |
| 0 ^ $ | start of line, first letter, last letter |
| { } | the command before, the next command |
| a number first | repeats the move: 5j |
| g G | first line, last line |
| H M L | top, middle, bottom of the screen |
| Ctrl+u / Ctrl+d | half a page up or down |
| Ctrl+b / Ctrl+f | a page up or down |
| Ctrl+e / Ctrl+y | scroll the view one line |
| v V Ctrl+v | select characters, lines, a block |
| o | swap the two ends of the selection |
| y | copy the selection (or the line) |
| / ? | search forward or backward |
| n N | next or previous match |
| * # | search the word under the cursor |
| z | put the cursor in the middle of the screen |

PageUp, PageDown, Home and End work too; Enter copies a selection.

New output does not move the view while you are in copy mode, but it goes on below. A program that paints the whole screen, such as top, still paints.

Search has options: Alt+r for a regular expression, Alt+c for case, Alt+w for whole words, Alt+a for all tabs. The bar shows "3 of 17" and the number of matches in other tabs.

Block selection with the mouse: hold Ctrl and drag. Double click takes a whole path or URL. Copied text has no blanks at the line ends, and wrapped lines are joined.

Search looks through the whole scrollback. It looks at the newest rows at once and at the older ones in the background ("searching 40 %"). It stops at 50000 matches ("50000+": the newest ones).

The mouse works in copy mode too: a click moves the cursor, the wheel moves the view, and the program gets nothing. After a block selection with Ctrl and drag, the middle button pastes the block too.

A copy of many lines goes on in the background. A sign shows how far it is ("COPYING  ·  40 %  ·  ESC STOPS"). Esc stops it and keeps the selection. A text over 128 MB does not go to the clipboard: the note says so, take the pager or the file. "Select all" with more than 5000 lines opens copy mode with all lines selected; y copies.

## Scrollback, pager and session log

`"scrollback": 10000` is the number of lines above the screen. `-1` or `"unlimited"` means no limit. The last step of the slider in the settings window means the same. A wrong value gives 10000.

The terminal keeps the lines in files in the temp folder ($TMPDIR, else /tmp). The files are compressed and encrypted. They have no name and go away with the pane. Measured with build output (77 letters in each line): 1 million lines take 16 MB there, and 5 million lines take 80 MB. Text that repeats less takes more, up to the size of the text. The memory of the window does not grow. A full temp folder is the only limit, so take care with a program that prints for days.

Ctrl+Alt+S (Mac: Ctrl+Cmd+S) opens the scrollback in a new tab in $PAGER, else in less. `"scrollback_command": "nvim -R"` names another program. "Open the last output in a pager" is in the one bar. The text goes through a file that only you can read (mode 600, folder `vaanam-view` in $XDG_RUNTIME_DIR, else `~/.local/share/vaanam/view`). Vaanam deletes it when the program ends, when the window closes, and at the next start.

"Save the scrollback as a file" (one bar) writes plain text. Secrets are hidden, a command that starts with a blank is left out with its output, and the note says how many lines were changed. "Save the scrollback with secrets" writes everything.

Measured with 1 million lines on a laptop: a search through all lines takes about 3 seconds in the background, the pager opens after 3 seconds, and a file is saved after 4 seconds. Copy, search, save and pager work in slices of a few ms, so the window goes on. Saving and reading for the pager show the same sign, and Esc stops them.

Session log: "Session log of this tab on or off" (one bar). A small LOG stands in the tab while it runs. `"session_log": true` starts it for every new tab. Files: `~/.local/share/vaanam/logs` (folder 700, files 600), one for each tab and day. Text only, no colours; not from full-screen programs such as vim. `session_log_mb` (20) is the size of one file, at that size the log stops with a note; `session_log_days` (30): older logs are deleted. When output is faster than the log can read, a line in the log says how many lines are missing.

A full-screen program that is open (vim, htop) hides the scrollback from Vaanam: close it first.

## Pick a text with letters

Ctrl+Shift+R (Cmd+J) puts letters on links, paths, hashes and numbers on the screen. Type the letter: copy. Shift and the letter: put it on the line. Alt and the letter: open it.

## Completion list

Ctrl+Space (Ctrl+Space or Cmd+.) lists what can come next: files, branches, sub-commands, hosts. Up, Down and Enter choose.

## Postcard

Ctrl+Alt+P (Cmd+Shift+P) makes a picture of the last command and its output (or the selection) on your sky. It is saved in Pictures/Vaanam and on the clipboard. When the text may hold a secret it asks: press again within 4 seconds.

## Tabs, panes and workspaces

Double click a tab to give it a name of your own. An empty name gives the automatic one back. Drag a tab to change the order. Middle click closes it. A small sign shows running, good or failed.

**Panes.** Ctrl+Alt+Z (Mac: Cmd+Shift+Enter) zooms one pane: it fills the tab, and the other panes go on behind it. Alt+Shift+arrow (Mac: Ctrl+Cmd+arrow) moves a border, and the mouse does too. Ctrl+Alt+E makes all panes the same size. Ctrl+Alt+X swaps with the next pane. Ctrl+Alt+R turns the layout: side by side becomes one above the other. A pane goes to a tab of its own with Ctrl+Alt+N, or into the next tab with Ctrl+Alt+M. Programs run on and keep their size as far as the place allows.

With more than one pane, each pane has a title line with its program and folder. Panes without the keyboard are darker. Off: `"pane_titles": false`, `"dim_panes": false`.

**Find a tab.** Ctrl+Alt+G (Mac: Cmd+Shift+A) opens a search. Type a part of the title, the folder or the running command. The tab you came from is first, so Enter goes back to it.

**Open the last closed tab or pane again.** Ctrl+Alt+U (Mac: Cmd+Shift+T) brings back the tab with its layout, folders and text, or a single pane at its old place, with new shells. The last ten are kept until the window closes.

**Move a tab to another window.** Ctrl+Alt+W moves the tab to its own window, or drag it out of the window. Ctrl+Alt+J moves it to the next window, or drag it onto the tabs there. The shell and its program run on. Older text comes along without its colours. On Wayland, Esc while the pointer is outside of the window counts as a drop.

**Workspaces.** "Save all windows as a workspace" in the one bar asks for a name and saves windows, tabs, panes, folders and the running commands. "Open workspace NAME" in the one bar, or `vaanam --workspace NAME`, opens it. The commands stand at the prompt; nothing runs until you press Enter. A command with a secret in it is not saved, and no screen text is. Files are in `~/.local/share/vaanam/workspaces/`. "Rename workspace NAME" and "Delete workspace NAME" are in the one bar too. Vaanam asks before it deletes one and before it writes over one with the same name. `vaanam ctl open NAME` opens the tabs of all its windows in one window. Settings, page Profiles, has a part Workspaces: one row for each saved workspace with Open, Key, Rename and Delete, and the button Save all windows. Delete shows a row with Undo until the settings window closes. A name that is there already is asked about before it is replaced; Rename never replaces one. A workspace can have its own key: `workspace:NAME`.

## The quick window

`vaanam --quick` opens one window that comes and goes. The first call opens it, the next call hides it, the next one shows it again. The shells and programs run on while it is hidden, and it draws nothing then. There is one quick window for each user.

**A key for it.** `"quick_key": "Ctrl+Alt+Space"` (Settings, Window, Quick window). Vaanam asks the desktop for the key; the desktop shows its own question, and you say yes once. It works while at least one Vaanam window runs, also a hidden quick window. A new key asks again. It needs a desktop with the GlobalShortcuts portal (GNOME 48 or newer, KDE Plasma, Hyprland) and an installed Vaanam (the desktop looks for its menu entry).

**Without that.** Bind the command `vaanam --quick` to a key in the keyboard settings of your desktop. This also works when no Vaanam window runs. On a Mac: make a shortcut in the Shortcuts app that runs `vaanam --quick` and give it a key; Vaanam itself takes no global key there.

**It hides by itself** when another window gets the keyboard. Not while settings, the one bar or a question of Vaanam is open. Off: `"quick_hide": false`.

**Place and size.** `quick_size`: `"wide"` (full width, about half of the height), `"max"`, or `"normal"`. On Wayland a program cannot choose its place: the desktop does. So it does not slide down from the top edge as in some X11 programs. On Hyprland, sway and niri a window rule can place it: its title at the start is `Vaanam Quick`.

It is not in the saved session, and not in a workspace that another window saves. When it dies, the next call brings its shells back for ten minutes. Closing its last tab ends it.

Another program can only show or hide it. No text and no command comes in that way.

## Skies and kolam

Nine new skies from Tamil poems sit beside Kolam: Karthigai (oil lamps), Kurinji (honey light over blue flowers), Mullai (jasmine vine after rain), Marutham (lotus of light on water), Neithal (a crab draws on the beach, the wave takes it), Paalai (glowing cracks), Margazhi (rice flour before dawn), Koodal (a finger in moonlit sand), Vizha (festival street).

Kolam of the day (Ctrl+Alt+O, Cmd+Shift+O): each day has its own kolam in the side panel. Each command draws a part of its line. Your usual number of commands completes it (30 to 160, from your last days; 40 at the start). Click it or press the key: the big view with the last 28 days. S saves a picture, SVG too. The day starts at 04:00. Off: `"kolam_day": false`.

**Your own kolam.** Draw one at [vaanam.genwhy.ai](https://vaanam.genwhy.ai/#draw), press *Copy code* and put the text into Settings, Look, *Your own
kolam* (config: `"my_kolam": "d3:1a90438c4"`). It is then every second design in the heart of the wheel. Without a code
the kolam of today is every fourth design; with `"kolam_day": false` there is none.

**Speed.** Settings, Look, *How fast the kolam turns* (`kolam_turn`): 1 is normal, 0 stands still, 5 is the fastest.

The code is short: a letter for the shape (`d3` diamond of radius 3, `s5x5` square, `h2` six sides), then one bit for each
gap between two dots: 1 = the line turns back, 0 = the lines cross.

## Text colours, fonts and profiles

**Text colours.** A colour scheme goes with any sky. Press Ctrl+Alt+, (Mac: Ctrl+Cmd+,) to open the list. The arrow keys show each scheme live in your own text. Enter keeps it. Esc goes back. The one bar takes them too: type `colours nord`. `text colours` in the one bar opens the list with the live preview. The first row is "Colours of the sky", as before.

28 schemes are built in. 8 are from Vaanam: Vaanam Night, Rice Flour, Palm Leaf, Clear Dark, Clear Light, Colour Safe Dark, Colour Safe Light and Production. 20 are known schemes with a free licence: Dracula, Nord, Solarized, Gruvbox, Catppuccin, Tokyo Night, Rose Pine, Everforest, Kanagawa, One, Selenized, Ayu and Night Owl. 11 of the 28 are light. `vaanam --colours` prints them with kind, ground, lowest contrast and source.

**Contrast.** Behind the text comes a ground in the colour of the scheme. It is only as thick as needed. The text keeps a contrast of 4 to 1 or better on at least 94 % of the area of every sky, measured on pictures (99.5 % on average). Only the core of a lamp or a moon is brighter. Light schemes cover 90 % or more. `text_ground` sets the ground by hand. `min_contrast` (default 3) makes too weak colours lighter or darker. Limit: only the 16 colours of the palette and the normal text. A program that sends its own RGB colours (24 bit) or the 256-colour table keeps them.

**Light and dark desktop.** `colours_light` is used while the desktop is light. On Linux Vaanam asks the portal of the desktop. On a Mac it reads the appearance. It changes while Vaanam is open.

**Bring your own.** `vaanam --import-colours FILE...` reads iTerm2 (.itermcolors), kitty, Ghostty, Alacritty (toml, yml), Windows Terminal (a scheme or a whole settings.json), base16 and base24 (yaml). The schemes go to `~/.config/vaanam/schemes/`. A file that you put there yourself works too. The list also shows the colours of your own kitty, Ghostty and Alacritty settings ("My kitty").

**Font.** All of these are in the settings window, page Text.

| Key | Default | What it does |
| --- | --- | --- |
| `font_fallback` | `""` | more fonts, with commas, for signs that the first font does not have |
| `font_weight` | `"auto"` | `light`, `normal`, `medium`, `semibold`, `bold`, or 100 to 900 |
| `line_height` | `0` | 0 = automatic, else 1 to 2 |
| `cell_width` | `1` | 1 = normal; up to 2 |
| `bold_bright` | `false` | bold text uses the bright colours |
| `cursor_colour` | `""` | empty = from the scheme; `text`, or `#rrggbb` |
| `cursor_shape` | `"ibeam"` | block, ibeam or underline |
| `cursor_blink` | `true` | the cursor blinks |
| `text_blink` | `true` | text that asks to blink does blink |

**Profiles.** A profile is a named start: a folder, a shell, a command, colours, a sky, a font size and variables.

```json
{
  "profiles": [
    {"name": "Work", "folder": "~/work", "shell": "/bin/zsh", "colours": "nord", "sky": "aurora", "font_size": 14, "env": {"APP_ENV": "dev"}},
    {"name": "Logs", "command": "journalctl -f"}
  ]
}
```

`name` is the name in the list. `folder` is the start folder. `shell` is the program to start. `command` runs in place of the shell. `colours` and `sky` set the look. `font_size` sets the text size. `env` adds variables. A wrong value is left out quietly. A split takes the shell, colours, font size and environment of the profile of its pane, never its command. A new tab does the same when `"tab_keeps_profile": true` is set (Settings, page Profiles). A restored session gives them back. When the profile is gone from the settings, the colours stay.

Press Ctrl+Alt+. (Mac: Ctrl+Cmd+.) to open the list. The Profiles page in Settings adds, changes and deletes profiles. "From this tab" makes a profile of the folder, the colours and the running command in front. "Copy" makes a second one. "For this place" makes a rule for the ssh host or the folder in front. Nothing is saved before you press Save. A key for a profile is `"keys": {"profile:Work": "Ctrl+Alt+1"}`. `profile:NAME` starts a profile and `workspace:NAME` opens a workspace. The one bar takes `profile work`. `vaanam --profile Work` starts in a profile. `vaanam --profiles` prints them. The program of a profile starts only when you pick the profile. The sky of a profile shows while its tab is in front. Then your sky comes back. `env` is not a place for passwords: the file is plain text.

**Colours by host or folder.** A rule changes the colours for a host or a folder.

```json
{
  "colour_rules": [
    {"host": "prod*", "colours": "production"},
    {"folder": "~/live", "colours": "production"}
  ]
}
```

Production is red when you `ssh prod1`. Your colours come back when ssh ends. A folder rule counts for the folder and all in it. The first rule that fits wins. A rule wins over a profile. It needs the shell marks (`shell_integration`). Vaanam reads the host from the command line, the alias in `~/.ssh/config` and its HostName. A second ssh on the far side counts too when the far shell knows Vaanam; inside tmux only with allow-passthrough.

## One bar and snippets

One bar lists the tasks of the project folder (test, build, run, lint) and your snippets. "Save the last command as a snippet" is an action in the bar. A snippet with `<name>` puts the cursor there.

## Commands on screen

The command stays on top while you scroll its output. A small map at the right edge shows your commands; red = failed; click = go there. A command that ran three times or more before shows how long it will still take. The line on top goes away at an empty prompt at the top of the screen and while a program draws the screen itself, such as `less`, `top` or `ssh`. The bands and marks go away while a full-screen program is open.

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

`vaanam --completions bash|zsh|fish` prints the completions for your shell. `vaanam --man` prints the man page.
The packages install them.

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
- `vaanam --workspace NAME` - open a saved workspace.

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
| Voice commands (local speech to text; a spoken yes runs only lines that look and change nothing) | yes | yes |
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
220 ms. The prompt comes first, the sky opens a moment later. The sky draws 30 frames a second while you type, 12 after 8 s of rest (about 2 % of one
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
`vaanam/keymap.py`. "(no key)" means: in the one bar, or give it a key in Settings, page Keys.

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
| Zoom one pane and back | Ctrl+Alt+Z |
| Move the pane border left | Alt+Shift+Left |
| Move the pane border right | Alt+Shift+Right |
| Move the pane border up | Alt+Shift+Up |
| Move the pane border down | Alt+Shift+Down |
| Make all panes the same size | Ctrl+Alt+E |
| Swap with the next pane | Ctrl+Alt+X |
| Turn the layout | Ctrl+Alt+R |
| Move the pane to a new tab | Ctrl+Alt+N |
| Move the pane to the next tab | Ctrl+Alt+M |
| Next tab | Ctrl+PageDown or Ctrl+Tab |
| Previous tab | Ctrl+PageUp or Ctrl+Shift+Tab |
| Go to the top row and back | Ctrl+F6 or F6 (Mac: Cmd+F6) |
| Move the tab to the left | Ctrl+Shift+PageUp (Mac: Cmd+Shift+Left) |
| Move the tab to the right | Ctrl+Shift+PageDown (Mac: Cmd+Shift+Right) |
| Give the tab a name | (no key); F2 on the tab in the top row |
| Go to tab 1 to 9 | Alt+1..9 |
| Jump to the command before | Ctrl+Shift+Up (Mac: Cmd+Up) |
| Jump to the next command | Ctrl+Shift+Down (Mac: Cmd+Down) |
| New window | Ctrl+Shift+N (Mac: Cmd+N) |
| Save all windows as a workspace | (no key) |
| Find a tab by title, folder or program | Ctrl+Alt+G |
| Open the last closed tab again | Ctrl+Alt+U |
| Move the tab to its own window | Ctrl+Alt+W |
| Move the tab to the next window | Ctrl+Alt+J |
| Start a profile | Ctrl+Alt+. |

### Type-ahead and plain English
| Action | Keys |
| --- | --- |
| Accept the grey suggestion | Tab or Right or End |
| Accept one word | Ctrl+Right |
| Move one word left or right | Mac: Alt+Left or Alt+Right |
| Go to the start or end of the line | Mac: Cmd+Left or Cmd+Right |
| Delete the word before the cursor | Mac: Alt+Backspace |
| Delete to the start of the line | Mac: Cmd+Backspace |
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
| Copy mode: select text with keys | Ctrl+Alt+C (Mac: Cmd+Shift+X) |
| Copy the last output | Ctrl+Shift+O (Mac: Cmd+Shift+C) |
| Peek at the last path | Ctrl+Shift+I (Mac: Cmd+Y) |
| Open the scrollback in a pager | Ctrl+Alt+S |
| Open the last output in a pager | (no key) |
| Save the scrollback as a file | (no key) |
| Session log of this tab on or off | (no key) |
| Bigger text | Ctrl++ |
| Smaller text | Ctrl+- |
| Normal text size | Ctrl+0 |

### Look
| Action | Keys |
| --- | --- |
| Next sky | Ctrl+Shift+Y |
| Kolam of the day | Ctrl+Alt+O |
| Kolam mode: living kolams | Ctrl+Alt+K |
| Star map: the day in commands | Ctrl+Shift+L (Mac: Cmd+Shift+S) |
| Show or hide the side panel | Ctrl+Shift+H |
| Zen mode: only terminal and sky | Ctrl+Shift+Z |
| Full screen | F11 |
| Text colours (live preview) | Ctrl+Alt+, |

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
| Teach this shell | Ctrl+Alt+A |
| Type in all panes at once | Ctrl+Shift+B |
| Voice command | Ctrl+Shift+M |

### Your own keys

Open Settings, page Keys, to change any key in this table. You can also write the `keys` object in `config.json`:

```json
{
  "key_set": "tmux",
  "key_prefix": "Ctrl+B",
  "keys": {
    "new-tab": "Ctrl+Shift+N",
    "split-right": ["Ctrl+Shift+D", "Prefix %"],
    "zen": "",
    "own": [
      {"key": "F8", "text": "git status"},
      {"key": "F5", "send": "\\e[15~"}
    ]
  }
}
```

A text changes one action. A list gives several keys. `""` switches the action off. `null` gives the default back. A key that starts with `Prefix` works after the prefix key: `Prefix C`, `Prefix Shift+D`, `Prefix %`. `own` adds your own keys: `text` puts a line on the prompt, `send` sends an escape code to the program. `open-link` takes `Ctrl+Click`; mouse buttons are `MiddleClick`, `RightClick`, `Button8` and `Button9`.

When your key takes a key from another action, Vaanam names that action. When an entry is wrong, Vaanam names it and the default stays. An own `text` never holds an Enter: line breaks become spaces. Own texts work only at the prompt. In the settings window, press the prefix key and then the second key to set a key with the prefix. Your entry replaces all keys of the action, also those of the tmux set: write a list to keep them.

`"key_set": "tmux"` adds a tmux-style set: `Prefix C` new tab, `Prefix N` next tab, `Prefix P` previous tab, `Prefix 1..9` go to tab, `Prefix %` split right, `Prefix "` split down, `Prefix O`, `Prefix Right`, `Prefix Down` next pane, `Prefix ;`, `Prefix Left`, `Prefix Up` previous pane, `Prefix X` close pane, `Prefix Z` pane zoom, `Prefix [` copy mode, `Prefix /` find, `Prefix ]` paste, `Prefix ?` shortcuts, `Prefix :` palette, `Prefix ,` settings, `Prefix !` pane to tab, `Prefix }` pane swap, `Prefix Space` pane turn, `Prefix W` find tab, `Prefix Ctrl+Left`, `Prefix Ctrl+Right`, `Prefix Ctrl+Up`, `Prefix Ctrl+Down` pane left, right, up, down. A small sign shows that the prefix key is waiting. Esc cancels it. Press the prefix key twice to send it to the program, as a real tmux inside needs. It waits 5 seconds. In copy mode the prefix key and your own keys for actions work; own texts do not; the prefix key two times is page up there when it is Ctrl+B.

`key_prefix` changes the prefix key. A changed `config.json` is read while the window is open. `vaanam-rs --keys` lists your keys and names wrong entries. The Keys page lists wrong entries too. `--import-terminals` takes keys from kitty, Ghostty and WezTerm. It never replaces a `keys` object that is already there without `--force`, and it names what it left out.

## Programs that talk to Vaanam

This is on (`"relay": true`); `"relay": false` switches all of it off, for new tabs. Then a program may:

- copy to the clipboard (OSC 52); it can never read the clipboard;
- show a short note (OSC 9, 777, 99) or its progress (OSC 9;4);
- ask for exact keys (the kitty keyboard protocol, all five flags; see below);
- ask for the size of the window: pixels (CSI 14 t), one cell (CSI 16 t), cells (CSI 18 t), and news at each change (mode 2048);
- show pictures inside the text: sixel, kitty graphics with inline data (also packed with zlib), iTerm2 inline;
- give the tab a title (OSC 0, OSC 2; `program_titles`); your own name for a tab wins; the title stack (CSI 22 t, 23 t) works. This one works without the relay too;
- send a whole picture of the screen at once (synchronized output, mode 2026): Vaanam holds it back until the end comes, at most 150 ms.

Limits: 1 MB of text, one note in 2 s and 8 in a minute, pictures up to 8 million pixels, 60 for each pane, 96 MB for each pane. New tabs only. A packed picture is unpacked only up to the size that the program named; a larger one is refused.

### Pictures in the text

What works:

- A part of a picture, and scaling to cells (kitty keys x, y, w, h, c, r, X, Y).
- A picture below or above the text (z; below zero lies under the text).
- Placeholder characters (U=1), so pictures also work inside programs that only move text, such as tmux with `allow-passthrough on` and file managers.
- All delete commands of kitty (also by number I).
- A sixel or iTerm2 picture gives way where a program writes text later. A kitty picture without z gives way to letters.
- `clear` takes pictures away.
- A new width of the pane keeps the picture at its line.
- Pictures are there again after a tab change.

What does not work: file names from programs (on purpose), animation, a picture placed relative to another one, a picture that must scroll inside a full-screen program.

In a tmux window with more than one pane side by side, tmux (seen with 3.7b) leaves out the signs that say which part of the picture belongs to a row, so a program's picture in such a pane can show the same strip in each row until tmux draws the pane again. No terminal can repair that; zoom the pane (Prefix z) first.

### Exact keys and sizes

- Flags: 1 = keys that share a byte get their own code, 2 = repeat and release, 4 = the key with Shift and the key of a US keyboard, 8 = every key as a code, 16 = the text of the key.
- The normal and the full-screen page have a stack each, 16 deep.
- Vaanam's own shortcuts always win; the program does not see them. When the window loses the focus, the program gets the release of every key that is still down.
- Shift+PageUp, Shift+PageDown, Shift+Home, Shift+End and Ctrl+Shift+Up, Ctrl+Shift+Down scroll on the normal page; Shift+Insert pastes. They stay with Vaanam there.
- Dead keys, Compose and input methods (Tamil and others) go on: their text comes as a text without a key, or as plain text.
- When a program ends without cleaning up, the shell gets normal keys again: at the next prompt, and in a shell without marks at the next key press. The reset code (ESC c) does it too.
- Flags 8 and 16 are for Wayland. On X11 and macOS a program gets 1, 2 and 4, and the answer says so.
- `python3 tools/keyshow.py` shows each key and size in any terminal; `--flags N` sets the flags, q ends it.

When a tab moves to another window, no byte is lost and the exact keys go with it (with `"relay": false` a few lines of a fast output can be missing); pictures stay behind, the text comes along. When the window does not finish its text within 1.5 seconds, the tab stays where it is.

When a window crashes, text that was inside the relay at that moment (at most about 8 MB, normally nothing) can be missing in the next window; the program itself goes on.

## Configuration

The file is `~/.config/vaanam/config.json`. Only the keys you change are stored. A changed file is seen within about 2 seconds also when the system has no free file watcher.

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
| `scrollback` | `10000` (-1 = no limit) |
| `scrollback_command` (Rust window) | `""`: the program that opens the scrollback; empty = $PAGER, else less |
| `session_log` (Rust window) | `false`: write a text log of each new tab |
| `session_log_mb` (Rust window) | `20`: the size of one log file |
| `session_log_days` (Rust window) | `30`: older logs are deleted |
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
| `reduce_motion` (Rust window) | `"auto"`: `"auto"`, `"on"` or `"off"` |
| `high_contrast` (Rust window) | `"auto"`: `"auto"`, `"on"` or `"off"` |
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
| `pane_titles` (Rust window) | `true`: a title line with program and folder on each pane when there is more than one |
| `quick_key` (Rust window) | `""`: a key that shows and hides the quick window from everywhere; off |
| `quick_hide` (Rust window) | `true`: the quick window hides when another window gets the keyboard |
| `quick_size` (Rust window) | `"wide"`, `"max"` or `"normal"` |
| `dim_panes` (Rust window) | `true`: panes without the keyboard are darker |
| `tab_keeps_profile` (Rust window) | `false`: a new tab gets the colours, shell, text size and variables of the tab in front |
| `control` (Rust window) | `"off"`: `"look"`, `"write"` or `"run"` let scripts use `vaanam ctl` |
| `control_text` (Rust window) | `"own"`: or `"all"`: the panes whose text a script may read |
| `relay` (Rust window) | `true` on Linux, `false` on macOS (not tried there yet; `"relay": true` switches on pictures, exact keys, notes and clipboard for programs) |
| `program_titles` (Rust window) | `true`: a program may show its own title in the tab (OSC 0, 2) |
| `program_clipboard` (Rust window) | `true`: a program may put text on the clipboard (OSC 52) |
| `program_notes` (Rust window) | `true`: a program may show a short note or its progress (OSC 9, 777, 99) |
| `program_keys` (Rust window) | `true`: a program may ask for exact keys (kitty keyboard protocol, flags 1, 2, 4, 8, 16) |
| `program_pictures` (Rust window) | `true`: a program may show pictures inside the text (sixel, kitty, iTerm2 inline) |
| `titlebar` (Rust window) | `"sky"`, or `"system"` for the bar of the desktop. On Hyprland, sway, niri and river there is none. |
| `top_row` (Rust window) | `"always"`, or `"tabs"`: the row with tabs and buttons only with two tabs or more |
| `keys` (Rust window) | `{}`: your own keys, see [Your own keys](#your-own-keys) |
| `key_set` (Rust window) | `"vaanam"`: `"tmux"` adds the tmux-style set |
| `key_prefix` (Rust window) | `"Ctrl+B"`: the prefix key for `Prefix` keys |
| `colours` (Rust window) | `""`: the colour scheme; empty = the colours of the sky |
| `colours_light` (Rust window) | `""`: the scheme while the desktop is light |
| `text_ground` (Rust window) | `"auto"`: how much the ground of the scheme covers the sky; or `"clear"`, `"half"`, `"most"`, `"full"`, or a number from 0 to 1 |
| `min_contrast` (Rust window) | `3`: colours below this contrast are made lighter or darker |
| `font_fallback` (Rust window) | `""`: a second font for missing letters |
| `font_weight` (Rust window) | `"auto"` |
| `line_height` (Rust window) | `0`: 0 = automatic |
| `cell_width` (Rust window) | `1`: 1 = automatic |
| `bold_bright` (Rust window) | `false` |
| `text_blink` (Rust window) | `true` |
| `cursor_colour` (Rust window) | `""`: empty = the colour of the scheme |
| `profiles` (Rust window) | none |
| `colour_rules` (Rust window) | none |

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

### Talk to it

| You say | What happens |
| --- | --- |
| `how much disk space is left` | the AI writes the command on the prompt |
| `run it` or `yes` | runs that line, for 30 seconds, and only if every program in it is on a list of programs that only look |
| `cancel that` | clears the line |
| `tell me when this is done` | a card when the running command ends |
| `did it work` | says what the last command did |
| `read that` | reads the last output aloud |
| `split right`, `new tab` | window actions |
| `next theme` | the next sky |
| `start focus` | a focus sprint |
| `ssh to NAME` | connects to a host from your ssh config |
| `what can I say` | the list of spoken commands |

### What voice never does

It never runs a line that can delete, change, install, send or stop something: the Enter key is
needed. It types nothing into a running program such as vim. A yes means nothing without a line on
the prompt, or when that line was changed.

### When it does not hear you

A pill says "THE MICROPHONE GIVES NO SOUND" or "NO MICROPHONE FOUND". On Linux look at
`pactl list short sources`: the line you want does not end in `.monitor`. On a Mac open System
Settings, Privacy & Security, Microphone.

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

## Control from scripts

`vaanam ctl` lets a script talk to a running window: list panes, read text, open tabs, split, type, run a command, show a notice. It is off by default. A script sends one request and gets one answer on a private socket.

| Level | What a script may do |
| --- | --- |
| `off` | nothing; no socket is open |
| `look` | list windows, tabs and panes, wait until a command ends, read the text of the own pane |
| `write` | also open tabs and panes, move the focus, change titles and the sky, show a note, put text on a prompt |
| `run` | also press Enter |

Turn it on in Settings, Privacy, *Control from scripts*, or set `"control": "look"` in `config.json`.

```
vaanam ctl ls                                  # windows, tabs and panes as JSON; the "id" of a pane is its number
vaanam ctl text --last                         # the output of the last command in this pane
vaanam ctl wait --pane 4711 --timeout 600      # until its command ends; exit status 0 only when that ended with 0
vaanam ctl new-tab --cwd ~/src --title build   # prints the number of the new pane
vaanam ctl split --down
vaanam ctl title "logs of nova1"
vaanam ctl theme ember
vaanam ctl put --pane 4711 "git push"          # stands on the prompt; you press Enter
vaanam ctl run --pane 4711 --wait make test    # level run: also presses Enter
vaanam ctl notice "the build is ready"
vaanam ctl open work.json                      # a layout file, or the name of a saved workspace
```

A layout file describes the panes of one tab:

```json
{"tabs": [
  {"name": "api", "panes": [
    {"cwd": "~/src/api", "line": "npm run dev"},
    {"cwd": "log", "split": "down", "size": 0.3},
    {"split": "right", "focus": true}
  ]}
]}
```

Each pane after the first splits the pane before it: `right` or `down`, `size` is its part. `line` is written on the prompt; with `"enter": true` it also runs, and that needs the level `run`. A relative folder starts at the folder of the file. The file `session.json` of Vaanam has the same form and works too.

**What keeps it safe**

- Nothing listens while it is off (the default).
- The socket is private to your user, and a program in a container is refused.
- No escape sequence can control the window, so text from an ssh host cannot.
- Text on the prompt never has an Enter or a control character below the level `run`.
- Text goes only to a shell that waits at an empty prompt, never into a running program or a password question.
- A script waits while you type, and an Enter within 0.7 s after a script changed something does not count.
- A command that Vaanam asks about when you type it (`rm -rf *`, `git push --force`) also waits for your Enter at the level `run`, as long as `confirm_risky` is on.
- Scripts read only their own pane until you allow all (`control_text`).
- The window shows a sign while a script controls it.
- Secrets in the text are hidden.

A program that runs as you can also change your settings file. The levels protect against accidents and against programs that only print text, not against a hostile program that already runs as you.

Exit status: 0 ok, 1 error or the command failed, 2 wrong command line, 3 refused, 4 no window listens, 5 the time is over, 6 you are typing, 7 not found.

`vaanam ctl --help` shows all commands.

## Privacy and safety

No telemetry. The app talks only to the servers in your config and to GitHub. Once a day it asks GitHub for the number of the
newest version, for the update button; the question says nothing about you or your computer (GitHub sees your IP address, as
every web server does). `"update_check": false` switches this off.
AI commands are inserted, not run; a spoken "run it" can run one that only looks.
Voice can run window actions, start an ssh session to a host from your own ssh config, and run a
line on the prompt that only looks and changes nothing, nothing else. Cluster checks are one TCP connect per interval.

The Rust window saves the session to `session.json` in the config folder (mode 600): tabs, split
layout, the folder of each pane and its last screen text (`restore_lines` rows, default 2000).
Text that looks like a key, a token or a private key is replaced with `[hidden]` before it is
written. This is a filter, not a promise: set `"restore_scrollback": false` to save no screen
text, or `"restore_session": false` to save nothing. Shells end when you close the
window. When the window dies, a second small process keeps them for ten minutes and the next window takes them back
(`"keep_shells": false` switches this off); the restored text is shown dim, above a new prompt.

The pager file holds the text as it stands on the screen (mode 600, deleted at the end); it is not filtered. The filter of the saved file and of the log replaces text that looks like a key, a token, a password or a private key with `[hidden]`, and leaves out commands that start with a blank. The log is off by default. This is a filter, not a promise: a secret in an unusual form stays. With an unlimited scrollback more text of old work stays in the temp folder while the window is open.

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
