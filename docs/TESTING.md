# How to test Vaanam

Use `/usr/bin/python3`. Run from the repository root.

## Fast checks (no window, 30 seconds). Run after every change.

```
for f in vaanam/*.py tools/*.py; do /usr/bin/python3 -m py_compile "$f" || echo FAIL $f; done
/usr/bin/python3 tools/unit.py | tail -n 1          # RESULT 0 failed
/usr/bin/python3 tools/unit.py | grep FAIL          # prints nothing when all is well
```

`tools/unit.py` holds every logic check (config, plain English, focus logic, router mapping,
platform parsers). Add yours there: `ok("area: what must be true", condition, detail)`.

## Window tests (open real windows; need an UNLOCKED screen)

On a locked screen no frames are drawn and no keys arrive. Then these tests fail
(`ghost 5 of 14`, `focus ... paused / away`). That is not a bug in your change.
Do not type while they run: the test window takes the keyboard.

| Command | Checks | Good result |
|---|---|---|
| `tools/ghosttest.py shots/ghost` | ghost text, Tab / Right accept, plain-English hint | `RESULT ghost 16 of 16 passed` |
| `tools/focustest.py shots/focus` | focus mode, sprints, breaks, palette input | `RESULT focus 28 of 28` |
| `tools/keytest.py` | shortcuts, the F1 overlay | `RESULT 27 of 27 passed` |
| `tools/tour.py shots/reg-tour aurora` | a walk through the window | exit code 0 |
| `tools/tour2.py shots/t2` | SSH picker, clusters, session | `RESULT 30 of 30 passed` |
| `tools/pacing.py --idle 4 --typing 5 --after 3` | smooth frames while typing | `worst_late` 0 or 1 |
| `tools/sessiontest.py` | session restore | `PASS session restore` |

All of them in one go (about 6 minutes): `bash tools/checkall.sh`

## Pictures

- One sky alone: `tools/sceneshot.py OUT.png THEME [seconds] [energy]`
- Always open the picture and look at it. A test that passes can still look wrong.

## Rust

All scripted checks of the Rust window in one go (opens windows, locks the keyboard for them,
works on a locked screen): `bash tools/rscheck.sh` → `RESULT rscheck: 160 passed, 0 failed`
(2 more with `VAANAM_AI_URL=http://host:port/v1` set: a real answer from the AI endpoint).
The checks named mac-* run the macOS key and command paths on Linux through VAANAM_TEST_OS=macos.
Add a `chk` line there for every new feature. A run that crashes or times out is a FAIL line of
its own (`crash-or-timeout`), also when its output lines were right.

Script steps for the newer parts (each prints one line that a `chk` can match):
`topbar?`, `risk?` (lines held by the destructive-command gate), `cfg?` (live config, `reloads=`),
`voice?`, `say:TEXT` (gives TEXT to the voice rules, no microphone), `save` and `session?`
(persistence; a scripted run saves only with `VAANAM_RESTORE=1`), `lines?` (the last 12 lines of
each pane, to see restored text). A script splits on `;`: never put `;` inside a `keys:` step
(use `||` or `&&` to chain shell commands). To test the microphone path without a microphone,
set `{"voice": {"record_command": "sleep 30"}}` in the temp config.
Each check opens a real Vaanam window for 1 to 3 s (about 90 windows in a run). They use a temp
HOME and touch no real file, but they take the keyboard focus: do not run this, or the Python
window tests, while a person works at the machine. Ask first.

```
cd rust/router && cargo build --release && VAANAM_ROUTER_MODEL=../../router/out/final cargo test --release --lib
cd rust/app    && cargo build --release && cargo test --release && ./target/release/vaanam-rs --self-test
```

The Rust window has a script option for tests without a keyboard. While a script runs, the window
ignores the real keyboard (`vaanam-rs: input locked for the scripted run`). Use a temp HOME:
a test in the real home writes to the real shell history.

