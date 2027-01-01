# Rust lessons for `rust/app` (GTK 4 + VTE)

Each item cost a build or a test run. Read it before you write Rust for the window. The drivers add this
file to every Rust job by themselves. A new lesson goes to the end of the file without a number, as a line
that starts with `- `; the next learning step of the loop gives it a number and a place. So two branches
never use the same number.

## The compiler said no

1. **`Cell<Option<SourceId>>` has no `get()`.** `glib::SourceId` is not `Copy`. Test "is a timer set" with `let cur = cell.take(); let set = cur.is_some(); cell.set(cur);`, or keep a `Cell<bool>` next to it.
2. **Timers:** on the main thread use `glib::timeout_add_local` / `timeout_add_local_once`. `timeout_add_once` needs `Send` and does not compile with `Rc`. Bring `glib` in with `use gtk4::glib;`.
3. **A one-shot source removes itself.** Clear the stored `SourceId` inside the closure. Never call `remove()` on a source that already ran: GLib aborts.
4. **VTE 0.10 crate (`vte4`):** there is no `TextRange`. Text of a region: `term.text_range_format(vte4::Format::Text, start_row, start_col, end_row, end_col)` with `i64` values; it returns `(Option<GString>, usize)`. `text_selected(..)` returns `Option<GString>`: `.map(|s| s.to_string())`. Pointer coordinates are `f64`.
5. **`as_ptr()` on a GTK object** needs `use gtk4::glib::object::ObjectType;` (or the prelude).
6. **`child.try_wait()` needs `&mut`.** Keep the `Child` in a `RefCell` and `borrow_mut()`.
7. **A method that takes `self: &Rc<Self>` cannot be called from `&self` methods.** Keep `&self` and use a flag that code with the `Rc` reads later, or a `Weak<Self>` stored in the struct (`Rc::new_cyclic`).
8. **Two traits with the same method name** (`is_visible` of `WidgetExt` and of another trait): call it as `WidgetExt::is_visible(&w)`.
9. **`format!` with a named argument that the text does not use** is an error. Remove it.
10. **Keep a field when you use it.** If `save()` reads `self.dir`, the struct needs `dir`. Read your own file once from top to bottom before you send it.
11. **`CssProvider::load_from_data` is old.** Use `load_from_string`.

## It compiled, and was wrong

12. **Never hold a `RefCell` borrow across a GTK or VTE call that can emit a signal** (`grab_focus`, `set_visible`, `feed_child`, `close`, a callback of your own). Clone what you need, drop the borrow, then call. A double borrow panics and ends the app.
13. **Never hard-code a key text.** Toasts and hints take it from the table: `keymap::pretty(&keymap::first_key(id, mac), mac)`. A hard-coded `⌘⇧Z` was wrong on the Mac.
14. **`feed_child` does nothing when input is disabled.** Scripted runs lock the keyboard (`set_input_enabled(false)`). Feed through `Term::feed_text` / `Term::feed_raw`, which switch input on for the call. `feed_child` emits `commit` on that terminal: guard against loops.
15. **Do not move a widget that holds the keyboard focus.** `GtkPaned` warns ("Error finding last focus widget"). Clear the window focus first (`root.set_focus(None)`), move, then focus the right terminal again.
16. **Every way out must save.** The window close request, the `quit` action and the script `quit` step are three paths. State that must survive (session) goes through one function that all three call.
17. **A path relative to `CARGO_MANIFEST_DIR`: count the `..`.** `rust/app/..` is `rust/`. A test must build the wanted path the same way, not compare a text ending.
18. **"Write a program, then run it" in tests** can fail with `Text file busy` (os error 26) when another test thread forks at that moment. Close and sync the file first, and retry the spawn on error 26 (`spawn_retry`). A fake script must `exec sleep 30`, or the kill leaves the sleep behind.
19. **A test must not depend on the machine.** The repo has a real helper and a real model; a test that expects "not found" needs a function that takes the search folders as arguments (`find_in(env, home, exe_dir, ...)`).
20. **macOS code must load at run time.** No `#[cfg(target_os)]`, no link to a framework. Open the library by path with `libloading`, check every pointer for null, check `class_respondsToSelector` before `objc_msgSend`, and give an off switch (`VAANAM_MAC_VIS=off`).
21. **GTK on macOS does not report "window hidden".** `Window::is_suspended` works on Linux only. On macOS ask the `NSWindow` (`occlusionState`) on a 1 s timer.
22. **A thing on screen all the time must not be a `DrawingArea`.** GSK rasterizes its cairo node on the CPU in every frame of the window. Render a `gdk::MemoryTexture` when the value changes and show it in a `Picture`.

