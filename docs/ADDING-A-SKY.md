# How to add a sky scene

A sky is one GLSL fragment shader plus one theme entry. The newest example is `mecha`
(spec: `specs/scene-mecha.md`, shader: `vaanam/shaders/mecha.frag`). Copy its steps.

## 1. Write a short spec

Make `specs/scene-<name>.md`. Describe the picture from back to front (sky, far layer,
middle layer, ground, air). Say which uniform drives what. Keep it original: no character,
logo or look from an existing film, show or game.

## 2. Write the shader: `vaanam/shaders/<name>.frag`

- Read `vaanam/shaders/horizon.frag` first and use the same entry point and output.
- Do **not** write a `#version` line or uniform declarations. The app puts this header in front:

  | Uniform | Meaning |
  |---|---|
  | `u_time` | seconds since start |
  | `u_res` | render size in pixels |
  | `u_energy` | 0..1, typing activity, already smoothed |
  | `u_c1`, `u_c2`, `u_c3` | the theme's three colours |
  | `u_bg` | the theme's deep background colour |
  | `u_cursor` | text cursor, 0..1, origin bottom-left |
  | `u_seed` | random number per program start |
  | `u_daytime` | local time of day, 0..1 (0 = midnight) |

- It must compile as `#version 330 core` **and** `#version 300 es`:
  every float with a decimal point, constant loop bounds, no implicit int/float mixing.
- Keep the upper two thirds of the left half dark and calm. The text is there.
- With `u_energy = 0` the scene still moves slowly. Nothing flashes.
- Cost: about the cost of `horizon.frag`. No ray marching. Few loops.
- Start the file with a comment: what it shows and which uniform drives what.

## 3. Add the theme: `vaanam/themes.py`

Add one `Theme(...)` to `THEMES` and the name to `ORDER`. Fields: `name`, `label`, `shader`
(the file name without `.frag`), `c1`, `c2`, `c3`, `bg` (floats 0..1), `fg`, `cursor`, `accent`
(hex), `palette` (16 ANSI colours, all readable on the background), `dim`, `glass`.

## 4. Other places that list the sky names

| File | What |
|---|---|
| `vaanam/intents.py` | theme names for voice and plain English |
| `rust/router/src/lib.rs` | the theme word list of the decoder (search for `"void"`) |
| `rust/app/src/themes.rs` | the Rust window's theme table and `ORDER` (and its tests) |
| `README.md` | the list of skies |
| `tools/unit.py` | checks that name the themes |

Find them all with: `grep -rn '"void"' vaanam rust/*/src tools/unit.py router/schema.py`

## 5. Check

```
/usr/bin/python3 tools/unit.py | tail -n 1                      # RESULT 0 failed
/usr/bin/python3 tools/sceneshot.py shots/<name>.png <name> 3 0.0   # picture at rest
/usr/bin/python3 tools/sceneshot.py shots/<name>-e.png <name> 3 0.8 # picture while typing
/usr/bin/python3 -m vaanam --theme <name>                        # the real app
```

Look at both pictures. Ask: can I read white text over the left half? Is anything too bright?
A shader that does not compile prints its log on stderr and the sky stays plain: read the log.

Rust window: `cd rust/app && cargo build --release && ./target/release/vaanam-rs --self-test`
must print `SHADER <name> OK`.

## 6. Speed

Run the app with the new sky and look at the HUD, or measure:
`tools/pacing.py --idle 4 --typing 5 --after 3`. If the scene is slow, remove loops and noise octaves first.

## 7. Done

Unit checks pass, both pictures look right, the app shows the sky, the docs list it, one local commit.