```
T=$(mktemp -d); printf 'echo vaanam-ghost-ok\n' > "$T/.bash_history"
HOME="$T" VAANAM_CONFIG_DIR="$T" SHELL=/bin/bash ./target/release/vaanam-rs \
  --script "wait:1500;ghost;keys:echo vaa;wait:400;ghost;press:Tab;wait:400;ghost;quit"
```

| Step | Does | Prints |
|---|---|---|
| `wait:MS` | waits | |
| `ready` | waits until the active pane stands at an empty shell prompt (two looks in a row, 15 s at most) | `READY ok ms=..` or `READY late: ..` |
| `until:TEXT` | waits until the active pane shows TEXT (15 s at most) | `UNTIL ok TEXT` or `UNTIL late TEXT` |
| `keys:TEXT` | types TEXT into the active terminal | |
| `press:KEY` | `Tab`, `Right`, `CtrlRight`, `Esc`, `Enter`, `CtrlEnter`, `CtrlU`, `Down`, `Up` (keys go to an open overlay, find bar, AI card or ssh picker first) | |
| `act:ID` | runs an action of the key table (`new-tab`, `toggle-hud`, `split-right`, ...) | |
| `combo:Cmd+T` | asks which action a key combination gives | `COMBO Cmd+T -> new-tab` |
| `ghost` | type-ahead state, with the reason when nothing shows | `GHOST visible=.. typed=.. suffix=.. why=.. cap=..` |
| `nl?` | plain-English hint state | `NL shown=.. kind=.. cmd=.. source=..` |
| `prog?` | what the program told the window (relay, clipboard, notes, keys, progress) | `PROG relay=.. clip=.. note=.. read=.. refused=.. keys=.. progress=.. last=".."` |
| `pics?` | picture layer state of the active pane: shown, visible, kept, kb, row, col, cells, y, last, z, holes (cells where text won), below, above (pieces painted), virt (placeholder pictures), marks (strips of placeholders) | `PICS ...` or `PICS off` |
| `clip?` | the clipboard text, printed a moment later | `CLIP ".."` or `CLIP -` |
| `keys?` / `shortcuts` / `filter:TEXT` | shortcuts overlay state / open it / search in it | `KEYS open=.. rows=..` |
| `hud?` | side panel state | `HUD shown=.. cpu=.. mem=.. ...` |
| `panes?` | pane tree of the active tab | `PANES n=.. active=.. tree=..` |
| `focus?` / `toast?` | focus mode state / the toast text on screen | `FOCUS ...` / `TOAST ...` |
| `find:TEXT` / `find?` | open the find bar and search / its state | `FIND open=.. text=.. status=..` |
| `findopt:rcwa` | set search options: regex, case, whole word, all tabs | |
| `copy:NAME` | a key in copy mode (`copy:k`, `copy:y`, `copy:Esc`, ...) | |
| `copy?` | copy mode state | `COPYMODE open=.. top=.. sel=.. cell=.. marks=..` |
| `clip?` | the clipboard text | `CLIP ".."` |
| `feed:TEXT` | writes TEXT to the terminal (escapes `\n`) | |
| `ask:TEXT` / `explain` / `ask?` | ask the AI for a command / explain the last output / card state | `ASK open=.. mode=.. busy=.. command=.. error=..` |
| `ssh` / `ssh:TEXT` / `ssh?` | open the ssh picker / filter it / its state | `SSH open=.. rows=.. sel=.. filter=..` |
| `actvia:overlay:ID` (also `click`, `key`, `typed`) / `coach?` | run an action the way a person would / shortcut coach state | `COACH enabled=.. tips=.. learned=.. known=..` |
| `userkeys?` | user key state: wrong entries, prefix waiting, sign, changed ids | `USERKEYS wrong=.. waiting=.. sign=.. mine=.. ask=..` |
| `hit:KEY` | press a key through the user key table | `HIT KEY -> action` or `HIT KEY -> Shell` |
| `settings:key:ID=KEY` | set an action key in the settings window | `SETTINGS ... says="..."` |
| `text?` | last line of each pane of the tab | `TEXT pane=n ...` |
| `rows?` | last 8 command records of the active pane with their prompt row and whether the row text ends with the command | `ROW n=.. exit=.. row=.. end=.. ok=.. text=".."` and `ROWS n=.. right=..` |
| `state` | tabs, theme, zoom, folder | `STATE tabs=.. ...` |
| `live?` | what is alive in the window: timers, terminals, wires | `LIVE term=.. timer=.. wire=..` |
| `size:WxH` | set the window size (200..4000 each) | `SIZE WxH` |
| `tabtime:N` | measure tab change paint time (N 1..200, default 20) | `TABTIME n=.. median=.. worst=..` or `TABTIME none` |
| `sky:NAME`, `newtab`, `shot:PATH`, `quit` | change the sky, new tab, screenshot, end | |
| `quick?` | state of the quick window | `QUICK mine=.. visible=.. active=.. frames=.. shows=.. hides=.. ms=..` |
| `quick:ask` / `quick:show` | the same as a second `vaanam --quick` / only show | |
| `quickkey?` | quick key state | `QUICKKEY state=.. trigger=.. why=.. presses=..` |
| `asks?` / `asks:enter` / `asks:esc` | the question about a workspace / answer it / cancel it | `ASKS ...` |
| `closed-kinds?` | what Reopen would bring back | `CLOSEDKINDS tab,pane` |
| `prof:undo?` | state of the Undo row of the Profiles page | `PROFUNDO shown=.. words=".."` |
| `prof:draft?` | the profile form in the settings window | `PROFDRAFT name=".." folder=".." ...` |
| `prof:copy:NAME` / `prof:from-tab` / `rule:from-tab` | copy a profile / make a profile from this tab / make a rule from this tab | |
| `ws?` | workspaces part of the Profiles page | `WSVIEW form=.. text=".." problem=".."` and `WSLIST undo=.. items=..` |
| `ws:add` / `ws:edit:NAME` / `ws:text:T` / `ws:press` / `ws:delete:NAME` / `ws:undo` / `ws:open:NAME` | the workspace form and its buttons | |
| `settings:focus?` / `settings:focus:NAME` / `settings:press` | the focused button of the settings window / focus a button by its name / press it | `SETTINGSFOCUS name=".."` / `SETTINGSGOTO NAME ok=..` / `SETTINGSPRESS ok=..` |

