# Contributing to Vaanam

## 1. What Vaanam is

Vaanam is a terminal emulator for Linux whose whole window is a living, GPU-drawn sky: a real VTE terminal sits on frosted glass above an animated shader. It is built for people who live in SSH sessions and talk to local AI servers.

## 2. Build it

Linux (Rust window):

```
sudo apt install libgtk-4-dev libvte-2.91-gtk4-dev
cd rust/app && cargo build --release && cd ../..
./install.sh --rust
```

The Python window needs `python3-gi gir1.2-gtk-3.0 gir1.2-vte-2.91 python3-cairo libepoxy0` (Debian / Ubuntu). `./install.sh` installs it; `./bin/vaanam` runs it from the checkout. `./install.sh --link` is developer mode.

macOS:

```
brew install gtk4 vte3 rust
./install-mac.sh --check
./install-mac.sh
```

## 3. Run the checks

Rust:

```
cd rust/router && cargo test --release --lib
cd rust/app && cargo test --release && ./target/release/vaanam-rs --self-test
```

Scripted window checks: `bash tools/rscheck.sh` (160 checks, about 9 minutes). It opens real Vaanam windows for 1 to 3 s each and takes the keyboard focus. On a normal desktop it asks for `RSCHECK_HERE=1` first, because the windows open on your screen. It uses a temp HOME and touches no real file.

Python (from the repository root, with `/usr/bin/python3`):

```
for f in vaanam/*.py tools/*.py; do /usr/bin/python3 -m py_compile "$f" || echo FAIL $f; done
/usr/bin/python3 tools/unit.py | tail -n 1
```

`tools/unit.py` holds the logic checks; add yours there with `ok("area: what must be true", condition, detail)`. The window tests (`tools/ghosttest.py`, `tools/keytest.py`, `tools/tour.py`, `tools/tour2.py`, `tools/pacing.py`, `tools/sessiontest.py`) need an unlocked screen and take the keyboard. All of them in one go: `bash tools/checkall.sh`. Details are in `docs/TESTING.md`.

## 4. Rules for Rust code

Read `docs/RUST-LESSONS.md` before you write Rust for the window. The short list:

- Never hold a `RefCell` borrow across a GTK or VTE call that can emit a signal. Clone what you need, drop the borrow, then call.
- Never hard-code a key text. Take it from the key table (`keymap::pretty`).
- Every way out must save: the close request, the `quit` action and the script `quit` step go through one function.
- A test must not depend on the machine. Pass the search folders in as arguments.
- No `#[cfg(target_os)]`; ask `crate::os::is_mac()` instead. No link to a framework: macOS code loads at run time with `libloading`, checks every pointer, and has an off switch.
- A thing on screen all the time must not be a `DrawingArea`. Render a texture when the value changes.
- No file-level `#![allow(dead_code)]` in a file the window uses. Put `#[allow(dead_code)]` on the one item, with the reason.
- Timers: `timeout_add_local` on the main thread. A one-shot source removes itself; clear the stored id inside the closure.
- Find a line by its text, not by a line number from an older copy.
- Keep a field when you use it. Read your own file once from top to bottom before you send it.
- No `unwrap()` outside tests. No new crate without a reason. The build must have no warnings. Every pure function has tests.

## 5. How to add a feature

- A sky: copy a scene in `vaanam/shaders/` and add a theme in `vaanam/themes.py`.
- A plain-English request: add a pattern or a recipe in `vaanam/nl.py` and `vaanam/recipes.py`. To retrain the on-device model, see `router/README.md`.
- A key: add it to `vaanam/keymap.py`, then run `/usr/bin/python3 tools/gen_rust_data.py` (`--check` only compares).

## 6. Pull requests

One change per request. Say how you checked it: which test you ran and what it printed. For a change that people can see, add a picture. Open the picture and look at it; a test that passes can still look wrong.

## 7. Privacy rules

- No real host names, addresses, user names or keys in code, tests or pictures. Use `example.com`, `192.0.2.x`, `you@home`.
- Defaults that name a server are empty strings. A feature without its setting stays hidden or says what to set.
- Tests use a temp HOME and `VAANAM_CONFIG_DIR`; they never write to the real config.
- No telemetry. The app talks only to the servers in your config.

## 8. Licence

Vaanam is MIT licensed. A contribution is given under the same licence.