## How to send a patch

23. **One SEARCH block = 3 to 8 lines that are in the file exactly once.** A block that starts at `#[test]` or at `| "shortcuts"` matches many places and the whole answer is thrown away.
24. **A new file plus many edits in one answer hits the token limit.** New file first (whole file), then a second job that wires it into `main.rs`.
25. **After each feature add one line to `tools/rscheck.sh` that proves it** (a script step that prints state, and a `chk` on that line). Wait with `ready` and `until:TEXT`, not with a fixed time.

## Cleaning up

26. **"multiple associated items are never used" does not mean the `impl` is dead.** The compiler lists the dead items by name under that line. Delete only the named ones.
27. **Find the line by its text, not by a line number from an older copy.** A fix for "needless `mut` at line 762" removed a needed `mut` 1,100 lines further down.
28. **No file-level `#![allow(dead_code)]` in a file the window uses.** It hides real dead code. Put `#[allow(dead_code)]` on the one item, with the reason.

## State, callbacks and GTK

29. **`if let Some(x) = self.cell.borrow().clone() { .. self.cell.borrow_mut() .. }` panics.** In edition 2021 the borrow lives to the end of the `if let` block. Take the clone into a variable first. The same for `match self.cell.borrow()...`.
30. **No empty function.** If a part is not done, say it. Compare a long answer with the spec point by point: the most important safety rule was missing once, and the answer did not say so.
31. **Focus the terminal after `present()`**, in an idle callback, and make buttons in the tab strip not focusable. GTK gives the first focus to the first focusable widget.
32. **An overlay child with `halign`/`valign` Center has its natural size**: a `DrawingArea` then has size 0 and draws nothing. Use Fill.
33. **`measure()` of a hidden widget gives 0.** Compute the size, or measure after it is shown.
34. **`set_size_request` is a minimum.** A `Picture` is as large as its paintable: scale the paintable (`Snapshot` + `texture.snapshot` + `to_paintable`).
35. **GTK sends motion and leave events by itself** when a widget appears. Ignore a motion without a move; check `contains_pointer()` a moment after a leave.
36. **A closure on a terminal's own widget must hold a `Weak<Term>`.** A strong one keeps every closed pane alive.
37. **One CSS provider for the process, and no `load_from_string` while scrolling.**
38. **VTE sends `termprop-changed` for its own properties too.** They are not all strings: compare the name first. The signal comes after the whole chunk: the order of prompt, start and end is not fixed.
39. **`PS0`, `PROMPT_COMMAND`: put our text first.** A `PS0` that ends with a backslash escapes the first `$` of ours. In zsh hooks `local e=$?` is the first statement, before `emulate -L zsh`.
40. **`gtk4::Entry` handles Return itself.** A key controller in the bubble phase on the entry never sees it. Use `PropagationPhase::Capture` on the entry, plus `connect_activate`.
41. **New window code goes into its own file** (`script.rs`, `reload.rs`, `sessionglue.rs` show the way: `use super::*;`, `pub(crate)` functions), not into `main.rs`.
42. **Ask for hard logic as a pure state machine with the time as a parameter** (`gate.rs`). Asked for inside a poll loop it came back as a stub that lost events.
43. **Do not edit while a build waits or runs.** The release program is built first, the tests later: green tests of the new source and an old program.
44. **A file monitor can be dead: this computer runs out of inotify instances.** A safety setting is read from the file at each use (`ctlglue`), never only from the monitor.

## Tests and real input