A button has the name that a screen reader says; the Undo buttons are `undo-profile` and `undo-workspace`.

A new check waits with `ready` and `until:TEXT`, not with a fixed `wait:` for a shell or a program; in the shell of a check use `seen FILE PATTERN`. The command line itself also shows the text: write `echo DO''NE` and wait for `DONE`.

Without a window: `vaanam-rs --nl "who is using port 8080"` prints the plain-English answer;
`vaanam-rs --seconds 20` runs for 20 s and prints `FRAMES n SECONDS s FPS f TICKS t CPU c`
(CPU = percent of one core, start-up included). `VAANAM_TEST_OS=macos` makes the window act as on
a Mac (Cmd keys, login shell, macOS commands). `VAANAM_TRACE=sky` prints pacing changes. `VAANAM_TRACE=start` prints a time line of the start.
`VAANAM_CONFIG_WATCH=look` with `VAANAM_WATCH_MS=200` makes the config watch look every 200 ms.
`VAANAM_SKY_IGNORE_HIDDEN=1` makes the sky draw also when the window is not visible (to measure
pacing on a locked screen). `VAANAM_SSH_CONFIG=FILE` gives the ssh picker another config file.
`VAANAM_AI_URL=http://host:port/v1` turns the AI card on without a config file.
`VAANAM_RESTORE=1` lets a scripted run save and restore the session; `VAANAM_FIRST_RUN=1` forces
the first-run hint; `VAANAM_MAC_VIS=off` switches the macOS visibility poll off.

After a change to `vaanam/keymap.py`, `vaanam/recipes.py` or the command table:
`/usr/bin/python3 tools/gen_rust_data.py` (and `--check` to compare only).

## Stress tests of the Rust window

- `cargo test --release fuzz` sends nasty text (Tamil, emoji, half escapes, very long lines) through every text function.
  `VAANAM_FUZZ=60` makes it long. Add each new text function to `calls()` in `rust/app/src/fuzz_tests.rs`.
