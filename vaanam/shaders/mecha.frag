// Mecha: a machine world at dusk.
// Layers (back to front):
//   1. Sky: u_bg at the top, hot u_c1 smoulder at the horizon (dimmed on the left),
//      a cold u_c2 band above it, drifting haze, dim stars in the top third.
//      u_daytime lifts the sky and fades the stars.
//   2. Broken gear moon low on the right, lit on one edge by u_c3, turning very slowly.
//   3. Two parallax skyline layers of blocky towers with stepped tops, thin spires,
//      antenna lines, blinking beacons, sparse window lights and a u_c3 rim on near towers.
//   4. Three colossi silhouettes (x ~ 0.18, 0.62, 0.86) built from SDF boxes and a
//      trapezoid torso, with a breathing u_c2 chest core, thin u_c1 visor, u_c3 rim light,
//      panel seams on the large one, and a pixel or two of sway. Far ones are hazier.
//   5. Hexagonal metal plain below the horizon (hz = 0.36): glowing seams, short u_c2/u_c1
//      dash pulses running to the horizon, sky reflection, soft cursor glow, horizon haze.
//   6. Rising sparks, faint scan lines, vignette.
// Uniforms: u_time (drift, pulses, sway), u_energy (speed and brightness), u_c1 hot red,
// u_c2 electric blue, u_c3 chrome white-blue, u_bg deep steel, u_cursor ground glow,
// u_seed layout shift, u_daytime night (0) to noon (0.5).

float hash21(vec2 p) {
    vec3 p3 = fract(vec3(p.xyx) * 0.1031);
    p3 += dot(p3, p3.yzx + 33.33);
    return fract((p3.x + p3.y) * p3.z);
}

vec2 hash22(vec2 p) {
    vec3 p3 = fract(vec3(p.xyx) * vec3(0.1031, 0.1030, 0.0973));
    p3 += dot(p3, p3.yzx + 33.33);
    return fract((p3.xx + p3.yz) * p3.zy);
}

float vnoise(vec2 p) {
    vec2 i = floor(p);
    vec2 f = fract(p);
    vec2 u = f * f * (3.0 - 2.0 * f);
    float a = hash21(i);
    float b = hash21(i + vec2(1.0, 0.0));
    float c = hash21(i + vec2(0.0, 1.0));
    float d = hash21(i + vec2(1.0, 1.0));
    return mix(mix(a, b, u.x), mix(c, d, u.x), u.y);
}

// 3 octaves, constant bounds.
float fbm3(vec2 p) {
    float s = 0.0;
    float a = 0.5;
    mat2 rot = mat2(0.80, 0.60, -0.60, 0.80);
    for (int i = 0; i < 3; i++) {
        s += a * vnoise(p);
        p = rot * p * 2.03 + 11.7;
        a *= 0.5;
    }
    return s;
}

float sdBox(vec2 p, vec2 b) {
    vec2 d = abs(p) - b;
    return length(max(d, 0.0)) + min(max(d.x, d.y), 0.0);
}

vec2 rot2(vec2 p, float a) {
    float c = cos(a);
    float s = sin(a);
    return vec2(c * p.x - s * p.y, s * p.x + c * p.y);
}

float sdBoxRot(vec2 p, vec2 b, float a) {
    return sdBox(rot2(p, a), b);
}

// Trapezoid: wider at the top (shoulders), narrower at the bottom (waist).
float sdTrap(vec2 p, float wb, float wt, float h) {
    float t = clamp((p.y + h) / (2.0 * h), 0.0, 1.0);
    float w = mix(wb, wt, t);
    vec2 d = vec2(abs(p.x) - w, abs(p.y) - h);
    return max(d.x, d.y);
}

// Pointy-top hex grid: vector from the nearest hex centre (circumradius 0.577).
vec2 hexCoords(vec2 p) {
    vec2 s = vec2(1.0, 1.7320508);
    vec2 h = s * 0.5;
    vec2 a = mod(p, s) - h;
    vec2 b = mod(p - h, s) - h;
    return dot(a, a) < dot(b, b) ? a : b;
}

// Signed distance to the hex boundary (negative inside).
float hexEdge(vec2 g) {
    g = abs(g);
    return max(g.x, g.x * 0.5 + g.y * 0.8660254) - 0.5;
}

struct Skyline {
    float mask;
    float ant;
    float beacon;
    float win;
    float hue;
    float rim;
};

