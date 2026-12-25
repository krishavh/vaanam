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
| `keys:TEXT` | types TEXT into the active terminal | |
| `press:KEY` | `Tab`, `Right`, `CtrlRight`, `Esc`, `Enter`, `CtrlEnter`, `CtrlU`, `Down`, `Up` (keys go to an open overlay, find bar, AI card or ssh picker first) | |
| `act:ID` | runs an action of the key table (`new-tab`, `toggle-hud`, `split-right`, ...) | |
| `combo:Cmd+T` | asks which action a key combination gives | `COMBO Cmd+T -> new-tab` |
| `ghost` | type-ahead state, with the reason when nothing shows | `GHOST visible=.. typed=.. suffix=.. why=.. cap=..` |
| `nl?` | plain-English hint state | `NL shown=.. kind=.. cmd=.. source=..` |
| `keys?` / `shortcuts` / `filter:TEXT` | shortcuts overlay state / open it / search in it | `KEYS open=.. rows=..` |
| `hud?` | side panel state | `HUD shown=.. cpu=.. mem=.. ...` |
| `panes?` | pane tree of the active tab | `PANES n=.. active=.. tree=..` |
| `focus?` / `toast?` | focus mode state / the toast text on screen | `FOCUS ...` / `TOAST ...` |
| `find:TEXT` / `find?` | open the find bar and search / its state | `FIND open=.. text=.. status=..` |
| `ask:TEXT` / `explain` / `ask?` | ask the AI for a command / explain the last output / card state | `ASK open=.. mode=.. busy=.. command=.. error=..` |
| `ssh` / `ssh:TEXT` / `ssh?` | open the ssh picker / filter it / its state | `SSH open=.. rows=.. sel=.. filter=..` |
| `actvia:overlay:ID` (also `click`, `key`, `typed`) / `coach?` | run an action the way a person would / shortcut coach state | `COACH enabled=.. tips=.. learned=.. known=..` |
| `text?` | last line of each pane of the tab | `TEXT pane=n ...` |
| `state` | tabs, theme, zoom, folder | `STATE tabs=.. ...` |
| `sky:NAME`, `newtab`, `shot:PATH`, `quit` | change the sky, new tab, screenshot, end | |

Without a window: `vaanam-rs --nl "who is using port 8080"` prints the plain-English answer;
`vaanam-rs --seconds 20` runs for 20 s and prints `FRAMES n SECONDS s FPS f TICKS t CPU c`
(CPU = percent of one core, start-up included). `VAANAM_TEST_OS=macos` makes the window act as on
a Mac (Cmd keys, login shell, macOS commands). `VAANAM_TRACE=sky` prints pacing changes.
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
- `tools/rsmonkey.py --runs 6 --steps 400 [--mac]`: random actions in a real window, on the private screen only. One seed = one run
  that can be repeated. `--die` kills the window at the end; the next window must show all its shells again.
- Script steps for these tests: `panic` (an error inside a guarded callback), `die` (kill -9). `VAANAM_SCRIPT_GAP=20` makes a script fast,
  `VAANAM_ANCHOR_DIR=DIR` keeps test shells away from the real ones.
- A new shell script that opens windows must select the private screen itself, and stop when `WAYLAND_DISPLAY` is not `vaanam-test`.

## The on-device model

```
rust/router/target/release/vaanam-router --model router/out/final "who is using port 8080"
rust/router/target/release/vaanam-router --model router/out/final --bench router/data/test.jsonl --fails /tmp/fails.jsonl
```

`router/human/human3.jsonl` is the clean exam (95.6 %). Do not tune code or data on it.
Use `router/data/test.jsonl` for daily work. See `router/README.md` to retrain.

## Without a real screen

Run a headless compositor in its own session, then point the window at it:

```
dbus-run-session -- gnome-shell --headless --no-x11 --wayland-display=vaanam-test --virtual-monitor 1600x1000
WAYLAND_DISPLAY=vaanam-test ./target/release/vaanam-rs --script "wait:1500;shot:/tmp/shot.png;quit"
```

Pictures come from the `shot:PATH` script step. `VAANAM_TEST_FLOW=1` lets a scripted run reach the
flow features (stars, alerts), `VAANAM_TEST_STARS=1` fills the star map, and `VAANAM_TEST_OS=macos`
makes the window act as on a Mac.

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