45. **A scripted step is not a key press.** Test new keys and pointer work with real input (`docs/TESTING.md`, "Real keys and pointer").
46. **A test table with one row per line fails one row per run.** Collect all wrong rows, then assert.
47. **A real click on a link in a test opens the owner's browser through the desktop portal.** The helper `screen` of the loop catches it now (temp home, dead handler). On any other private screen give the window a dead D-Bus address (`DBUS_SESSION_BUS_ADDRESS=unix:path=$T/no-bus`).
48. **Real input:** wait 0.4 s between Control down and the click; the first press of a new virtual mouse is lost; wait 6 s after the start; `--script` locks the real keyboard, so do not mix both.
49. **A value set on the terminal's vadjustment inside its own value-changed signal is lost when VTE made the change: the adjustment and the picture then differ.** Put it back in contents-changed; no wrong frame is painted. Test what is painted (`text_format`), not only the adjustment.
50. **A window test sets `VAANAM_ANCHOR_DIR` too, not only HOME**, or it can take the shells of a real window.
51. **Files of a new kind get a folder of their own:** checks count the files in the run folder of the anchor.
52. **A test that names a wrong expected value is the most frequent red.** Work the example out by hand before you change the code. But look first: one red group showed a real fault (sixel colours were never set).
53. **Before you call it slow or fast: alternate the variants and compare the fastest runs.** Single runs on a busy computer differ by a factor of 3.
54. **Measure a constant before you choose it:** a guess for the brightness of a sky was far off.

## Speech and text from outside

55. **Text from a microphone, an AI, a host name or a file goes to the prompt as ONE clean line.** A newline or a carriage return runs the line. An escape byte can end a bracketed paste. So: turn line breaks and tabs into one space, then remove every other control character (0x00-0x1f, 0x7f and also 0x80-0x9f) and the invisible ones (U+200B-200F, U+2028-202E, U+2066-2069). Keep normal letters such as "é". Never add an Enter.
56. **A spoken yes never runs a destructive command.** The microphone also hears the TV and other people. For a command that loses data the answer to any spoken yes is "keep waiting": only a key press runs it. A spoken no always cancels. In a mixed sentence the no wins. Compare whole words: "yesterday" is not yes, and "don't do it" is not "do it".
57. **Every way out of a request must show something to the user.** Open the card before you ask. When the answer or the error comes, look if the card is still open; if not, use a toast. An empty sentence: say so and do not ask the AI. AI off: say so. Test with the AI on.

## Panes, windows and moved shells

58. **`vte_terminal_set_pty(NULL)` crashes in VTE 0.84** (the crate allows `None`). To take a terminal off its shell give it an empty pty: `vte4::Pty::new_sync(..)`. And a `vte4::Terminal` that spawned a shell sends it SIGHUP when it is finalized, also from a `thread_local` at the end of the process: leak one reference when the shell must live on.
59. **`GtkPaned` scales its position by itself** when its size changes at the next layout. After `set_position` on an outer `Paned` the inner ones move too: set the inner position multiplied by old size / new size, or build new `Paned`s.
60. **On Wayland a drag that nobody takes ends with:** button up, `leave` of our window, `drag-cancel`. So "the pointer is outside" is true for every such drop. Look at the time since `leave`.
61. **`std::process::exit` and `_exit` run no `Drop`.** A socket file, a lock or a temp folder that a `Drop` removes stays there. Remove it in `anchor::bye()` (every normal way out calls it) and before the `_exit` in `updateglue::restart`, and let the next start clear away what a killed window left.

## The user's keys

62. **Every key belongs to the user.** An action in `vaanam/keymap.py` can get another key or none. The keys that the user changed run in `userkeysglue::key` before the fixed code of the key handler. So: a new shortcut goes into the table, its text comes from `keymap::first_key` (it can be empty: then leave the hint out), and a new hard-wired key test in `main.rs` stands after that call.
63. **Two defaults can share one key** (Alt+Right on a Mac). Ask who has a key with `userkeys::Keys::find`, not with your own compare.
64. **A test pattern `Ctrl+Shift+T` also finds `Ctrl+Shift+Tab`.** End the pattern with a space or the end of the line.

## Colours, fonts and profiles

