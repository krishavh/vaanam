# Vaanam on macOS

State on 2026-12-20: the Mac product is the Rust window (`rust/app`, binary `vaanam-rs`, GTK 4).
It builds and runs on an M3 Pro (macOS 27, Homebrew GTK 4.24, VTE 0.84). The Python app also has a
macOS port (`vaanam/platform.py`), but its sky does not draw there (see "Found the hard way").

## Install

```
brew install gtk4 vte3 rust
./install-mac.sh --check     # changes nothing
./install-mac.sh             # build + ~/Applications/Vaanam.app + ~/.local/bin/vaanam
./install-mac.sh --uninstall
```

Later: `vaanam --update`, or *Help > Update Vaanam*. It builds the newest version and replaces the app.

`--python` installs the old Python app in place of the Rust window. `--with-router` also builds
the model helper.

## Keys

| Keys | What happens |
| --- | --- |
| Option+Left / Option+Right | move one word |
| Option+Backspace | delete the word before the cursor |
| Option+Delete | delete the word after the cursor |
| Cmd+Left / Cmd+Right | start / end of the line |
| Cmd+Backspace | delete to the start of the line |
| Option+Right (with a grey suggestion) | take one word of the suggestion |

The switch is `"mac_text_keys"` (default `true`). Moving between panes by direction is
Cmd+Option+Arrow. With `"mac_text_keys": false`, Option+Arrow moves between panes as before.

Other keys:

| Keys | What happens |
| --- | --- |
| Cmd+Shift+S | star map |
| Cmd+K | one bar |
| Cmd+Up / Cmd+Down | jump between commands |
| Cmd+Shift+C | copy the last output |
| Cmd+Y | peek at the last file name on the screen |
| Cmd (hold) + pointer on a file name | peek at that file |

## Menu bar and drop

The Mac build has a real menu bar, made from the key table. Drop a file on the window and its path
is typed; a folder on an empty prompt gives `cd`.

## The one rule: no cross-compile, so macOS code must compile on Linux

- No `#[cfg(target_os)]` in `rust/app`. Choose at run time with `crate::os::is_mac()`.
- macOS system libraries are opened by path with `libloading` (OpenGL framework, libproc,
  libSystem). A wrong symbol name then fails at run time on the Mac, not at build time on Linux:
  print one clear line and go on without the feature.
- Every difference between the two systems lives in `os.rs` (process folder, foreground program,
  default font, open-file limit) and `sysinfo.rs` (CPU, memory, disk, network numbers).
- Commands for plain English: `"mac"` entry next to `"cmd"` in `vaanam/recipes.py`; then
  `python3 tools/gen_rust_data.py`.
- Keys: the `mac` column of `vaanam/keymap.py`.

## How to test without a Mac

- `VAANAM_TEST_OS=macos vaanam-rs ...` makes `os::is_mac()` true on Linux: Cmd key caps, the
  login-shell argument, the macOS commands of plain English, the open-file limit clamp.
- `VAANAM_TEST_OS=macos vaanam-rs --nl "battery status"` prints the macOS command.
- `vaanam-rs --decide-run "diskutil zeroDisk /dev/disk4"` prints the verdict on any system.
- `--script "wait:1200;state;quit"` prints `mac_text_keys=true`.
- Pure parsers (`vm_stat`, `netstat`, `ps` text) have unit tests with sample text.
- The rest needs the Mac. Make a kit (a source tarball with a short list of steps to run there) and send the
  full output of each step back. Scripted runs lock the keyboard, so nobody's keys reach the test
  window. Use a temporary `HOME` in test steps: a test in the real home writes to the real shell
  history.

## Found the hard way

1. **The shell died at once (status 11).** VTE closes all file descriptors in the child before
   `exec`. With a soft open-file limit of 1,048,576 (the macOS default in some terminals) its
   loop overflows the stack. `os::clamp_nofile()` lowers the soft limit to 10,240 at start.
2. **The shell must be a login shell** (`zsh -l`), or `PATH` has no Homebrew.
3. **A fast zsh shows no prompt until the first key** when it starts before the terminal has its
   real size. The shell starts after the first size is known.
4. **An rc file that runs a program** (`conda`, `brew shellenv`) is the foreground program for a
   moment. Type-ahead must look again, not give up.
5. **Cost is per frame, not per shader.** A profile showed our GL calls are small; the time goes
   to GTK's present of the retina window and to cairo nodes. So: pace by time (30 frames a second,
   12 when nothing happens), cap the sky's offscreen size (420,000 pixels), pause when the window
   is hidden or the screen is locked, and never use a `DrawingArea` for a thing that is on screen
   all the time (render a texture when the value changes).
6. **GTK 3 on macOS does not deliver draws to a `GtkGLArea`.** The Python sky stays empty there.
   `VAANAM_SKY=off` gives the Python app a plain gradient.

## Measured on a Mac (M3 Pro, macOS 27.3, 2640x1640 window)

| Kit | Change | Idle CPU, screen locked |
|---|---|---|
| 6 | first Rust window | 8.0 to 9.3 % |
| 7 | rest pacing (12 fps), panel shapes as textures | 4.0 % |
| 8 | the app asks the NSWindow if it is visible (`macwin.rs`, once a second) | 0.9 to 1.8 % |

macOS does not tell GTK that a window is covered or the screen is locked (`is_suspended` stays
false), so `macwin.rs` reads `occlusionState` through the Objective-C runtime; `VAANAM_MAC_VIS=off`
switches that off. With the window visible and at rest, the cost is the frame itself (about 8 %
at 12 fps on that screen): this is why the sky stands still after `still_after` seconds.

## Not done on macOS

- CPU temperature is not shown.
- The app is signed ad hoc only. macOS asks once before the first start.
- Option as Meta for letters (Option+B, Option+F, Option+.) is not there: Option+letter types the
  macOS special character.
- Everything from 2026-12-21 and 2026-12-22 is not tested on a Mac yet (kit 18).