- `tools/rsprivate.sh` runs `rscheck.sh` on the private screen that it is started on (any `WAYLAND_DISPLAY` that begins with `vaanam-test`), else on the running one named `vaanam-test`, never on another one and never on the real screen.
- On a very busy machine `restart-end` can fail: it gives the window 1.5 s to end after SIGTERM. At a load of 50 the shell was still there after 1.5 s in 5 of 8 runs, and after 7.5 s in 1 of 8. Run it again at a lower load before you search in the code; do not remove the check.
- `tools/rsmonkey.py --runs 6 --steps 400 [--mac]`: random actions in a real window, only when `WAYLAND_DISPLAY` begins with `vaanam-test`. One seed = one run
  that can be repeated. `--die` kills the window at the end; the next window must show all its shells again.
- Script steps for these tests: `panic` (an error inside a guarded callback), `die` (kill -9). `VAANAM_SCRIPT_GAP=20` makes a script fast,
  `VAANAM_ANCHOR_DIR=DIR` keeps test shells away from the real ones.
- A new shell script that opens windows must select the private screen itself, and stop when `WAYLAND_DISPLAY` does not begin with `vaanam-test`.
- `bash tools/test_install.sh` tests the move of the old Python launcher (temporary HOME).

## Termscore: how complete is the terminal

Termscore is a program that runs inside a terminal window. It asks the terminal by escape codes and reads the answers.
It uses the standard library only. It knows nothing about Vaanam; only `tools/termscore/vaanam.json` does.
The contract of all its files is `specs/termscore.md`.

In any terminal: `/usr/bin/python3 tools/termscore.py`. It prints the table, then one line of JSON.
`--json FILE` writes the JSON to a file. `--no-speed` skips the numbers.

The whole score of Vaanam, on a private screen only (see "Without a real screen"; the program refuses a real screen):

```
/usr/bin/python3 tools/termscore.py --drive tools/termscore/vaanam.json --runs 3 --out new.json
```

Take `/usr/bin/python3`: another Python has no PyGObject, then the click and the key-to-echo row are only `not measured`.

One run takes 6 to 10 minutes, so 3 runs take about 25 minutes on a busy computer. The private screen helper stops after its own time limit: give it enough time. `--only inside,cells,facts,numbers` runs a part of it.

Compare two results: `/usr/bin/python3 tools/termscore.py --compare tools/termscore/baseline.json new.json`.
It prints WON, LOST and SLOWER. The exit code is 1 when a row was lost.
A row is FAIL when any run failed; rows that differ between the runs are listed as unstable.

The words: `pass` (the terminal proved it), `FAIL` (the terminal did it wrong), `none` (not supported: no answer),
`not measured` (this run had no way to look; it does not count). No answer is no proof.
Numbers do not count in the total: a busy computer changes them. When the load per core is above 1,
the numbers of two results are not compared (`NUMBERS NOT COMPARED`). Memory here is the memory the
program alone needs: `Pss_Anon` + `Pss_Shmem` + `SwapPss` of `smaps_rollup`, without its program files.

Table 1 holds the rows the terminal answered itself. Table 2 holds the rows a check from outside proved.

After new features: run it, read WON, then write the new file over `tools/termscore/baseline.json` in the same commit.
Never do that to hide a LOST row.

A new feature that needs a fact: add an entry to `facts` in `vaanam.json`. `cmd` is the program in the window,
`script` holds the script steps, `want` is a regular expression on the output. Use `pixels` for a colour in a picture,
and `absent` when there is no such part yet.

A click test runs without D-Bus (`DBUS_SESSION_BUS_ADDRESS` points at a missing socket in the temp home),
because the desktop portal would otherwise open the link in your real browser.

Another terminal: write an adapter file like `vaanam.json` with at least `name` and `inside` (a command list with `{cmd}`).

The tests of the program itself: `/usr/bin/python3 -B tools/termscore/test_termscore.py`.
They need no window and take about 2 minutes. The program has its own small terminal with bugs on request.