65. **A raw string that holds colours needs `r##"..."##`.** `r#"..."#` ends at the first `"#`, and JSON with colours is full of `"#ffffff"`. Use `r##"..."##` (or more hashes) for any raw string that contains `"#`.
66. **`connect_visible_child_notify` of the tab stack runs while `State` is mutably borrowed.** Do the work in an idle callback (`glib::idle_add_local_once`), not in the signal handler.
67. **A view that compares "old and new selection" must keep the old id.** After the list is filtered, the old index points at the new row. Store the id, not the index.
68. **VTE has no minimum contrast.** Only the palette and the default text can be corrected, and only before `set_colors`. A program that sends its own RGB colours keeps them.
69. **A panel with ellipsized labels gets their natural width.** Call `set_max_width_chars` on the label, or the panel grows with the text.
70. **`os::foreground_name` is argv[0].** For a script it is the interpreter (`bash`, `python3`), not the program the script starts.

## Control from scripts

71. **A new option of `parse_args` needs a row in `optable.rs`.** Help, completions and the man page come from there, and the test `the_table_and_the_parser_agree` fails without it.
72. **Text for one pane goes to all panes while `panes.broadcast()` is on; and a letter alone can act in a program.** Text from outside goes only to a shell that stands at an empty prompt (`ctlglue::ready`).

## The relay, and tests that lie

73. **VTE answers no question of a program (DSR, DECRQM, DA) while its input is off.** A locked pane and every scripted window call `set_input_enabled(false)`, so the program waits for an answer that never comes. To know when VTE worked through some bytes, send a termprop of our own after them and wait for `termprop-changed`.
74. **A decoder is no encoder.** Tests that called `base64(..)` to make their payload tested an empty one. A test helper has the direction in its name (`encode`).
75. **A thread test on a pty:** `File::write_all` on a descriptor that does not block fails with `WouldBlock`, the writer thread dies and the reader waits for ever. Use helpers with `poll` and an end time.
76. **`set_pty` on a VTE terminal that has a pty throws away the bytes that were fed and not worked through yet.** Feed after the last `set_pty`.
77. **VTE 0.84 gives whole lines for a block selection while its bidi option is off.** Turn it on only while you read the selected text.

## New, not numbered yet

- **`try_recv()` takes the message out of the channel.** `if rx.try_recv().is_err()` as a question "does more wait?" throws a block away. Keep the answer in a variable and use it next. And `usize::MAX as i64` is -1.

- **A lock that must end with the process is a record lock (`fcntl F_SETLK`), not `flock`.** The window forks the anchor, and an `flock` lives on in that child after `kill -9`. But a process loses its record lock when it closes ANY descriptor of the same file: never open a file again whose lock is yours (`quick.rs`, `MINE`). `F_GETLK` also gives the pid of the holder.
- **glib 0.22 has no safe function that watches a file descriptor** (`unix_fd_add_local` does not exist). Use `timers::on_readable` (timers.rs), which calls `g_unix_fd_add` of libglib by hand, like `g_unix_signal_add` in `main.rs`; `windowglue.rs` uses it. So a question of another window is answered in a few ms and not at the next round of a timer.
- **The desktop portal gives global keys only to a program that it knows.** Call `org.freedesktop.host.portal.Registry.Register` first, on a D-Bus connection of your own (on the shared one other portal calls came earlier), wait for its answer, and the menu entry `net.hd.Vaanam.desktop` must be installed. Else: "An app id is required".
- **A program that a window starts and that must live longer needs its own session** (`setsid` in `pre_exec`), or it ends with the group of its parent.
- **Renaming a file from "work" to "Work" by "save the new one, delete the old one" deletes the only file on a disk that does not know upper and lower case (macOS).** Rename first, then write.

