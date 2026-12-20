# Rust lessons for `rust/app` (GTK 4 + VTE)

Each item here cost a build or a test run on 2026-12-20. Read it before you write Rust for the
window. Give this file as context to a model that writes the code
(`--ctx docs/RUST-LESSONS.md`). Add an item when a new mistake costs a run.

## The compiler said no

1. **`Cell<Option<SourceId>>` has no `get()`.** `glib::SourceId` is not `Copy`. To test "is a
   timer set": `let cur = cell.take(); let set = cur.is_some(); cell.set(cur);`, or keep a
   `Cell<bool>` next to it. (Made 2 times in one day.)
2. **Timers:** on the main thread use `glib::timeout_add_local` / `timeout_add_local_once`.
   `timeout_add_once` needs `Send` and does not compile with `Rc`. Bring `glib` in with
   `use gtk4::glib;`.
3. **A one-shot source removes itself.** Clear the stored `SourceId` inside the closure. Never
   call `remove()` on a source that already ran: GLib aborts.
4. **VTE 0.10 crate (`vte4`):** there is no `TextRange`. Text of a region:
   `term.text_range_format(vte4::Format::Text, start_row, start_col, end_row, end_col)` with
   `i64` values; it returns `(Option<GString>, usize)`. `text_selected(..)` returns
   `Option<GString>`: `.map(|s| s.to_string())`. Pointer coordinates are `f64`.
5. **`as_ptr()` on a GTK object** needs `use gtk4::glib::object::ObjectType;` (or the prelude).
6. **`child.try_wait()` needs `&mut`.** Keep the `Child` in a `RefCell` and `borrow_mut()`.
7. **A method that takes `self: &Rc<Self>` cannot be called from `&self` methods.** If old
   callers have `&self`, keep `&self` and use a flag that code with the `Rc` reads later, or a
   `Weak<Self>` stored in the struct (`Rc::new_cyclic`).
8. **Two traits with the same method name** (`is_visible` of `WidgetExt` and of another trait):
   call it as `WidgetExt::is_visible(&w)`.
9. **`format!` with a named argument that the text does not use** is an error. Remove it.
10. **Keep a field when you use it.** If `save()` reads `self.dir`, the struct needs `dir`.
    Read your own file once from top to bottom before you send it.
11. **`CssProvider::load_from_data` is old.** Use `load_from_string`.

## It compiled, and was wrong

12. **Never hold a `RefCell` borrow across a GTK or VTE call that can emit a signal**
    (`grab_focus`, `set_visible`, `feed_child`, `close`, a callback of your own). Clone what you
    need, drop the borrow, then call. A double borrow panics and ends the app.
13. **Never hard-code a key text.** Toasts and hints take it from the table:
    `keymap::pretty(&keymap::first_key(id, mac), mac)`. A hard-coded `⌘⇧Z` was wrong on the Mac.
14. **`feed_child` does nothing when input is disabled.** Scripted runs lock the keyboard
    (`set_input_enabled(false)`). Feed through `Term::feed_text` / `Term::feed_raw`, which switch
    input on for the call. `feed_child` emits `commit` on that terminal: guard against loops.
15. **Do not move a widget that holds the keyboard focus.** `GtkPaned` warns ("Error finding
    last focus widget"). Clear the window focus first (`root.set_focus(None)`), move, then focus
    the right terminal again.
16. **Every way out must save.** The window close request, the `quit` action and the script
    `quit` step are three paths. State that must survive (session) goes through one function
    that all three call.
17. **A path relative to `CARGO_MANIFEST_DIR`: count the `..`.** `rust/app/..` is `rust/`. A test
    must build the wanted path the same way, not compare a text ending.
18. **"Write a program, then run it" in tests** can fail with `Text file busy` (os error 26)
    when another test thread forks at that moment. Close and sync the file first, and retry the
    spawn on error 26 (`spawn_retry`). A fake script must `exec sleep 30`, or the kill leaves the
    sleep behind.
19. **A test must not depend on the machine.** The repo has a real helper and a real model; a
    test that expects "not found" needs a function that takes the search folders as arguments
    (`find_in(env, home, exe_dir, ...)`).
20. **macOS code must load at run time.** No `#[cfg(target_os)]`, no link to a framework. Open
    the library by path with `libloading`, check every pointer for null, check
    `class_respondsToSelector` before `objc_msgSend`, and give an off switch
    (`VAANAM_MAC_VIS=off`).
21. **GTK on macOS does not report "window hidden".** `Window::is_suspended` works on Linux
    only. On macOS ask the `NSWindow` (`occlusionState`) on a 1 s timer.
22. **A thing on screen all the time must not be a `DrawingArea`.** GSK rasterizes its cairo
    node on the CPU in every frame of the window. Render a `gdk::MemoryTexture` when the value
    changes and show it in a `Picture`.

## Cleaning up

26. **"multiple associated items are never used" does not mean the `impl` is dead.** The
    compiler lists the dead items by name under that line. Delete only the named ones. (A job
    deleted `tick`, `snapshot` and `save` of the focus engine this way: 29 errors.)
27. **Find the line by its text, not by a line number from an older copy.** A fix for "needless
    `mut` at line 762" removed a needed `mut` 1,100 lines further down.
28. **No file-level `#![allow(dead_code)]` in a file the window uses.** It hides real dead code.
    Put `#[allow(dead_code)]` on the one item, with the reason.

## How to send a patch

23. One SEARCH block = 3 to 8 lines that are in the file exactly once. A block that starts at
    `#[test]` or at `| "shortcuts"` matches many places and the whole answer is thrown away.
24. A new file plus many edits in one answer hits the token limit. New file first (whole file),
    then a second job that wires it into `main.rs`.
25. After each feature add one line to `tools/rscheck.sh` that proves it (a script step that
    prints state, and a `chk` on that line).