// One parallax layer of blocky towers. p.y >= hz only.
Skyline skyline(vec2 p, float hz, float scale, float drift, float seedOff, float t) {
    Skyline r;
    r.mask = 0.0;
    r.ant = 0.0;
    r.beacon = 0.0;
    r.win = 0.0;
    r.hue = 0.0;
    r.rim = 0.0;

    float x = p.x * scale + seedOff + drift * t;
    float id = floor(x);
    float fx = fract(x);
    float aax = scale / u_res.y;
    float aay = 1.0 / u_res.y;

    float h1 = hash21(vec2(id, seedOff + 1.3));
    float h2 = hash21(vec2(id, seedOff + 5.7));
    float h3 = hash21(vec2(id, seedOff + 9.1));

    // More varied heights: many low, a few tall.
    float th = 0.025 + 0.18 * h1 * h1 * (0.45 + 0.55 * h2);
    float top = hz + th;

    float gap = 0.10 + 0.12 * h2;
    float body = smoothstep(gap - aax, gap + aax, fx)
               * smoothstep(1.0 - gap + aax, 1.0 - gap - aax, fx);
    float topMask = smoothstep(top + aay, top - aay, p.y);
    float mask = body * topMask * step(hz, p.y);

    // Stepped top on some towers.
    float stepOn = step(0.55, h3);
    float stepW = 0.35 + 0.15 * h2;
    float stepTop = top + 0.035 + 0.035 * h1;
    float stepBody = smoothstep(0.5 - stepW - aax, 0.5 - stepW + aax, fx)
                   * smoothstep(0.5 + stepW + aax, 0.5 + stepW - aax, fx);
    float stepMask = stepBody * smoothstep(stepTop + aay, stepTop - aay, p.y)
                   * smoothstep(top - aay, top + aay, p.y) * stepOn;
    mask = max(mask, stepMask);

    // Very tall thin spires on a few cells.
    float spireOn = step(0.88, h3);
    float spireH = 0.12 + 0.10 * h2;
    float spireD = max(abs(fx - 0.5) - 0.008, max(p.y - (top + spireH), top - p.y));
    float spire = smoothstep(aay, -aay, spireD) * spireOn;
    mask = max(mask, spire);

    // Antenna on tall towers.
    float tall = step(0.72, h3);
    float ah = 0.05 + 0.05 * h2;
    float ad = max(abs(fx - 0.5) - 0.012, max(p.y - (top + ah), top - p.y));
    float ant = smoothstep(aay, -aay, ad) * tall;

    // Beacon at the antenna tip, blinking out of phase.
    vec2 bp = vec2((fx - 0.5) * scale, (p.y - (top + ah)) * scale);
    float bd = length(bp);
    float blink = 0.5 + 0.5 * sin(t * 1.7 + h1 * 6.2831);
    blink = smoothstep(0.55, 1.0, blink);
    float beacon = exp(-bd * bd * 6000.0) * blink * tall;

    // Tiny window lights, sparser and dimmer.
    vec2 wg = vec2(fx * 5.0, (p.y - hz) * 70.0);
    vec2 wi = floor(wg);
    vec2 wf = fract(wg);
    float wh = hash21(wi + id * 13.7);
    float win = step(0.92, wh) * step(0.25, wf.x) * step(wf.x, 0.75)
              * step(0.3, wf.y) * step(wf.y, 0.7);
    win *= mask * smoothstep(top - 0.01, top - 0.03, p.y);

    // Rim light on the right edge of the tower.
    float rim = smoothstep(aax * 2.0, 0.0, abs(fx - (1.0 - gap))) * topMask * step(hz, p.y);

    r.mask = max(mask, ant);
    r.ant = ant;
    r.beacon = beacon;
    r.win = win;
    r.hue = step(0.5, h1);
    r.rim = rim;
    return r;
}