- **A test with a temp HOME has an empty shader cache of the driver, so it measures the first start after an update (1050 ms), not the daily one (320 ms).** Measure both: `XDG_CACHE_HOME` in a folder that stays.
- **`glCompileShader` and `glLinkProgram` hold the main thread with Mesa also when `GL_KHR_parallel_shader_compile` is there.** Compile after the second picture, not in `realize`: nothing is on the screen before.
- **A `DrawingArea` over the whole pane with a click handler takes every click and costs 10 percent of the output speed: its cairo picture is as large as the pane.** Test a new overlay with a real click in the middle of the text and look at its width.
- **A timer that only matters while a person looks goes through `timers::paced` with a pace for front, back and hidden; 0 means it stands still.** A socket or a pipe is watched with `timers::on_readable`, never asked in a loop.
- **`gio::FileMonitor` can be dead without an error.** `filewatch::watch` looks at the file itself every 2 seconds; use it beside every monitor.
- **glib delivers a signal from the main loop: during the start nobody listens.** `anchor::hold_signals` and `anchor::end_early` cover that time. Never set SIG_IGN there: programs that we start inherit an ignored or blocked signal.
- **A test that returns early when `MainContext::acquire` fails is green without having run.** Wait for the context (`own` in timers.rs).
- **A model job reads the files when it starts: a trial change made by hand in the same tree at that moment gets into its picture of the code, and it leaves the repair out.** Make trials in another worktree.

- Two lists in the settings window (skies, schemes) and a page with a form: the first answer had a Save button that did nothing (`let _ = &draft;`) and said nothing about it. Ask for the step from form to event as a pure function with a test (`save_step`), then an empty button cannot pass.
- `widget.is_ancestor(x)` is false when the widget IS x. A ScrolledWindow or a card that takes the focus itself needs `w == x || w.is_ancestor(x)`.
- `GtkBox::grab_focus` gives the focus to its first button, so the next Enter presses a button nobody chose. Give the focus to the part that the arrow keys move.
- `gtk4::Settings::default()` panics before GTK runs: `main()` is too early, the activate handler is right.
- GTK takes the accessible role of a widget only before it is shown. A list row that is made once gets its role in `new`, its name when it gets its text.
- A setting that the program writes itself (`gtk-enable-animations`) hides what the desktop says: give it back with `reset_property` before you read it.
- An example text in a task ("Work saved") comes back as a constant. Write the rule with a placeholder: "NAME saved".
- The names that a screen reader gets are in the tree of AT-SPI: `tools/a11y.py --tree CARD` shows them. A test that asks the tree sees what a scripted step does not: a part that takes the focus but has no name.
- A popup of a DropDown is a surface of its own: when it closes, `is-active` of the window changes, and code that focuses the terminal "when the window becomes active" takes the focus away from an open card. Ask for every card that can be open.

