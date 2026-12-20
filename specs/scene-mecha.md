# New sky scene: `mecha` (vaanam/shaders/mecha.frag)

A machine world at dusk, in the spirit of giant-robot stories. ORIGINAL work: no character, logo,
face, vehicle or emblem of any existing film, show, toy or game; no text in the picture.

Follow the conventions of the existing scenes EXACTLY (see horizon.frag and ember.frag in the context):
the same entry point and output, the same uniforms from the common header (u_time, u_res, u_energy,
u_c1, u_c2, u_c3, u_bg, u_cursor, u_seed, u_daytime). Do NOT write a #version line or the uniform
declarations: the app puts the header in front of the file. GLSL must compile as `#version 330 core`
AND as `#version 300 es` with `precision highp float` (no implicit int/float conversions, constant
loop bounds, no array constructors that ES 3.0 rejects, every float literal with a decimal point).

## Picture (back to front)
1. Sky: vertical gradient from u_bg (top, nearly black steel blue) to a smoulder of u_c1 (hot red)
   low on the horizon, with a cold band of u_c2 (electric blue) above it. Thin high haze bands that
   drift slowly. A few dim stars in the top third (hash twinkle).
2. A huge broken ring or gear-shaped moon, low on the right side, lit on one edge by u_c3 (chrome
   white-blue), partly hidden by haze. It turns very slowly.
3. Far skyline: two parallax layers of blocky towers and spires of a machine city (column heights
   from a hash, flat tops, some with antenna lines and a small red or blue beacon that blinks out of
   phase). Tiny window lights. Darker than the sky behind: silhouettes.
4. Colossi: three colossal walking-machine silhouettes standing in the haze at different depths
   (x about 0.18, 0.62, 0.86 of the width; the middle one is the largest, about 45 % of the picture
   height). Build each from signed-distance boxes: legs, hips, a wide torso with big shoulder blocks,
   arms, a small head block. Generic and angular: a silhouette, not a portrait. Each has a chest core
   (a small soft light in u_c2 that breathes with a period of about 5 s, brighter with u_energy) and a
   thin visor line on the head block in u_c1. They do not walk; they sway by a pixel or two.
5. Ground: a metal plain in perspective below the horizon line (horizon at about 0.36 of the
   height from the bottom): a hexagonal panel grid whose seams glow faintly; energy pulses in u_c2
   and u_c1 run along the seams toward the horizon. Pulse speed and brightness rise with u_energy.
   A soft mirror reflection of the sky glow near the horizon.
6. Air: a few slow sparks rising (u_c1/u_c3), stronger with u_energy; very faint horizontal scan
   lines; a gentle vignette.

## Rules that every scene obeys
- The terminal text sits on top: keep the upper two thirds of the LEFT half calm and dark
  (luminance under 0.18 there at u_energy = 0). Put the bright parts low and to the right.
- u_energy (0..1, typing activity) changes speed and brightness smoothly; with u_energy = 0 the scene
  still moves slowly. Nothing flashes.
- u_cursor: a very soft glow on the ground under the cursor's x position (as horizon.frag does it,
  if it does; else skip).
- u_seed shifts the random layout a little per start. u_daytime (0..1): night (0) is the picture as
  described; around noon (0.5) the sky gradient is one step lighter and the stars fade.
- Cost: at most about 1.5 times the cost of horizon.frag. No ray marching. Loops with constant
  bounds: at most 3 colossi, 2 tower layers, 8 sparks, 5 octaves of noise in total.
- Smooth edges with smoothstep based on the pixel size (anti-aliasing); no banding: add the small
  dither the other scenes use, if they use one.
- Start the file with a comment block: what the scene shows, the layers, and which uniforms drive what.
