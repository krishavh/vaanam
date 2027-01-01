<div align="center">

# Vaanam

**A terminal with a living kolam behind the text.** Linux and macOS.

[![Vaanam: light draws a kolam behind the text; it turns, blows away, and a new one begins](site/img/kolam-live.webp)](https://vaanam.genwhy.ai)

[See it live, and draw your own kolam: vaanam.genwhy.ai](https://vaanam.genwhy.ai)

</div>

*Vaanam* means *sky* in Tamil, and a *kolam* is the line drawing that people in Tamil Nadu make in front of
the house at dawn. In this window your graphics card draws one behind your text, all the time. Or take one of
20 other skies. The sky knows what you do: a shooting star when a long command works, a warm glow
when one fails, a moon that fills up while something builds.

It is a real terminal (GTK 4 and VTE, written in Rust): your shell, your prompt, your programs. No
account, no telemetry. Your work never leaves your computer.

## Install

**Linux, ready to run** (x86-64; Ubuntu 24.04, Debian 13, Fedora 40, Arch or newer: GTK 4.12 and VTE 0.76):

```
curl -fsSL https://raw.githubusercontent.com/krishavh/vaanam/main/get.sh | bash
```

It takes the newest [release](https://github.com/krishavh/vaanam/releases), checks its checksum and puts Vaanam into
`~/.local`, without `sudo`. On Debian and Ubuntu there is a `.deb` too: `sudo apt install ./vaanam_0.10.1_amd64.deb`.

**Linux, from source** (Rust 1.92 or newer from [rustup.rs](https://rustup.rs)):

```
sudo apt install build-essential libgtk-4-dev libvte-2.91-gtk4-dev   # Fedora: gcc gtk4-devel vte291-gtk4-devel
git clone https://github.com/krishavh/vaanam && cd vaanam
(cd rust/app && cargo build --release) && ./install.sh
```

**Omarchy**: the line above, after `omarchy pkg add gtk4 vte4`. Vaanam follows your theme, live, and
`vaanam --omarchy on` puts it on `Super+Return`. [More](docs/OMARCHY.md), and [see it in every theme](https://vaanam.genwhy.ai/omarchy).

**macOS** (needs [Homebrew](https://brew.sh); builds on your Mac in a few minutes):

```
brew install gtk4 vte3 rust
git clone https://github.com/krishavh/vaanam && cd vaanam && ./install-mac.sh
```

Then start **Vaanam** from your applications, or type `vaanam`. Press **F1** for all keys. 0.10.1
repairs a crash at the start on a Mac. Most of what is new since 0.7.0 is tested on Linux only.

**Update**: `vaanam --update`, or *Update Vaanam* in the one bar. It installs the newest release in place, while your
windows stay open. It asks GitHub only when you do this.

## What you see

| | |
| --- | --- |
| ![Kolam](site/img/kolam.webp) | **Kolam**, the default. A wheel of three parts: a heart, a braid and a ring of petals. They turn against each other and change at different times. Where two lines cross, one goes over and the other under. The designs come from construction rules, not from a list, so they do not run out. The *Kolam* button at the top switches to another sky and back. |
| ![Nine skies from Tamil poems](site/img/kolam-skies.webp) | **Nine skies from Tamil poems.** Oil lamps on every dot, honey light over blue kurinji flowers, a jasmine vine after rain, a lotus of light on still water, a crab that draws on the beach until the wave comes, rice flour before dawn. [Where they come from](docs/KOLAM.md). |
| ![Ursid](site/img/ursid.webp) | **Ursid**: an evening after the Ursid meteor shower. With `"meteor_every": 6` a fireball comes out of the Little Bear every few minutes and lights up the clouds and the palms, more often on the nights of real meteor showers. |
| ![Sky](site/img/sky.webp) | **Sky** follows the real time of day, and at night the moon has its real phase. |
| ![Singularity](site/img/singularity.webp) | **Singularity**, a black hole that bends the starlight around it. Also: Monsoon (rain on the window), Aurora, Nebula, Horizon, Abyss, Ember, Void, Mecha. |

![Twelve of the kolams](site/img/kolams.webp)

*Twelve hearts of the default sky.*

The sky steps back by itself where text is, so everything stays readable.

## What it does for you

| | |
| --- | --- |
| ![Fix-it](site/img/fixit.webp) | **Fix-it.** A command fails and the repaired one stands there in grey. **Tab** takes it. Nothing runs before you press Enter. |
| ![Star map](site/img/starmap.webp) | **Star map** (`Ctrl+Shift+L`). Every command of your day is a star, every folder a constellation. Pick one and it is back on your prompt. |
| ![One bar](site/img/bar.webp) | **One bar** (`Ctrl+Shift+P`, `Cmd+K`). One field for actions, past commands, ssh hosts, folders and skies. It calculates too. |
| ![Lens](site/img/lens.webp) | **Lens** (`Ctrl+Shift+Enter`, `Cmd+Shift+L`). The last output as a table: click a head to sort, type to filter, copy as CSV, Markdown or JSON. |
| ![Kolam of the day](site/img/kolam-day.webp) | **Kolam of the day** (`Ctrl+Alt+O`, `Cmd+Shift+O`). Each day has its own kolam, and each of your commands draws a part of its line. |

Also: suggestions while you type, a letter on every link and path to pick it, a postcard of a command and
its output, plain English to commands ("what is using port 8080"), peek at a file by resting the pointer on its name, splits and tabs that come back after a restart, an ssh picker, a
question before a destructive command runs, a focus mode made for ADHD, voice, and your own local AI
server if you have one. `vaanam --quick`: one window that comes and goes with one key. The [guide](docs/GUIDE.md) has all of it.

## A full terminal

| | |
| --- | --- |
| **Panes** | Zoom one pane with `Ctrl+Alt+Z`, move a border, make all panes the same size, swap or turn the layout, or move a pane to a tab of its own. |
| **Tabs** | Find a tab by title, folder or program with `Ctrl+Alt+G`, open the last closed tab or pane again with `Ctrl+Alt+U`, and move a tab to another window by key or by dragging. |
| **Workspaces and profiles** | Save all windows under a name and open them again later. A profile sets colours, folder, shell and text size; a rule changes the colours by host or folder. |
| **Copy mode and search** | `Ctrl+Alt+C` selects text with keys; `Ctrl+Shift+F` searches the whole scrollback and all tabs. |
| **Scrollback without a limit** | Open it in a pager with `Ctrl+Alt+S`, save it as a file, or turn on a log for each tab. |
| **Colours and keys** | 28 text colour schemes with a live preview (`Ctrl+Alt+,`), your own keys, and a tmux-style key set. |
| **Programs** | Pictures by sixel, kitty and iTerm2 codes; exact keys by the kitty keyboard protocol; notes and progress. A program can write to the clipboard and a note says so, it can never read it; `"program_clipboard": false` turns it off. On a Mac: off until you set `"relay": true`. |
| **Control from scripts** | `vaanam ctl` lists panes, reads text, opens tabs and types; it is off until you switch it on. |

## Make it yours

`Ctrl+Shift+Y` changes the sky and `Ctrl+,` opens the settings. They are all in one small file, `~/.config/vaanam/config.json`; the
window follows the file while you edit it. For example `{"theme": "kolam"}`, `{"meteor_every": 6}` (big
meteors). At the first start Vaanam takes over font, text
size and shell from the terminal you use today. A sky is one shader file: [add your own](docs/ADDING-A-SKY.md).

## More

| | |
| --- | --- |
| [The guide](docs/GUIDE.md) | every feature, every key, every setting |
| [Omarchy](docs/OMARCHY.md) | theme, default terminal, keys, what is tested there, known limits |
| [macOS](docs/MACOS.md) | Mac keys, what is tested there, known limits |
| [Security](SECURITY.md) | what is stored, what is never stored, how to report a problem |
| [Contributing](CONTRIBUTING.md) | build it, test it, send a change |

## Credits

Vaanam is a home project by a dad and his son (Krishav & Haarith). Most of the code was written by an
open-weight AI model that runs on two small computers at home, from written specifications, one file
or one patch per request. People and an AI assistant wrote the specifications, the tests and the
reviews, and decided what to keep.

Contact: support@genwhy.ai · License: MIT, see [LICENSE](LICENSE).
