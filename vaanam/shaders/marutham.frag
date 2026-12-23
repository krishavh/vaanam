// marutham.frag - the rice fields before sunrise: still water mirroring the first light,
// a lotus of light floating on the water at the right, real lotus leaves and buds in front.
// u_time: slow drift, petal opening (110 s), ripples; u_res: render size;
// u_energy: brighter glow and livelier ripples; u_c1/c2/c3/bg: theme colors;
// u_cursor: soft glow near the text cursor; u_seed: per-start variation;
// u_daytime, u_moonage: unused here (the hour is fixed before sunrise).

float hash21(vec2 p) {
    p = fract(p * vec2(123.34, 456.21));
    p += dot(p, p + 45.32);
    return fract(p.x * p.y);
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

float fbm(vec2 p) {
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

// Sky colour at a given p.y (0.08 horizon .. 0.50 top), with the dawn glow.
vec3 skyAt(float y, float x, float aspect) {
    vec3 c;
    if (y < 0.13) {
        c = mix(vec3(0.86, 0.46, 0.36), vec3(0.50, 0.32, 0.40), smoothstep(0.08, 0.13, y));
    } else if (y < 0.21) {
        c = mix(vec3(0.50, 0.32, 0.40), vec3(0.20, 0.23, 0.38), smoothstep(0.13, 0.21, y));
    } else if (y < 0.34) {
        c = mix(vec3(0.20, 0.23, 0.38), vec3(0.065, 0.100, 0.200), smoothstep(0.21, 0.34, y));
    } else {
        c = mix(vec3(0.065, 0.100, 0.200), vec3(0.020, 0.036, 0.085), smoothstep(0.34, 0.50, y));
    }
    // Dawn light strongest at x = 0.50, gaussian width 0.5.
    float g = exp(-pow((x - 0.50) / 0.50, 2.0));
    c *= mix(0.55, 1.0, g);
    // Left third 50 % darker.
    c *= mix(0.50, 1.0, smoothstep(0.0, 0.33, x));
    return c;
}

// Thin long cloud streaks with rosy lower edges.
vec3 clouds(vec3 c, float y, float x, float t) {
    for (int i = 0; i < 3; i++) {
        float fi = float(i);
        float cy = 0.18 + fi * 0.075 + 0.012 * sin(t * 0.03 + fi * 2.1);
        float cx = 0.30 + fi * 0.18 + 0.05 * sin(t * 0.02 + fi * 1.3);
        float w = 0.16 + fi * 0.05;
        float d = abs(y - cy) / 0.012 + abs(x - cx) / w;
        float m = smoothstep(1.0, 0.0, d);
        float edge = smoothstep(0.0, 0.35, (y - cy) / 0.012 + 0.5);
        c = mix(c, c * 0.55 + vec3(0.30, 0.14, 0.16) * 0.35, m * 0.55);
        c += vec3(0.28, 0.12, 0.14) * m * edge * 0.25;
    }
    return c;
}

// Fold an angle into one petal sector.
float foldA(float a, float n, float off) {
    float s = 6.2831853 / n;
    return mod(a + 0.5 * s + off, s) - 0.5 * s;
}

// Exact petal: returns x = distance to outline, y = 1.0 inside.
vec2 petal(vec2 q, float n, float r0, float r1, float W, float off) {
    float r = length(q);
    float a = foldA(atan(q.y, q.x), n, off);
    float x = r * cos(a) - 0.5 * (r0 + r1);
    float y = abs(r * sin(a));
    float L = 0.5 * (r1 - r0);
    float R = (L * L + W * W) / (2.0 * W);
    float c = length(vec2(x, y + R - W)) - R;
    float d = abs(x) > L ? length(vec2(abs(x) - L, y)) : abs(c);
    return vec2(d, (c < 0.0 && abs(x) < L) ? 1.0 : 0.0);
}

// Petal with fill info: d, inside, along (0 base .. 1 tip), vein mask.
void petalInfo(vec2 q, float n, float r0, float r1, float W, float off,
               out float d, out float inside, out float along, out float vein) {
    float r = length(q);
    float a = foldA(atan(q.y, q.x), n, off);
    float x = r * cos(a) - 0.5 * (r0 + r1);
    float ys = r * sin(a);
    float y = abs(ys);
    float L = 0.5 * (r1 - r0);
    float R = (L * L + W * W) / (2.0 * W);
    float c = length(vec2(x, y + R - W)) - R;
    d = abs(x) > L ? length(vec2(abs(x) - L, y)) : abs(c);
    inside = (c < 0.0 && abs(x) < L) ? 1.0 : 0.0;
    along = clamp((x + L) / (2.0 * L), 0.0, 1.0);
    float v = 1e9;
    for (int k = -2; k <= 2; k++) {
        v = min(v, abs(ys - float(k) * W * 0.35));
    }
    vein = smoothstep(0.004, 0.0, v) * inside;
}

// q = p - crown centre; returns coverage 0..1
float palmyra(vec2 q, float id, float px) {
    q.y *= 1.08;
    float r = length(q);
    float a = atan(q.y, q.x) / 6.2831853 + 0.5;
    float cover = 1.0 - smoothstep(0.0125 - px, 0.0125 + px, r);
    for (int k = 0; k < 2; k++) {
        float n = k == 0 ? 23.0 : 17.0;
        float s = a * n + id * 3.7 + float(k) * 0.5;
        float i = mod(floor(s), n);
        float f = abs(fract(s) - 0.5) * 2.0;
        float h = fract(sin(i * 12.9898 + id * 78.233 + float(k) * 3.1) * 43758.5453);
        float len = mix(0.022, 0.034, h) * (q.y < 0.0 ? 0.80 : 1.0);
        float w = 1.0 - smoothstep(0.0, 1.0, (r - 0.010) / (len - 0.010));
        cover = max(cover, smoothstep(0.0, 0.25, w - f * (0.35 + 0.65 * (r / len))) * step(r, len));
    }
    return clamp(cover, 0.0, 1.0);
}

// One palmyra palm: trunk, crown, skirt of dry hanging leaves.
void palm(vec2 p, vec2 base, float h, float seed, float px, float box,
          out float trunk, out float crown, out float dry) {
    vec2 q = p - base;
    float leanTop = 0.0035;
    float lean = leanTop * (q.y / max(h, 1e-4));
    float hw = mix(0.0024, 0.0017, smoothstep(0.0, h * 0.35, q.y));
    float tx = q.x - lean;
    trunk = (abs(tx) <= 0.012) ? smoothstep(hw, 0.0, abs(tx)) * step(0.0, q.y) * step(q.y, h) : 0.0;
    vec2 cq = q - vec2(leanTop, h);
    crown = (abs(cq.x) <= box && abs(cq.y) <= box) ? palmyra(cq, seed, px) : 0.0;
    // Short dead leaves hanging under the ball: 5 thin strokes down.
    float dm = 0.0;
    for (int i = 0; i < 5; i++) {
        float fi = float(i);
        float sx = (fi - 2.0) * 0.006;
        float len = mix(0.010, 0.018, hash21(vec2(fi + seed * 3.0, 7.0)));
        vec2 d = cq - vec2(sx, -0.002);
        float u = -d.y;
        if (u < 0.0 || u > len) continue;
        float w = 0.0012 * (1.0 - u / len);
        float dd = abs(d.x) - w;
        dm = max(dm, smoothstep(0.0008, 0.0, dd));
    }
    dry = dm;
}

// All palmyra palms on the far shore: 2 + 3 + 2 and one small far palm.
float palms(vec2 p, float aspect, float yh, float seed, float px, float box) {
    float m = 0.0;
    float tr, cr, dr;
    vec2 bp;
    bp = vec2((-0.05 - 0.5) * aspect, yh); palm(p, bp, 0.038, 0.7 + seed, px, box, tr, cr, dr);
    m = max(m, max(tr, max(cr, dr * 0.7)));
    bp = vec2((0.10 - 0.5) * aspect, yh); palm(p, bp, 0.055, 0.3 + seed, px, box, tr, cr, dr);
    m = max(m, max(tr, max(cr, dr * 0.7)));
    bp = vec2((0.13 - 0.5) * aspect, yh); palm(p, bp, 0.095, 1.1 + seed, px, box, tr, cr, dr);
    m = max(m, max(tr, max(cr, dr * 0.7)));
    bp = vec2((0.38 - 0.5) * aspect, yh); palm(p, bp, 0.062, 2.0 + seed, px, box, tr, cr, dr);
    m = max(m, max(tr, max(cr, dr * 0.7)));
    bp = vec2((0.41 - 0.5) * aspect, yh); palm(p, bp, 0.088, 2.7 + seed, px, box, tr, cr, dr);
    m = max(m, max(tr, max(cr, dr * 0.7)));
    bp = vec2((0.44 - 0.5) * aspect, yh); palm(p, bp, 0.058, 3.4 + seed, px, box, tr, cr, dr);
    m = max(m, max(tr, max(cr, dr * 0.7)));
    bp = vec2((0.68 - 0.5) * aspect, yh); palm(p, bp, 0.070, 4.1 + seed, px, box, tr, cr, dr);
    m = max(m, max(tr, max(cr, dr * 0.7)));
    bp = vec2((0.72 - 0.5) * aspect, yh); palm(p, bp, 0.090, 4.8 + seed, px, box, tr, cr, dr);
    m = max(m, max(tr, max(cr, dr * 0.7)));
    return m;
}

// Low bushes along the far shore with an fbm outline.
float shoreBushes(vec2 p, float aspect, float yh, float seed) {
    float x = p.x / aspect + 0.5;
    float h = 0.004 + 0.008 * fbm(vec2(x * 26.0 + seed * 3.0, 1.7));
    float top = yh + h;
    float m = smoothstep(0.0015, 0.0, p.y - top) * step(yh - 0.002, p.y);
    float on = smoothstep(0.42, 0.55, fbm(vec2(x * 9.0 + seed, 4.3)));
    return m * on;
}

// Thatched hut at x = 0.30: dark body, rounded triangle roof, warm window.
void hut(vec2 p, float aspect, float yh, out float body, out float roof, out float win) {
    vec2 q = p - vec2((0.30 - 0.5) * aspect, yh);
    float bw = 0.014;
    body = smoothstep(0.0015, 0.0, abs(q.x) - bw) * step(0.0, q.y) * step(q.y, 0.008);
    float u = clamp((q.y - 0.008) / 0.010, 0.0, 1.0);
    float hw = 0.020 * sqrt(max(1.0 - u * u, 0.0));
    float d = abs(q.x) - hw;
    d = max(d, max(0.008 - q.y, q.y - 0.018));
    roof = smoothstep(0.0015, 0.0, d);
    vec2 wq = q - vec2(0.0, 0.004);
    win = smoothstep(0.0022, 0.0, length(wq * vec2(1.0, 1.2)));
}

// Rice tuft in w coordinates: 5 curved blades from one foot.
float riceTuftCell(vec2 w, vec2 cell, float seed, float scale) {
    float cs = 0.12 * scale;
    vec2 f = fract(w / cs) - 0.5;
    float h = hash21(cell + seed);
    if (h > 0.7) return 0.0;
    vec2 jit = (hash22(cell + seed + 7.0) - 0.5) * 0.06;
    vec2 q = f * cs - jit;
    float m = 0.0;
    for (int i = 0; i < 5; i++) {
        float fi = float(i);
        float ang = (fi - 2.0) * 0.25 + (hash21(cell + fi) - 0.5) * 0.2;
        float hgt = (0.03 + 0.02 * hash21(cell + fi * 3.0)) * scale;
        float bend = (hash21(cell + fi * 5.0) - 0.5) * 2.0;
        float y = q.y;
        if (y < 0.0 || y > hgt) continue;
        float x = tan(ang) * y + bend * y * y / hgt;
        float d = abs(q.x - x);
        float ww = 0.0015 * (1.0 - y / hgt * 0.5);
        m = max(m, smoothstep(ww, 0.0, d) * smoothstep(hgt, hgt * 0.8, y));
    }
    return m;
}

float riceTuft(vec2 w, float seed, float scale) {
    float cs = 0.12 * scale;
    vec2 cell = floor(w / cs);
    float m = riceTuftCell(w, cell, seed, scale);
    vec2 f = fract(w / cs) - 0.5;
    if (f.x < 0.0) m = max(m, riceTuftCell(w, cell + vec2(-1.0, 0.0), seed, scale));
    if (f.x > 0.0) m = max(m, riceTuftCell(w, cell + vec2(1.0, 0.0), seed, scale));
    if (f.y < 0.0) m = max(m, riceTuftCell(w, cell + vec2(0.0, -1.0), seed, scale));
    if (f.y > 0.0) m = max(m, riceTuftCell(w, cell + vec2(0.0, 1.0), seed, scale));
    return m;
}

// Floating lotus leaf: ellipse in perspective with notch, rim, veins.
float lotusLeaf(vec2 p, vec2 c, vec2 rad, float ang, float notch, out float rim, out float vein) {
    vec2 q = p - c;
    float ca = cos(ang);
    float sa = sin(ang);
    q = vec2(q.x * ca - q.y * sa, q.x * sa + q.y * ca);
    float e = length(q / rad);
    float d = (e - 1.0) * min(rad.x, rad.y);
    float a = atan(q.y, q.x);
    float na = abs(mod(a + notch, 6.2831853) - 3.14159265);
    float wedge = smoothstep(0.22, 0.0, na) * smoothstep(0.15, 0.55, e);
    d += wedge * 0.06;
    rim = smoothstep(0.006, 0.0, abs(d)) * 0.5;
    float v = 1e9;
    for (int k = 0; k < 14; k++) {
        float va = float(k) * 0.44879895;
        vec2 vd = vec2(cos(va), sin(va));
        float t = dot(q, vd);
        float perp = abs(dot(q, vec2(-vd.y, vd.x)));
        v = min(v, perp + max(0.0, -t) * 0.5);
    }
    vein = smoothstep(0.003, 0.0, v) * smoothstep(0.0, 0.2, e) * smoothstep(1.0, 0.8, e);
    return d;
}

// Closed lotus bud: pointed drop on a thin stem.
float bud(vec2 p, vec2 c, float h, float w, float ang, out float edge) {
    vec2 q = p - c;
    float ca = cos(ang);
    float sa = sin(ang);
    q = vec2(q.x * ca - q.y * sa, q.x * sa + q.y * ca);
    float x = clamp(q.x, 0.0, h);
    float hw = w * pow(sin(3.14159265 * x / h), 0.7);
    float d = abs(q.y) - hw;
    d = max(d, max(-q.x, q.x - h));
    edge = smoothstep(0.004, 0.0, abs(abs(q.y) - hw * 0.55)) * step(0.0, q.x) * step(q.x, h);
    return d;
}

void main() {
    vec2 uv = gl_FragCoord.xy / u_res;
    float aspect = u_res.x / u_res.y;
    vec2 p = vec2((uv.x - 0.5) * aspect, uv.y - 0.5);
    p.x += 0.80 * u_side;                             // the picture moves aside for the side panel
    float t = u_time;
    float energy = clamp(u_energy, 0.0, 1.0);
    float px = 1.0 / u_res.y;
    float yh = 0.08;
    float H = 0.46;

    // One smooth side mask for the quieter text side.
    float side = mix(0.42, 1.0, smoothstep(-0.75, 0.45, p.x));

    // ---- SKY ----
    vec3 col;
    if (p.y > yh) {
        col = skyAt(p.y, uv.x, aspect);
        col = clouds(col, p.y, uv.x, t);
        // Morning star small at (0.20, 0.36).
        vec2 sp = vec2((0.20 - 0.5) * aspect, 0.36 - 0.5);
        float sd = length(p - sp);
        float star = exp(-sd * 180.0) * 0.9 + exp(-sd * 40.0) * 0.15;
        col += vec3(0.95, 0.92, 0.85) * star * (0.7 + 0.3 * sin(t * 0.7));
        // Far shore: thin dark line of palms and trees at p.y = 0.08.
        if (p.y > yh - 0.13 && p.y < yh + 0.13) {
            float shore = smoothstep(0.012, 0.0, abs(p.y - yh));
            col = mix(col, vec3(0.030, 0.034, 0.050), shore * 0.85);
            // Mist under the palms.
            float mist = exp(-abs(p.y - yh) * 28.0) * 0.25;
            col += vec3(0.45, 0.30, 0.32) * mist;
            // Low bushes along the shore.
            float bush = shoreBushes(p, aspect, yh, u_seed);
            col = mix(col, vec3(0.028, 0.040, 0.032), bush * 0.85);
            // Palmyra palms in groups of 2 and 3, not evenly spaced.
            float pmask = palms(p, aspect, yh, u_seed, px, 0.040);
            col = mix(col, vec3(0.030, 0.034, 0.050), pmask * 0.92);
            // Thatched hut at x = 0.30.
            float hb, hr, hw;
            hut(p, aspect, yh, hb, hr, hw);
            col = mix(col, vec3(0.040, 0.032, 0.026), max(hb, hr) * 0.92);
            col += vec3(1.0, 0.72, 0.35) * hw * 0.9;
            // Thin smoke thread above the hut.
            vec2 hq = p - vec2((0.30 - 0.5) * aspect, yh);
            float smokeX = 0.30 + 0.004 * sin(hq.y * 60.0 + t * 0.5);
            float smoke = smoothstep(0.0012, 0.0, abs(p.x - (smokeX - 0.5) * aspect)) * step(0.020, hq.y) * step(hq.y, 0.070);
            col += vec3(0.30, 0.26, 0.24) * smoke * 0.25 * (1.0 - (hq.y - 0.020) / 0.050);
            // Thin mist band under the palms.
            float band = exp(-abs(p.y - yh - 0.004) * 60.0) * 0.12;
            col += vec3(0.45, 0.30, 0.32) * band;
        }
    } else {
        // ---- WATER ----
        // Mirror the sky: y' = 0.16 - p.y + ripple.
        float z = H / max(yh - p.y, 0.001);
        vec2 w = vec2(p.x * z, z);
        float rip = 0.0;
        rip += sin(w.x * 3.1 + w.y * 1.7 + t * 0.9) * 0.5;
        rip += sin(w.x * 5.3 - w.y * 2.3 + t * 1.3) * 0.3;
        rip += sin(w.x * 8.1 + w.y * 4.1 + t * 1.7) * 0.2;
        rip *= 0.012 * (0.6 + 0.4 * energy) * smoothstep(0.0, 0.25, yh - p.y);
        float y2 = 0.16 - p.y + rip;
        vec3 wc = skyAt(clamp(y2, yh, 0.50), uv.x, aspect);
        wc = clouds(wc, clamp(y2, yh, 0.50), uv.x, t);
        // Mirror the palms, stretched 1.15 in y and broken by ripples, 55 % dark.
        if (p.y > yh - 0.13 && p.y < yh + 0.13) {
            float mirY = yh + (yh - p.y) / 1.15 + rip * 0.5;
            vec2 pm = vec2(p.x, mirY);
            float pmask = palms(pm, aspect, yh, u_seed, px, 0.050);
            wc = mix(wc, vec3(0.030, 0.034, 0.050), pmask * 0.45);
            // Mirror the hut and its window light.
            float hb, hr, hw;
            hut(pm, aspect, yh, hb, hr, hw);
            wc = mix(wc, vec3(0.040, 0.032, 0.026), max(hb, hr) * 0.45);
        }
        // Water is darker and bluer than the sky.
        col = wc * 0.62 * vec3(0.85, 0.95, 1.10);
        // Lift the dark left border and lower left corner.
        col = max(col, vec3(0.010, 0.016, 0.030));
        // Warm window light mirrored in the water.
        vec2 wm = vec2((0.30 - 0.5) * aspect, 2.0 * yh - (yh + 0.004) + rip * 0.5);
        float wd = length((p - wm) * vec2(1.0, 0.6));
        col += vec3(1.0, 0.62, 0.28) * exp(-wd * 90.0) * 0.55;
        // Lower left water: 25 % brighter.
        float ll = smoothstep(-0.10, -0.50, p.y) * smoothstep(0.10, -0.40, p.x);
        col *= 1.0 + 0.25 * ll;
        // Narrow earth banks between the fields: 3 curved lines with grass edge.
        for (int i = 0; i < 3; i++) {
            float fi = float(i);
            float by = -0.05 - fi * 0.13;
            float curve = by + 0.02 * sin(p.x * 2.0 + fi * 1.7 + t * 0.05);
            float bw = (0.004 + 0.003 * sin(p.x * 3.0 + fi * 2.0)) * (1.0 + 0.6 * smoothstep(0.0, -0.5, p.y));
            float bank = smoothstep(bw, 0.0, abs(p.y - curve));
            col = mix(col, vec3(0.030, 0.034, 0.030), bank * 0.85);
            float grass = smoothstep(0.0015, 0.0, abs(p.y - curve - bw * 0.8));
            col = mix(col, vec3(0.08, 0.16, 0.08), grass * 0.6);
        }
        // Rice tufts in the fields, thinning toward the lotus.
        float dl = length(p - vec2(0.37, -0.20));
        float dens = smoothstep(0.15, 0.45, dl);
        float rscale = 1.0 + 0.35 * smoothstep(-0.25, -0.50, p.y);
        float rm = riceTuft(w, u_seed, rscale) * dens;
        // Text side darker but visible.
        float sideRice = mix(0.45, 1.0, smoothstep(-0.75, 0.45, p.x));
        vec3 riceCol = vec3(0.156, 0.351, 0.169) * (0.5 + 0.5 * sideRice);
        col = mix(col, riceCol, rm * 0.85);
        // Mist over the far water, drifting.
        float mist = exp(-abs(p.y - yh) * 22.0) * 0.18;
        col += vec3(0.45, 0.30, 0.32) * mist * (0.7 + 0.3 * sin(t * 0.1 + p.x * 3.0));
        // Slow long ripples.
        float lr = sin(w.x * 1.3 + w.y * 0.7 + t * 0.4) * 0.5 + sin(w.x * 2.1 - w.y * 1.1 + t * 0.6) * 0.3;
        col += vec3(0.10, 0.12, 0.16) * lr * 0.04 * smoothstep(0.0, 0.3, yh - p.y);
        // Tiny insect rings now and then (2 at a time).
        for (int i = 0; i < 2; i++) {
            float fi = float(i);
            float ph = fract(t / 13.0 + fi * 0.5);
            vec2 ic = vec2(0.25 + fi * 0.35 + 0.05 * sin(fi * 2.0 + u_seed), -0.30 - fi * 0.08);
            float ir = length(p - ic);
            float ring = exp(-pow((ir - ph * 0.06) / 0.004, 2.0)) * (1.0 - ph) * 0.25;
            col += vec3(0.30, 0.32, 0.36) * ring;
        }
        // A few stars of the sky mirrored.
        for (int i = 0; i < 4; i++) {
            float fi = float(i);
            vec2 sp2 = vec2((0.15 + fi * 0.18 - 0.5) * aspect, 0.30 + 0.04 * sin(fi * 2.0));
            vec2 mp = vec2(sp2.x, 2.0 * yh - sp2.y + rip * 0.5);
            float sd2 = length(p - mp);
            col += vec3(0.80, 0.78, 0.72) * exp(-sd2 * 120.0) * 0.35;
        }
        // Heron at x = -0.18 on the bank: white, small, still, one leg.
        vec2 hc = vec2((-0.18 - 0.5) * aspect, -0.05);
        vec2 hq = p - hc;
        float body = smoothstep(0.020, 0.0, length(hq * vec2(1.0, 1.4)));
        float neck = smoothstep(0.004, 0.0, abs(hq.x - 0.006 * sin(hq.y * 40.0))) * step(0.0, hq.y) * step(hq.y, 0.030);
        float leg = smoothstep(0.0015, 0.0, abs(hq.x)) * step(-0.020, hq.y) * step(hq.y, 0.0);
        float heron = max(body, max(neck, leg));
        col = mix(col, vec3(0.55, 0.55, 0.52), heron * 0.55);
    }

    // ---- KOLAM: lotus of light on the water at the right ----
    // Ground plane perspective for the kolam.
    float zk = H / max(yh - p.y, 0.001);
    vec2 wk = vec2(p.x * zk, zk);
    // Bob and tremble with the ripples.
    float ripX = sin(wk.x * 3.1 + wk.y * 1.7 + t * 0.9) * 0.5 + sin(wk.x * 5.3 - wk.y * 2.3 + t * 1.3) * 0.3;
    float ripY = sin(wk.x * 2.7 + wk.y * 2.1 + t * 1.1) * 0.5 + sin(wk.x * 4.9 - wk.y * 1.9 + t * 1.5) * 0.3;
    wk += vec2(ripX, ripY) * 0.008 * (0.6 + 0.4 * energy);
    vec2 wc = vec2(0.60, 1.62);
    float s = 0.46;
    float ang = 0.78539816 + t * (6.2831853 / 600.0);
    float ca = cos(ang);
    float sa = sin(ang);
    vec2 dk = wk - wc;
    vec2 g = vec2(dk.x * ca - dk.y * sa, dk.x * sa + dk.y * ca) / s;
    float r = length(g);

    // Per-ring opening: ring 3 later than ring 1, period 110 s.
    float ph = t * 6.2831853 / 110.0;
    float o1 = mix(0.72, 1.0, 0.5 + 0.5 * sin(ph));
    float o2 = mix(0.72, 1.0, 0.5 + 0.5 * sin(ph - 0.9));
    float o3 = mix(0.72, 1.0, 0.5 + 0.5 * sin(ph - 1.8));

    // Ring parameters with per-ring opening.
    float r1a = 0.14, r1b = 0.14 + (0.50 - 0.14) * o1, w1 = 0.100 * o1;
    float r2a = 0.32, r2b = 0.32 + (0.80 - 0.32) * o2, w2 = 0.140 * o2;
    float r3a = 0.66, r3b = 0.66 + (1.06 - 0.66) * o3, w3 = 0.085 * o3;

    // Exact petal outlines and fill info.
    float d1, in1, al1, vn1;
    float d2, in2, al2, vn2;
    float d3, in3, al3, vn3;
    if (r < 1.35) {
        petalInfo(g, 8.0, r1a, r1b, w1, 0.0, d1, in1, al1, vn1);
        petalInfo(g, 8.0, r2a, r2b, w2, 0.39269908, d2, in2, al2, vn2);
        petalInfo(g, 16.0, r3a, r3b, w3, 0.0, d3, in3, al3, vn3);
    } else {
        d1 = 1e9; in1 = 0.0; al1 = 0.0; vn1 = 0.0;
        d2 = 1e9; in2 = 0.0; al2 = 0.0; vn2 = 0.0;
        d3 = 1e9; in3 = 0.0; al3 = 0.0; vn3 = 0.0;
    }

    // Front rings hide those behind.
    float d = d1;
    if (in1 < 0.5) d = min(d, d2);
    if (in1 < 0.5 && in2 < 0.5) d = min(d, d3);
    d = min(d, abs(r - 0.12));

    // Fill: front-most visible ring, brighter toward its tip, veins +25 %.
    vec3 fillCol = vec3(0.0);
    float fillMask = 0.0;
    if (in1 >= 0.5) {
        fillCol = vec3(0.98, 0.60, 0.56) * 0.26 * (0.4 + 0.6 * al1) * (1.0 + 0.25 * vn1);
        fillMask = 1.0;
    } else if (in2 >= 0.5) {
        fillCol = vec3(0.92, 0.46, 0.52) * 0.18 * (0.4 + 0.6 * al2) * (1.0 + 0.25 * vn2);
        fillMask = 1.0;
    } else if (in3 >= 0.5) {
        fillCol = vec3(0.70, 0.36, 0.52) * 0.12 * (0.4 + 0.6 * al3) * (1.0 + 0.25 * vn3);
        fillMask = 1.0;
    }
    col += fillCol * fillMask;

    // Centre: circle r = 0.12 and 8 dots at r = 0.075.
    float dCentre = abs(r - 0.12);
    float dDots = 1e9;
    for (int i = 0; i < 8; i++) {
        float a = float(i) * 0.78539816;
        vec2 dp = vec2(cos(a), sin(a)) * 0.075;
        dDots = min(dDots, length(g - dp) - 0.018);
    }
    // Outside: 16 dots at r = 1.08.
    float dOut = 1e9;
    for (int i = 0; i < 16; i++) {
        float a = float(i) * 0.39269908;
        vec2 dp = vec2(cos(a), sin(a)) * 1.08;
        dOut = min(dOut, length(g - dp) - 0.018);
    }

    // Line half width 0.0075, analytic pixel size.
    float hw = 0.0075;
    float wpx = 1.0 / (s * u_res.y);
    float core = smoothstep(hw + wpx, hw - wpx, d);
    float coreC = smoothstep(hw + wpx, hw - wpx, dCentre);
    float coreD = smoothstep(hw + wpx, hw - wpx, dDots);
    float coreO = smoothstep(hw + wpx, hw - wpx, dOut);

    // Line light: warm, not burnt white, softer halo.
    vec3 lineCol = vec3(1.0, 0.90, 0.82) * 0.81;
    float halo = 0.18 * exp(-d * 30.0) + 0.06 * exp(-d * 8.0);
    float haloC = 0.18 * exp(-dCentre * 30.0) + 0.06 * exp(-dCentre * 8.0);
    float haloD = 0.18 * exp(-dDots * 30.0) + 0.06 * exp(-dDots * 8.0);
    float haloO = 0.18 * exp(-dOut * 30.0) + 0.06 * exp(-dOut * 8.0);
    float gain = 1.0 + 0.20 * energy;
    col += lineCol * core * gain;
    col += u_c1 * halo * gain;
    col += lineCol * coreC * gain;
    col += u_c1 * haloC * gain;
    col += lineCol * coreD * gain;
    col += u_c1 * haloD * gain;
    col += lineCol * coreO * gain;
    col += u_c1 * haloO * gain;

    // Mirror on the water: blurred, 40 % bright copy slightly below.
    vec2 wk2 = wk + vec2(0.0, 0.05);
    vec2 dk2 = wk2 - wc;
    vec2 g2 = vec2(dk2.x * ca - dk2.y * sa, dk2.x * sa + dk2.y * ca) / s;
    if (length(g2) < 1.35) {
        float d1m, in1m, al1m, vn1m;
        float d2m, in2m, al2m, vn2m;
        float d3m, in3m, al3m, vn3m;
        petalInfo(g2, 8.0, r1a, r1b, w1, 0.0, d1m, in1m, al1m, vn1m);
        petalInfo(g2, 8.0, r2a, r2b, w2, 0.39269908, d2m, in2m, al2m, vn2m);
        petalInfo(g2, 16.0, r3a, r3b, w3, 0.0, d3m, in3m, al3m, vn3m);
        float dm = d1m;
        if (in1m < 0.5) dm = min(dm, d2m);
        if (in1m < 0.5 && in2m < 0.5) dm = min(dm, d3m);
        dm = min(dm, abs(length(g2) - 0.12));
        col += vec3(1.0, 0.85, 0.75) * 0.35 * exp(-dm * 14.0) * gain;
    }

    // Light mirrored on the water around it.
    float rl = length(wk - wc) / s;
    float ripBreak = 0.75 + 0.25 * sin(wk.x * 4.0 + wk.y * 2.0 + t * 1.1);
    col += u_c1 * 0.09 * exp(-rl * 1.6) * ripBreak * gain;

    // 5 small rings of ripples running outwards from it slowly.
    for (int i = 0; i < 5; i++) {
        float fi = float(i);
        float rr = 1.1 + fi * 0.325 + 0.15 * fract(t / 9.0 + fi * 0.2);
        float ring = exp(-pow((rl - rr) / 0.06, 2.0)) * 0.06;
        col += u_c1 * ring * (0.6 + 0.4 * energy);
    }

    // ---- REAL LOTUS PLANTS (lower right corner) ----
    if (p.x > 0.50 && p.x < 0.86 && p.y > -0.52 && p.y < -0.30) {
        // 4 round floating leaves with notch, rim, veins, water drop on two.
        float rim0, lvn0, rim1, lvn1, rim2, lvn2, rim3, lvn3;
        float l0 = lotusLeaf(p, vec2(0.66, -0.40), vec2(0.075, 0.030), 0.3, 0.4, rim0, lvn0);
        float l1 = lotusLeaf(p, vec2(0.78, -0.36), vec2(0.070, 0.028), -0.4, 1.1, rim1, lvn1);
        float l2 = lotusLeaf(p, vec2(0.62, -0.46), vec2(0.065, 0.026), 0.8, 2.0, rim2, lvn2);
        float l3 = lotusLeaf(p, vec2(0.74, -0.47), vec2(0.072, 0.029), -0.2, 0.7, rim3, lvn3);
        float lf = min(min(l0, l1), min(l2, l3));
        float lfIn = smoothstep(0.0, 0.006, -lf);
        float lfRim = max(max(rim0, rim1), max(rim2, rim3));
        float lfVein = max(max(lvn0, lvn1), max(lvn2, lvn3));
        col = mix(col, vec3(0.030, 0.100, 0.070), lfIn * 0.92);
        col += vec3(0.14, 0.22, 0.16) * lfRim * lfIn;
        col += vec3(0.06, 0.14, 0.10) * lfVein * lfIn;
        // Water drop on two leaves.
        vec2 wd0 = vec2(0.68, -0.39);
        vec2 wd1 = vec2(0.76, -0.35);
        float wd = min(length(p - wd0), length(p - wd1));
        col += vec3(0.55, 0.60, 0.65) * smoothstep(0.006, 0.0, wd) * 0.5;
        // One leaf standing higher on a stem, seen from the side (shallow bowl).
        vec2 sc = vec2(0.70, -0.34);
        vec2 sq = p - sc;
        float bowl = smoothstep(0.004, 0.0, abs(sq.y - 0.012 * (1.0 - (sq.x / 0.05) * (sq.x / 0.05)))) * step(abs(sq.x), 0.05);
        float stem = smoothstep(0.002, 0.0, abs(sq.x)) * step(-0.06, sq.y) * step(sq.y, 0.0);
        col = mix(col, vec3(0.030, 0.100, 0.070), max(bowl, stem) * 0.9);
        col += vec3(0.14, 0.22, 0.16) * smoothstep(0.004, 0.0, abs(sq.y - 0.012 * (1.0 - (sq.x / 0.05) * (sq.x / 0.05)))) * 0.5;

        // Two buds: tall drops, rose with 3 visible petal edges, green stem with prickles.
        float e0, e1;
        float b0 = bud(p, vec2(0.66, -0.36), 0.055, 0.022, 1.35, e0);
        float b1 = bud(p, vec2(0.56, -0.40), 0.050, 0.020, 1.55, e1);
        float bd = min(b0, b1);
        float bIn = smoothstep(0.0, 0.005, -bd);
        col = mix(col, vec3(0.86, 0.40, 0.48) * 0.75, bIn * 0.92);
        col += vec3(0.30, 0.12, 0.14) * max(e0, e1) * bIn * 0.6;
        // Green stems with fine prickles.
        float st0 = smoothstep(0.002, 0.0, abs(p.x - 0.66)) * step(-0.46, p.y) * step(p.y, -0.36);
        float st1 = smoothstep(0.002, 0.0, abs(p.x - 0.56)) * step(-0.48, p.y) * step(p.y, -0.40);
        float stemM = max(st0, st1);
        col = mix(col, vec3(0.04, 0.10, 0.06), stemM * 0.85);
        float prick = smoothstep(0.001, 0.0, abs(fract(p.y * 80.0) - 0.5)) * stemM;
        col += vec3(0.10, 0.16, 0.10) * prick * 0.4;
        // Lit from the right by the dawn and by the figure.
        float lit = smoothstep(0.55, 0.85, p.x);
        col += vec3(0.20, 0.12, 0.10) * lit * (lfIn + bIn) * 0.25;
    }

    // ---- DUST MOTES ----
    for (int i = 0; i < 10; i++) {
        float fi = float(i);
        vec2 mp = hash22(vec2(fi * 3.7 + u_seed * 5.0, fi * 1.3));
        mp = mp * vec2(aspect, 1.0) - vec2(aspect * 0.5, 0.5);
        mp += vec2(sin(t * 0.05 + fi), cos(t * 0.04 + fi * 2.0)) * 0.04;
        float md = length(p - mp);
        float m = exp(-md * 70.0) * 0.16 * (0.5 + 0.5 * sin(t * 0.3 + fi * 1.7));
        col += u_c2 * m;
    }

    // Subtle wide cursor glow.
    vec2 cuv = vec2(u_cursor.x, u_cursor.y);
    float cd = length((p - vec2((cuv.x - 0.5) * aspect, cuv.y - 0.5)) * vec2(1.0, 1.4));
    col += mix(u_c1, u_c2, 0.5) * exp(-cd * 5.0) * 0.05;

    // Side mask for the quieter text side.
    col *= side;

    // Dither +-0.5/255.
    col += (hash21(gl_FragCoord.xy + u_seed) - 0.5) / 255.0;

    fragColor = vec4(col, 1.0);
}