The driver keeps `HOME` empty, so the shader cache of the driver is empty too and `prompt_ms` is the first start after an update.

## Names, roles and keys only

`tools/a11y.py` starts a window for each card with a temp home, on the private screen only (it refuses any other). It reads the tree of AT-SPI and prints one line for each part with a problem, then `RESULT a11y: N cards, 0 problems`. It does not use a real screen reader. `--only settings-text,find` takes only these cards. `--list` prints the names of the cards. `--tree CARD` prints the whole tree. `--bin PATH` uses another program. `--mac` uses the Mac keys. The kinds are "no name", "no role", "no way" (no focus, no key, no place in a list), "silent picture" and "log" (a GTK warning).

`tools/keyonly.py` sends real keys, never the pointer. It checks settings, a profile with its own key, a colour rule, sorting tabs, the size of a pane, the areas and every card. It reads the focus from the same tree and prints `RESULT keyonly: N passed, 0 failed`.

The script steps `a11y?`, `said?`, `area?`, `calm?` and `prof?` print the state that the checks compare. `a11y?` prints the parts that react to the mouse with their role and if the keyboard reaches them. `said?` prints the texts that were given to the screen reader. `area?` prints the area, the open card and the focus. `calm?` prints motion, contrast and text scale. `prof?` prints the open form. `VAANAM_TEST_DESK=still,contrast,scale=1.5` (or the step `desk:still`) plays a desktop that asks for these.

## The on-device model

```
rust/router/target/release/vaanam-router --model router/out/final "who is using port 8080"
rust/router/target/release/vaanam-router --model router/out/final --bench router/data/test.jsonl --fails /tmp/fails.jsonl
```

`router/human/human3.jsonl` is the clean exam (95.6 %). Do not tune code or data on it.
Use `router/data/test.jsonl` for daily work. See `router/README.md` to retrain.

## Writing a window check

- One file for each area, `tools/checks.d/<area>.sh`. rscheck.sh reads it into its own shell: `p` and `f` are the counters there, never use these names (`tools/unit.py` checks it).
- Wait for a state: `ready`, `until:TEXT`, `seen FILE PATTERN`. A fixed time is too short on a busy computer.
- A check that writes `config.json` writes it again for the next check, or removes it: twice a check failed because of what the one before left behind.
- `--exec "exec bash"` starts a shell without the shell marks: `cmds?`, `jump:` and `ready` need the normal start, without `--exec`.
- A locked input (every `--script` run) also stops the answers of VTE to a program (DA, DSR, DECRQM). Test answers with `--seconds N` and no script.
- A helper that calls `wait` must not run inside `$(..)`: the window is no child of that subshell, so `wait` returns at once. Put the text into a variable.
- A window started without a script stays open. End it by its process id, and end its shells too: the anchor keeps them for ten minutes.
- Checks of a changed `config.json` can fail when no inotify instance is free (`/proc/sys/fs/inotify/max_user_instances`, often 128). The private screen helper of the loop prints a note then. Look at that before you search in the code.
- Look at a picture also when all checks are green: the first picture in the text stood two rows too low and no check saw it.
- A check of the risk rule uses a command that the rule really holds, and only with a temp HOME.
- After every script step comes a pause of 600 ms (`VAANAM_SCRIPT_GAP=50` makes it short).
- A script whose last step is `wait:` ends at once: put `quit` after it.
- In bash `$!` of a FUNCTION with a redirection in the background is a subshell and not the program: call `env ... timeout ... &` directly, then the program is the child of `$!`.

## Without a real screen

Run a headless compositor in its own session, then point the window at it:

```
dbus-run-session -- gnome-shell --headless --no-x11 --wayland-display=vaanam-test --virtual-monitor 1600x1000
WAYLAND_DISPLAY=vaanam-test ./target/release/vaanam-rs --script "wait:1500;shot:/tmp/shot.png;quit"
```

Pictures come from the `shot:PATH` script step. `VAANAM_TEST_FLOW=1` lets a scripted run reach the
flow features (stars, alerts), `VAANAM_TEST_STARS=1` fills the star map, and `VAANAM_TEST_OS=macos`
makes the window act as on a Mac.