// One colossus. Returns (silhouette mask, chest core, visor, rim light).
vec4 colossus(vec2 p, float cx, float baseY, float h, float phase, float t, float energy) {
    vec2 q = (p - vec2(cx, baseY)) / h;
    // Sway by a pixel or two.
    q.x -= sin(t * 0.31 + phase) * 0.005;

    float aa = 1.0 / (u_res.y * h);

    float d = 1e3;
    // Feet.
    d = min(d, sdBox(q - vec2(-0.14, 0.025), vec2(0.09, 0.025)));
    d = min(d, sdBox(q - vec2( 0.14, 0.025), vec2(0.09, 0.025)));
    // Shins, wider than thighs.
    d = min(d, sdBox(q - vec2(-0.135, 0.12), vec2(0.08, 0.09)));
    d = min(d, sdBox(q - vec2( 0.135, 0.12), vec2(0.08, 0.09)));
    // Thighs, with a knee gap above the shins.
    d = min(d, sdBox(q - vec2(-0.12, 0.31), vec2(0.06, 0.09)));
    d = min(d, sdBox(q - vec2( 0.12, 0.31), vec2(0.06, 0.09)));
    // Hip block.
    d = min(d, sdBox(q - vec2(0.0, 0.44), vec2(0.19, 0.055)));
    // Torso trapezoid: wider at the shoulders, narrower at the waist.
    d = min(d, sdTrap(q - vec2(0.0, 0.62), 0.15, 0.22, 0.14));
    // Angled shoulder armour overhanging the arms.
    d = min(d, sdBoxRot(q - vec2(-0.27, 0.74), vec2(0.10, 0.055), -0.35));
    d = min(d, sdBoxRot(q - vec2( 0.27, 0.74), vec2(0.10, 0.055),  0.35));
    // Upper arms.
    d = min(d, sdBox(q - vec2(-0.31, 0.60), vec2(0.045, 0.09)));
    d = min(d, sdBox(q - vec2( 0.31, 0.60), vec2(0.045, 0.09)));
    // Thicker forearms, with a gap at the elbow.
    d = min(d, sdBox(q - vec2(-0.32, 0.37), vec2(0.065, 0.10)));
    d = min(d, sdBox(q - vec2( 0.32, 0.37), vec2(0.065, 0.10)));
    // Small head block.
    d = min(d, sdBox(q - vec2(0.0, 0.86), vec2(0.065, 0.055)));
    // Two short antenna fins.
    d = min(d, sdBoxRot(q - vec2(-0.05, 0.94), vec2(0.012, 0.04), -0.20));
    d = min(d, sdBoxRot(q - vec2( 0.05, 0.94), vec2(0.012, 0.04),  0.20));

    float mask = smoothstep(aa, -aa, d);

    // Chest core with a soft halo, breathing about 5 s, brighter with energy.
    vec2 cq = q - vec2(0.0, 0.64);
    float cd = length(cq);
    float breathe = 0.55 + 0.45 * sin(t * 1.2566 + phase * 1.7);
    float core = exp(-cd * cd / (0.035 * 0.035)) * breathe * (0.65 + 0.55 * energy);
    float halo = exp(-cd * cd / (0.11 * 0.11)) * breathe * 0.18 * (0.65 + 0.55 * energy);
    core = (core + halo) * mask;

    // Thin visor line on the head block.
    float vd = sdBox(q - vec2(0.0, 0.865), vec2(0.045, 0.006));
    float visor = smoothstep(aa, -aa, vd) * mask;

    // Thin rim light on the right side facing the moon.
    float rim = smoothstep(aa * 2.0, 0.0, abs(d)) * smoothstep(-0.05, 0.15, q.x) * mask;

    return vec4(mask, core, visor, rim);
}

