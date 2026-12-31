# Vaanam on Omarchy

Vaanam runs on [Omarchy](https://omarchy.org) (Arch Linux + Hyprland) as one more terminal beside foot, Alacritty,
Ghostty and kitty. It finds the Omarchy theme by itself and follows it. Vaanam is not part of Omarchy and not made by
its team. [Try it in every theme](https://vaanam.genwhy.ai/omarchy), in the browser.

| Tokyo Night | Rose Pine |
| --- | --- |
| ![Three Vaanam windows on Hyprland, theme Tokyo Night](../site/img/omarchy-dark.webp) | ![The same windows in the light theme Rose Pine](../site/img/omarchy-light.webp) |

Written for Omarchy 4 and read against its source at v4.6.2. Omarchy 3 keeps the theme in another folder; Vaanam
reads that one too.

## Install

```
omarchy pkg add gtk4 vte4
curl -fsSL https://raw.githubusercontent.com/krishavh/vaanam/main/get.sh | bash
vaanam --omarchy on
```

1. The two libraries, from the Arch repositories.
2. Vaanam itself, into `~/.local`, without `sudo`. The script checks the checksum of the release.
3. Makes it the terminal of `Super+Return`. Leave this line out if you only want to look first: type `vaanam`.

There are also two package recipes, [`packaging/arch`](../packaging/arch): `vaanam` builds from source, `vaanam-bin`
takes the binary of the release. They are not in the AUR.

## Update

`vaanam --update`, from version 0.9.1 on (the packages of `packaging/arch` from 0.9.2 on). It stays the terminal of `Super+Return`. Open windows keep the old version until you close them.

## Remove

```
vaanam --omarchy off
curl -fsSL https://raw.githubusercontent.com/krishavh/vaanam/main/get.sh | bash -s -- --uninstall
```

`off` gives `Super+Return` back to the terminal you had. Your settings stay in `~/.config/vaanam` and your notes in
`~/.local/share/vaanam`; delete the two folders if you do not want them.

## What `--omarchy on` changes

Three files, and `off` takes exactly these changes back:

| File | Change |
| --- | --- |
| `~/.config/xdg-terminals.list` | one line at the top, `net.hd.Vaanam.desktop`. Your old terminal stays as the next choice. |
| `~/.local/state/omarchy/toggles/hypr/vaanam.lua` | a new file with a window rule: this window is a terminal. Without it `Super+C` sends `Ctrl+C`, and that stops your program. |
| `~/.config/omarchy/icons/papercraft/vaanam.svg.tpl` | a new file: the icon, drawn in the colours of the theme. |

A file with one of the last two names that is not ours is left alone. `vaanam --omarchy` shows the state.

To choose Vaanam in *Setup > Defaults > Terminal* too, add this to `~/.config/omarchy/extensions/omarchy-menu.jsonc`:

```
"setup.default.terminal.vaanam": {"icon":"\uf120","label":"Vaanam","checked":"[[ \"$(omarchy-default-terminal)\" == \"net.hd.Vaanam.desktop\" ]]","action":"vaanam --omarchy on"},
```

## The theme

The sky named **Omarchy** is the kolam in the colours of your theme. It is the default here.

- Vaanam reads `~/.local/state/omarchy/current/theme/colors.toml` and watches the folder. `omarchy theme set` replaces
  the theme, and every open window changes with it: background, text, the 16 colours, cursor, selection, panels, kolam.
  No restart, no hook, no template.
- The colours are the same ones that the templates of foot, Ghostty and kitty use. So a theme of your own works, and
  one that you installed from a repository, and an old theme that has only `color0` to `color15`.
- On a dark theme the kolam is light. On a light theme it is ink on paper, and the text stays dark on light.
- The background is the exact background of the theme. Only the lines of the kolam lie on it, and they step back
  where text is.
- Another sky: `Ctrl+Shift+Y`, or the settings (`Ctrl+,`). It then stays when the theme changes. Back: choose
  *Omarchy* there, or delete `"theme"` from `~/.config/vaanam/config.json`.

## In the tiling window manager

- No title bar, no window buttons, no round corners: Hyprland draws the border. (Also on sway, niri and river.)
- With one tab there is only text and sky. The row with tabs and buttons comes with the second tab, the side panel with
  `Ctrl+Shift+H`.
- The font is your Omarchy font in the size of your other terminal. `omarchy font set` and `omarchy display text size`
  change open windows too, the font after two seconds. Line height and padding are theirs too. The cursor is a block
  that does not blink.
- One process for each window. The app id is `net.hd.Vaanam`, or what `--app-id` says.
- `Super+W` closes a window at once, also while a program runs in it.
- A window on a workspace that you do not see draws nothing.

These are only defaults, and most of them have a setting: `theme`, `font`, `cursor_shape`, `cursor_blink`, `hud`,
`top_row` (`"always"` or `"tabs"`), `titlebar`, `confirm_close`. See the [guide](GUIDE.md#configuration).

## Command line

What scripts give to a terminal, in the spelling of foot, Alacritty, Ghostty and kitty:

```
vaanam --working-directory=DIR --app-id=ID --title=TEXT -e PROGRAM ARGS...
```

`xdg-terminal-exec`, `omarchy-launch-terminal`, `omarchy-launch-tui` and the floating windows of the menu use these.

## Keys

Omarchy takes nearly all its keys with `Super`, and Vaanam uses no `Super` key on Linux. These four meet other programs, and this is
the choice:

| Key | In Vaanam | When the program in front gets it |
| --- | --- | --- |
| `Alt+arrow` | go to another pane | while the tab has one pane |
| `Alt+1` … `Alt+9` | go to a tab | while there is one tab |
| `Ctrl+PageUp`, `Ctrl+PageDown` | go to another tab | while there is one tab |
| `Ctrl+Space` | list what can come next | while a program runs, so it is the prefix of tmux |

So tmux with the keys of Omarchy works as long as you do not split Vaanam itself.

As in the other terminals of Omarchy: `Ctrl+Insert` and `Shift+Insert` copy and paste, and a program can tell
`Shift+Return` from `Return`.

## What does not work

- **No pictures in the terminal.** VTE has no kitty graphics, and Arch builds it without sixel.
- **No clipboard from inside a program (OSC 52).** VTE does not do it. In tmux, `y` in copy mode does not reach the
  clipboard until tmux calls `wl-copy` itself:
  `bind -T copy-mode-vi y send -X copy-pipe-and-cancel wl-copy` in `~/.config/tmux/tmux.conf`. In Neovim the
  clipboard works, because it calls `wl-copy`.
- **The kitty keyboard protocol works in the Rust window, all five flags.** The Python window has only own codes for `Shift+Return` and `Alt+Shift+Return`.
- **It is heavier than foot.** On our test machine (Intel Iris Xe, busy) a window took about half a second to open
  and 83 MB of memory; foot took a tenth of a second and 8 MB. While you type the GPU draws 30 pictures a second (3 % of one
  core), after 8 seconds without a key 12 (1 %), after three minutes none. `"fps"`, `"calm_fps"` and `"still_after"`
  change that.
- **Without a GPU** (most virtual machines) the kolam is a still picture. Without OpenGL 3.3 there is only the background
  colour. The terminal works in both.
- **A new window with several tabs open:** `Super+Return` starts in the folder of the newest tab, not of the one you see.
  Omarchy asks the newest shell of the window.

## Tested, and not tested

Tested in a container with Arch Linux, Hyprland 0.57.2, GTK 4.24, VTE 0.84.3 and the scripts, key bindings and themes
of Omarchy v4.6.2, on Intel graphics: [`tools/omarchy`](../tools/omarchy) has the test. It presses real keys:
`Super+Return`, copy and paste, tmux, the floating windows, and it goes through all themes.

Not tested: a real Omarchy desktop (installed from its ISO, with its menu, dock and bar), NVIDIA and AMD graphics,
Apple Silicon, two monitors with different scales, Omarchy 3.