## The long run (soak)

`tools/soak.py` runs the Rust window for an hour on the private screen: ordinary work in cycles,
then restarts. It measures memory (anon + swap), threads, fds, processes, temp files and CPU, and
judges the trend of each. A row that GROWS or a bad log line is a finding.

```
WAYLAND_DISPLAY=vaanam-test /usr/bin/python3 tools/soak.py --minutes 60 --out /tmp/soak
```

`--report FILE.json` prints the verdict of a saved run without a window. `--only tabs,output`
runs only these parts; `--skip` leaves them out. Exit code 0 when no finding, 1 otherwise.
Each cycle ends with the script step `live?`; `term` and `wire` must be the same at the end of every cycle, and `vte` may stay up to 2 higher.

## Omarchy

`tools/omarchy/run.sh` starts Arch Linux with Hyprland and the config of Omarchy in a container, presses real keys and
goes through all themes. `--package` builds the Arch package first. It needs docker and a GPU, and opens nothing on your screen.

## Do not

- Do not play sound in tests.
- Do not run real `sudo`, install or kill commands in a test. Check the text of the command.
- Do not write to the user's real config: set `XDG_DATA_HOME` / `VAANAM_CONFIG_DIR` to a temp folder.

## Real keys and pointer

Scripted steps call the functions behind the keys. They do not prove that a key or the pointer
reaches them. For that, start the private headless GNOME session (see above) and send real input
to it over its own D-Bus session (address in `/proc/<pid of gnome-shell --headless>/environ`):

- `org.gnome.Mutter.RemoteDesktop`: `CreateSession`, `Start`, `NotifyKeyboardKeysym(keysym, pressed)`.
- Pointer: also `org.gnome.Mutter.ScreenCast` `CreateSession({'remote-desktop-session-id': id})`,
  `RecordMonitor('Meta-0', {})`, then `NotifyPointerMotionAbsolute(stream, x, y)` with screen pixels.
- Press Esc twice before you start the window: GNOME starts in its overview, and the search field
  there takes the keys.
- `VAANAM_TRACE_PEEK=1` prints every event of the hover card.
- Cmd+Left, Cmd+Right and Cmd alone belong to GNOME there: test them on a Mac.
- Wait 6 s after the start of the window and 3 s after F11, move the pointer once, make one harmless drag, then test: the first press of a new virtual mouse is lost. Leave 0.4 s between Control down and the click. `--script` locks the real keyboard: do not mix both.
- `tools/pointertest.py PATH` tests the block selection for the middle button and the mouse in copy mode with real pointer events; GNOME 50 switches the paste with the middle button off by default, so the test reads the primary selection with a window of its own.
- Without a keyboard no window on the private screen is ever active; a virtual keyboard that goes away takes the focus with it. So keep ONE RemoteDesktop session open for the whole test.
- The portal reads the menu entries when it starts: put `net.hd.Vaanam.desktop` into `$XDG_DATA_HOME/applications` of the private screen and end its portal process once; D-Bus starts it again.
- The button "Add" of the desktop's question can be pressed through AT-SPI.

`tools/realkeys.py --binary PATH [--relay 0|1|-]` presses real keys at a real window (Ctrl+S, Ctrl+Q, Ctrl+Z and fg, Ctrl+C at a flood of output, sizes during output, exact keys) and prints `RESULT real keys ..`.
`tools/exactkeys.py --binary PATH [--only NAME,NAME]` presses real keys with all five flags (press, repeat, release, text, shortcuts, a program that dies, sizes, other layouts, dead keys) and prints `RESULT exact keys: ..`. It needs the private screen. `tools/keyshow.py` is the program inside.
`tools/movetest.py --binary PATH [--relay 0|1|-] [--moves 10]` moves a tab between two windows while a counted stream runs in it and prints `MOVE moves=10 same=true missing=0 double=0 ..`. Both need the private screen. With `--relay 0` movetest can lose lines: only the relay can stop at a clean place.