void main() {
    vec2 uv = gl_FragCoord.xy / u_res;
    float aspect = u_res.x / u_res.y;
    vec2 p = vec2((uv.x - 0.5) * aspect, uv.y);
    float t = u_time;
    float hz = 0.36;
    float energy = clamp(u_energy, 0.0, 1.0);
    float day = smoothstep(0.25, 0.75, u_daytime);
    float aa = 1.0 / u_res.y;

    vec3 col = u_bg;

    if (p.y >= hz) {
        // ---- SKY ----
        float sy = (p.y - hz) / (1.0 - hz);
        float leftDim = 1.0 - 0.30 * (1.0 - smoothstep(0.35, 0.55, uv.x));
        vec3 sky = mix(u_c1 * 0.50 * leftDim, u_bg, smoothstep(0.0, 0.70, sy));

        // Cold electric band above the horizon.
        float cb = (sy - 0.16) * 7.0;
        float cold = exp(-cb * cb);
        sky += u_c2 * cold * 0.22;

        // Daytime lifts the sky one step.
        sky *= 1.0 + 0.35 * day;

        // Dim stars in the top third.
        vec2 sp = p * 90.0 + u_seed * 17.0;
        vec2 si = floor(sp);
        vec2 sf = fract(sp);
        vec2 sr = hash22(si);
        float sdist = length(sf - sr);
        float star = smoothstep(0.06, 0.0, sdist);
        float tw = 0.5 + 0.5 * sin(t * 0.8 + hash21(si + 3.1) * 6.2831);
        float sfade = smoothstep(0.55, 0.95, sy) * (1.0 - day);
        sky += vec3(0.80, 0.90, 1.0) * star * tw * sfade * 0.50;

        // Thin high haze bands drifting slowly.
        float haze = fbm3(vec2(p.x * 2.0 + t * 0.010, p.y * 6.0 + u_seed * 3.0));
        haze = smoothstep(0.45, 0.75, haze) * smoothstep(0.10, 0.50, sy);
        sky += mix(u_c2, u_c1, 0.5) * haze * 0.08;

        // ---- BROKEN GEAR MOON ----
        vec2 mp = p - vec2(0.60, 0.50);
        float mr = length(mp);
        float ma = atan(mp.y, mp.x);
        float mrot = t * 0.015;
        float teeth = 0.5 + 0.5 * sin((ma + mrot) * 20.0);
        float rOut = 0.19 + 0.018 * teeth;
        float rIn = 0.125;
        float ring = smoothstep(rOut + aa, rOut - aa, mr)
                   * smoothstep(rIn - aa, rIn + aa, mr);
        // One broken sector.
        float brk = smoothstep(0.0, 0.18, abs(sin((ma + mrot) * 0.5 + 0.4)));
        ring *= brk;

        float lit = smoothstep(-0.2, 0.7, cos(ma - 0.8));
        vec3 moonCol = u_c3 * (0.25 + 0.75 * lit) * 0.90;
        vec3 mglow = exp(-max(mr - rOut, 0.0) * 12.0) * 0.25 * u_c3;
        float mhaze = smoothstep(hz, hz + 0.25, p.y);
        moonCol *= mix(0.40, 1.0, mhaze);
        sky += mglow * mhaze;
        sky = mix(sky, moonCol, ring * mhaze);

        // ---- FAR SKYLINE ----
        Skyline far = skyline(p, hz, 14.0, 0.004, 3.7, t);
        vec3 farCol = u_bg * 0.75;
        farCol += u_c3 * 0.12 * far.win;
        farCol += mix(u_c1, u_c2, far.hue) * far.beacon;
        farCol = mix(farCol, sky, 0.35) + u_c2 * 0.04;
        sky = mix(sky, farCol, far.mask);

        // ---- NEAR SKYLINE ----
        Skyline near = skyline(p, hz, 8.0, 0.008, 9.1, t);
        vec3 nearCol = u_bg * 0.45;
        nearCol += u_c3 * 0.10 * near.win;
        nearCol += mix(u_c1, u_c2, near.hue) * near.beacon;
        nearCol += u_c3 * near.rim * 0.12;
        sky = mix(sky, nearCol, near.mask);

        // ---- COLOSSI ----
        // Left, middle (largest), right.
        vec4 c0 = colossus(p, -0.57, 0.36, 0.28, 0.0, t, energy);
        vec4 c1 = colossus(p,  0.21, 0.33, 0.45, 2.1, t, energy);
        vec4 c2 = colossus(p,  0.64, 0.35, 0.22, 4.3, t, energy);

        // Middle is darkest; the two far ones are lifted and blued by haze.
        vec3 silMid = u_bg * 0.28;
        vec3 silFar = mix(u_bg * 0.35, sky, 0.38) + u_c2 * 0.03;

        sky = mix(sky, silFar, c0.x);
        sky += u_c2 * c0.y * 0.45;
        sky += u_c1 * c0.z * 0.70;
        sky += u_c3 * c0.w * 0.12;

        sky = mix(sky, silMid, c1.x);
        sky += u_c2 * c1.y * 0.70;
        sky += u_c1 * c1.z * 0.90;
        sky += u_c3 * c1.w * 0.12;

        // Faint panel seams on the large middle colossus only.
        vec2 qm = (p - vec2(0.21, 0.33)) / 0.45;
        qm.x -= sin(t * 0.31 + 2.1) * 0.005;
        float aaM = 1.0 / (u_res.y * 0.45);
        float panel = (smoothstep(aaM * 1.5, 0.0, abs(qm.y - 0.56))
                     + smoothstep(aaM * 1.5, 0.0, abs(qm.y - 0.66))
                     + smoothstep(aaM * 1.5, 0.0, abs(qm.y - 0.74))) * c1.x;
        sky += u_c3 * panel * 0.04;

        sky = mix(sky, silFar, c2.x);
        sky += u_c2 * c2.y * 0.40;
        sky += u_c1 * c2.z * 0.65;
        sky += u_c3 * c2.w * 0.12;

        col = sky;
    } else {
        // ---- GROUND ----
        float dz = hz - p.y;
        float z = 0.22 / max(dz, 1e-3);
        vec2 gp = vec2(p.x * z * 4.0, z * 2.0 + t * 0.30);

        vec2 hg = hexCoords(gp);
        float edge = hexEdge(hg);
        float fw = fwidth(edge);
        float seam = smoothstep(fw * 1.5 + 0.02, 0.0, abs(edge));
        float glow = exp(-abs(edge) * 8.0) * 0.15;

        // Short bright dashes running along seams toward the horizon.
        float dashPhase = gp.y * 4.0 - t * (1.2 + energy * 2.5) + hg.x * 5.0;
        float dash = 0.5 + 0.5 * sin(dashPhase);
        dash = dash * dash * dash * dash;
        vec3 seamCol = mix(u_c2, u_c1, dash);

        float fade = smoothstep(0.0, 0.18, dz);
        float moire = 1.0 - smoothstep(0.35, 0.75, fw);

        vec3 ground = u_bg * 0.50;
        ground += seamCol * (seam * (0.15 + 0.85 * dash) * moire * fade * (0.90 + 0.30 * energy));
        ground += seamCol * glow * fade * 0.50;

        // Sky reflection near the horizon.
        ground += mix(u_c1, u_c2, 0.5) * exp(-dz * 12.0) * 0.25;
        ground += u_c1 * exp(-dz * 6.0) * 0.08;

        // Soft cursor glow on the ground under the cursor x.
        float cx = (u_cursor.x - 0.5) * aspect;
        float cdx = (p.x - cx) * 3.0;
        float cg = exp(-cdx * cdx) * exp(-dz * 4.0) * 0.12;
        ground += u_c2 * cg;

        col = ground;
    }

    // Soft horizon glow band to blend ground and sky.
    float hb = exp(-abs(p.y - hz) * 22.0);
    col += mix(u_c1, u_c2, 0.5) * hb * 0.12;

    // ---- AIR ----
    // Rising sparks, stronger with energy.
    float sparkGain = 0.35 + 0.65 * energy;
    for (int i = 0; i < 8; i++) {
        float fi = float(i);
        float h1 = hash21(vec2(fi, u_seed + 1.7));
        float h2 = hash21(vec2(fi, u_seed + 5.3));
        float h3 = hash21(vec2(fi, u_seed + 9.1));
        float sx = (h1 - 0.5) * aspect * 0.9 + 0.05 * sin(t * (0.3 + 0.4 * h2) + h3 * 6.28);
        float sy = fract(h2 + t * (0.015 + 0.02 * h3));
        vec2 d = p - vec2(sx, sy);
        float dd = dot(d, d);
        float sz = 0.006 + 0.006 * h3;
        float core = exp(-dd / (sz * sz));
        float halo = exp(-dd / (sz * sz * 9.0)) * 0.25;
        vec3 sc = mix(u_c1, u_c3, h3) * (core + halo);
        col += sc * sparkGain * 0.55;
    }

    // Very faint horizontal scan lines.
    float scan = 0.5 + 0.5 * sin(gl_FragCoord.y * 3.14159 * 0.5);
    col *= 1.0 - 0.025 * scan;

    // Gentle vignette.
    vec2 vp = uv - 0.5;
    float vig = 1.0 - dot(vp, vp) * 0.55;
    col *= clamp(vig, 0.0, 1.0);

    // Small dither to avoid banding.
    float dither = (hash21(gl_FragCoord.xy + u_seed * 13.0) - 0.5) / 255.0;
    col += dither;

    // Gentle filmic curve.
    col = 1.0 - exp(-col * 1.4);

    fragColor = vec4(col, 1.0);
}