- **`file://HOST/path` is not a local path.** Only the kernel (`/proc/PID/cwd`) names a local folder; a text from the terminal counts only when it came after the last event of the local shell, and never while ssh runs in front.
- **`foreground pid == pid of the pane` does not mean that a shell waits:** a tab started with `ssh prod1` is ssh itself. Look at the arguments of that process.
- **A one-line hook for bash, zsh and fish: no single quote inside, and the OSC ends with ESC and `\134` (VTE ignores an OSC 666 that ends with BEL).** fish reads `\\` inside single quotes as one `\`; bash does not.

- **VTE reads its pty in the main thread, 4 KB at a time, for as long as bytes come, and only then works on them.** A relay with a second pty for the output cost 18 to 24 %, with a second writer thread still 7 to 11 %. Giving the bytes to `Terminal::feed` from a queue is faster than no relay at all, but only with a large queue (4 MB): VTE works on fed bytes once for each frame. With 512 KB it was 40 % slower.
- **Count what VTE has not worked on yet, and stop feeding at a limit.** A covered window gets no frames and works on nothing: a timer that "gives up waiting" fills the memory. Proof is `contents-changed` or a marker termprop of our own (one property for each purpose: of two values in one piece VTE reports only the last).
- **A termprop that gets the same value again gives no `termprop-changed`.** Number the markers, and take different number ranges for different purposes.
- **To move a terminal without a loss: stop, wait, then copy.** Stop the reader at a clean place (no half letter, no half sequence: `seqcut::cut`), send a marker, wait until VTE reports it, and only then read the text and take the pty away. What was read and not shown goes along as bytes (`carry.rs`). Never call `set_pty` inside the signal that reports the marker.
- **`O_NONBLOCK` belongs to the open file, not to the descriptor:** `dup` shares it. For one blocking and one non-blocking side open the slave twice by its path.
- **Half a UTF-8 letter at the end of a piece is held back by the scanner.** Else a marker behind it makes a U+FFFD.
- **Two windows that pull a tab from each other at the same moment wait 4 seconds for each other.** A test that moves a tab waits until it is gone before the next move.
- **VTE tells a new pty its size a few ms after the program started.** The program gets SIGWINCH while it starts, and `less` then throws away the first key. A program that waits for one key starts 0.1 s later (`outglue::after_size`).
- **A check that reads the last state line right after an action reads the old line.** With `vaanam --quick` two calls came less than 120 ms apart, the window ignored one as a bounce, and the check saw the old "hidden" and went on. Pause before the action, or wait for a counter to change.
- **A process that ends with `_exit(0)` on purpose (the restart) must first stop the relay (`term.settle`) and write the session logs (`logglue::bye`):** bytes that the relay had read were lost.
- A setter that nobody calls is a feature that nobody sees: the Undo row of the Profiles page was drawn, tested as a script step and written in the guide, but `set_back` was never called. Check a new part through the button that a person presses (`settings:focus:NAME`, `settings:press`), not only through the function behind it.
- A page that is built again after each change throws the widget with the keyboard away. Give the buttons a widget name and give the keyboard back to the same name afterwards.
- When the widget with the keyboard is removed, GTK gives the keyboard to the first part of the page at once: "is the keyboard inside?" is then true and says nothing. Remember the place BEFORE the page is built again, and only the first time when one change builds it several times.
- A new button next to an old one: the edit took the click handler of the old button for the new one, and the old button did nothing. The build was green, and the script steps called the function behind the button. Press EVERY button of a changed row in a window check.

- **VTE writes no pixel sizes into its pty: `ws_xpixel` and `ws_ypixel` are 0.** The answers to CSI 14 t and 18 t come from the widget, but CSI 16 t, mode 2048 and every program that asks with TIOCGWINSZ need `char_width()` and `char_height()` of the terminal from us (`relay::set_cell`).
- **Who switched something on? Keep the process group (`tcgetpgrp` of the pty master) with each switch.** When that group is gone, or the shell is in front again, the switch goes: this works in shells without marks too (`progkeys::Modes::sweep`).
- **A release of a key belongs to a press that the program saw.** Remember the keys that are down (`keycodes::Down`): else the release of the Enter that started a program, or of a shortcut of the window, reaches the program. When the widget loses the focus, send the releases: GTK never tells them.
- **On GNOME with Wayland the desktop composes dead keys and runs the input method; the finished text comes into VTE as plain text, not as a key.** A program that wants every key as a code gets `é` as a letter then. Under other systems the module inside the program needs the letters: do not promise "all keys" there (`keyglue::promise`).
- **All closures that share a state through `Rc::downgrade` and nobody who holds it: the state is gone at the end of the function, without an error.** One of them must hold the `Rc`.
- **A question that a program asks and does not read is typed into the shell when the program dies.** A test program reads its answers before it ends, and throws the rest away (`TCSAFLUSH`).
- **Vaanam keeps a tab whose shell ended in less than 1.5 s.** A test that opens a tab and types `exit` waits 2 s first.
- **VTE reports a termprop only after it worked through the whole piece, so the cursor row belongs to the end of the piece, not to the mark.** Commands typed ahead came in one piece and their badges stood on wrong rows. `rowgate.rs` cuts the piece in front of the line break that ends a prompt and waits for a marker.
- **A closure that a Term keeps (`connect_shell`, `connect_exited`, `connect_activity`) or that is connected on its VTE widget must hold only weak references:** 30 tabs opened and closed left 30 terminals in memory (4.8 MB for each round of ordinary work). `live?` shows the counts; `tools/soak.py` watches them.
- **A unit test that calls `gtk4::init()` runs on a thread of libtest:** the second such test panics, and GTK objects on that thread ended the test program with SIGSEGV (proved with a core dump: `AskBar::new`, 2 of 44 runs with 2 to 6 threads). Use `tmpbox::alone`: the test runs alone in a process of its own.
- **A script step is trimmed at both ends:** `keys:TEXT` with a newline at the end never runs the command; end it with `press:Enter`.
- **A repeating glib timer whose work takes longer than its pace is always ready.** Drawing has a lower priority (120) than timers (0), so the window stands still although the work is cut into pieces. `timers::slices` starts the next slice 1 ms after the last one ended, in an idle turn, so painting, keys and other idle work get their turn.
- **`vte_terminal_select_all` copies the whole text into the primary selection in the same call:** 5 s for 1 million lines. Long texts are selected in copy mode.
- **A function that asks "is there more?" must not take anything:** `plan.next(0).is_none()` lost one row in each slice.
- **VTE works through everything that was fed before it paints again.** 4 MB of coloured text at once held the window for 300 to 600 ms. `feedpace.rs` measures each round and gives so much that a round takes 60 ms; the speed stays the same. Test with `cat` of a large file: a generator in Python is too slow to show it.

- **An overlay child gets its new size after the main child.** An empty `DrawingArea` as main child of a `gtk4::Overlay`, with the terminal as first overlay child, hears `resize` BEFORE VTE wraps its lines; one in front hears it after. `notify::columns` of VTE never comes. So count the lines before and find the row again after.
- **VTE gives "" for a cell that nobody wrote and " " for a written blank, but it fills a row with blanks up to a text further right.** A blank alone does not prove that a program wrote there.
- **VTE keeps the text colour of concealed text (`ESC[8m`) in `text_range_format(Html)`.** So a mark in the text can carry data without a box on the screen.
- An action that opens a field must be the last one that moves the keyboard: `focus_focus_terminal` after `run_action` took it away again. After an action call `focus_terminal_if_free`. The widget with the keyboard inside a `gtk4::Entry` is a `gtk4::Text`, so `w.is::<gtk4::Entry>()` is never true.
- A check of a field looks at the focus (`area?`: `card=none focus=GtkText`), not only if the field is visible. A visible field without the keyboard sends the next line to the shell.
- `tcgetattr` on the master of a pty gives the settings of the program's side: ICANON off while a command runs = it draws the screen itself (less, top). bash at its prompt is in raw mode too.
- GTK's DragSource takes the pointer only after about 100 ms. Inside a `WindowHandle` a quick drag moves the window. Put the click and the drag source into one group and claim the sequence on press.
- The private runtime folder of the loop's screen has no PipeWire. A test that needs a pointer with places or a picture starts its own `pipewire` there (no wireplumber) and links the picture with `pw-link`.
- A window check that catches work while it runs must not depend on the speed of the computer: the pause between two script steps is 600 ms, and on a quiet computer a copy of 1.5 million lines is over by then. Start such a run with `VAANAM_SCRIPT_GAP=60`.
- In a shell script each `trap ... EXIT` replaces the one before. Two branches had each added one, and after the merge one clean-up was gone. Keep ONE trap at the top that does all of it.
- After a merge read the checks of both branches for the same text on the screen: one branch changed a note, the other branch had a new check for the old note, and git saw no conflict.
- Smaller pieces for VTE keep the window alive but cost speed: with rounds of 60 ms a flood of output runs about 5 to 10 percent slower than with 4 MB at once. Measure two windows in turns, and also the old program against itself: at a load of 6 this pair alone differed by up to 7 percent.
- A ScrolledWindow gives its child a new adjustment in `set_child`; connect to `vadjustment()` only after that, or listen to `notify::vadjustment`.
- **A symbol that `libloading` finds is not proof that the function works.** `gtk_accessible_announce` calls `announce` of the accessibility backend and does not ask if there is one; of all these hooks it is the only one without a default in GtkATContext. The GTK 4 of Homebrew has no AccessKit and no AT-SPI, so it runs with GtkTestATContext: 0.10.0 jumped to address 0 on a Mac at the first note, about 2 s after the start. `crash::guard` cannot help: it holds panics, not a SIGSEGV. Ask which backend runs (`at_context().type_().name()`) and call only one that is known to work.
- **`GTK_A11Y=test` shows on Linux what GTK does on a Mac.** Run each new call of an accessibility function with `test` and `none` too (`tools/checks.d/access.sh`).
