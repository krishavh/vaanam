<div align="center">

# Vaanam

**A terminal under a living sky.** Linux and macOS.

![Vaanam](site/img/hero.png)

</div>

*Vaanam* means *sky* in Tamil. The whole window is a sky, drawn live by your graphics card, and your
shell writes on it. The sky knows what you do: a shooting star when a long command works, a warm glow
when one fails, a moon that fills up while something builds.

It is a real terminal (GTK 4 and VTE, written in Rust): your shell, your prompt, your programs. No
account, no telemetry, nothing leaves your computer.

## Install

**Linux** (GTK 4.12 or newer; Debian 13, Ubuntu 24.04, Fedora 40, Arch;
Rust 1.92 or newer from [rustup.rs](https://rustup.rs)):

```
sudo apt install build-essential libgtk-4-dev libvte-2.91-gtk4-dev   # Fedora: gcc gtk4-devel vte291-gtk4-devel
git clone https://github.com/krishavh/vaanam && cd vaanam
(cd rust/app && cargo build --release) && ./install.sh --rust
```

**macOS** (needs [Homebrew](https://brew.sh); builds on your Mac in a few minutes):

```
brew install gtk4 vte3 rust
git clone https://github.com/krishavh/vaanam && cd vaanam && ./install-mac.sh
```

Then start **Vaanam** from your applications (or type `vaanam-rs` on Linux, `vaanam` on a Mac). Press
**F1** for all keys. The newest skies and Kolam mode are not tested on a Mac yet.

## What you see

| | |
| --- | --- |
| ![Kolam mode](site/img/kolam.webp) | **Kolam mode.** Press *Kolam* at the top. Living kolams, the line drawings that people in Tamil Nadu make in front of the house at dawn, are written by light behind your text: loops around a grid of dots, six-sided grids, lotus rings, endless knots. They turn, are blown away as powder, and the next one begins. They come from construction rules, not from a list, so they do not run out. |
| ![Ursid](site/img/ursid.webp) | **Ursid**, the first sky: an evening after the Ursid meteor shower. Every few minutes a fireball comes out of the Little Bear, bursts, lights up the clouds and the palms, and the window trembles for a moment. On the nights of real meteor showers they come more often. |
| ![Sky](site/img/sky.webp) | **Sky** follows the real time of day, and at night the moon has its real phase. |
| ![Singularity](site/img/singularity.webp) | **Singularity**, a black hole that bends the starlight around it. Also: Monsoon (rain on the window), Aurora, Nebula, Horizon, Abyss, Ember, Void, Mecha. |

![Twelve of the kolams](site/img/kolams.webp)

*Twelve of them, a few minutes in Kolam mode.*

The sky steps back by itself where text is, so everything stays readable.

## What it does for you

| | |
| --- | --- |
| ![Fix-it](site/img/fixit.webp) | **Fix-it.** A command fails and the repaired one stands there in grey. **Tab** takes it. Nothing runs before you press Enter. |
| ![Star map](site/img/starmap.webp) | **Star map** (`Ctrl+Shift+L`). Every command of your day is a star, every folder a constellation. Pick one and it is back on your prompt. |
| ![One bar](site/img/bar.webp) | **One bar** (`Ctrl+Shift+P`, `Cmd+K`). One field for actions, past commands, ssh hosts, folders and skies. It calculates too. |

Also: suggestions while you type, plain English to commands ("what is using port 8080"), peek at a file
by resting the pointer on its name, splits and tabs that come back after a restart, an ssh picker, a
question before a destructive command runs, a focus mode made for ADHD, voice, and your own local AI
server if you have one. The [guide](docs/GUIDE.md) has all of it.


## Make it yours

`Ctrl+Shift+Y` changes the sky. All settings are in one small file, `~/.config/vaanam/config.json`; the
window follows the file while you edit it. For example `{"theme": "kolam"}`, `{"meteor_every": 0}` (no
big meteors), `{"meteor_shake": false}` (no trembling). At the first start Vaanam takes over font, text
size and shell from the terminal you use today. A sky is one shader file: [add your own](docs/ADDING-A-SKY.md).

## More

| | |
| --- | --- |
| [The guide](docs/GUIDE.md) | every feature, every key, every setting |
| [macOS](docs/MACOS.md) | Mac keys, what is tested there, known limits |
| [Security](SECURITY.md) | what is stored, what is never stored, how to report a problem |
| [Contributing](CONTRIBUTING.md) | build it, test it, send a change |

## Credits

Vaanam is a home project by a dad and his son (Krishav & Haarith). Most of the code was written by an
open-weight AI model that runs on two small computers at home, from written specifications, one file
or one patch per request. People and an AI assistant wrote the specifications, the tests and the
reviews, and decided what to keep.

Contact: support@genwhy.ai · License: MIT, see [LICENSE](LICENSE).
