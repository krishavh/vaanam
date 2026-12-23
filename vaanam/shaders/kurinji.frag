// kurinji.frag - hills at midnight, kurinji flowers on the front slope, a kolam of honey light in the air.
// Source: Kuruntokai 3 (a love larger than the earth, higher than the sky, in the hills where bees make much honey from the dark-stalked kurinji flower).
// u_time: slow drift, sway, kolam turn (12 min) and pulse (16 s); u_res: render size;
// u_energy: brighter pulse and wider halo; u_c1/c2/c3/bg: theme colors;
// u_cursor: soft glow near the text cursor; u_seed: per-start variation;
// u_daytime/u_moonage: unused here (night scene).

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

float fbm2(vec2 p) {
    float s = 0.0;
    float a = 0.5;
    mat2 rot = mat2(0.80, 0.60, -0.60, 0.80);
    for (int i = 0; i < 2; i++) {
        s += a * vnoise(p);
        p = rot * p * 2.03 + 11.7;
        a *= 0.5;
    }
    return s;
}

float ridged(vec2 p) {
    float n = fbm2(p);
    return 1.0 - abs(2.0 * n - 1.0);
}

// Axial hex distance.
float hexd(vec2 h) {
    return max(max(abs(h.x), abs(h.y)), abs(h.x + h.y));
}

// Kolam line distance in triangular lattice units. Returns (d, ha, r):
// d = distance to the line, ha = hex distance of the dot, r = distance to the dot.
vec3 kolam(vec2 g) {
    float b = g.y / 0.8660254;
    float a = g.x - 0.5 * b;
    float c = -a - b;
    float ra = floor(a + 0.5);
    float rb = floor(b + 0.5);
    float rc = floor(c + 0.5);
    float da = abs(ra - a);
    float db = abs(rb - b);
    float dc = abs(rc - c);
    if (da > db && da > dc) {
        ra = -rb - rc;
    } else if (db > dc) {
        rb = -ra - rc;
    }
    vec2 h = vec2(ra, rb);
    vec2 f = g - vec2(ra + 0.5 * rb, 0.8660254 * rb);
    float r = length(f);
    float an = atan(f.y, f.x);
    float k = floor(an / 1.04719755 + 0.5);
    float phi = an - k * 1.04719755;
    k = mod(k + 6.0, 6.0);
    vec2 dir = k < 0.5 ? vec2(1.0, 0.0) : k < 1.5 ? vec2(0.0, 1.0) : k < 2.5 ? vec2(-1.0, 1.0) : k < 3.5 ? vec2(-1.0, 0.0) : k < 4.5 ? vec2(0.0, -1.0) : vec2(1.0, -1.0);
    float ha = hexd(h);
    float hb = hexd(h + dir);
    bool closed = hb > 3.5 || (ha > 0.5 && ha < 1.5 && hb > 0.5 && hb < 1.5) || (min(ha, hb) > 1.5 && min(ha, hb) < 2.5 && max(ha, hb) > 2.5);
    float d = closed ? abs(r - 0.4330127) : abs(r * cos(0.52359878 - abs(phi)) - 0.4330127);
    if (ha > 3.5) {
        d = 10.0;
    }
    return vec3(d, ha, r);
}

// Slope top edge: a low hill line.
float slopeTop(float x) {
    return -0.105 + 0.018 * sin(x * 3.1 + 0.6) + 0.010 * sin(x * 7.3);
}

// One layer of soft blossom discs. Additive, overlapping.
vec3 blossomLayer(vec2 p, float n, float C, float e, float brightK, float t, float y0, float y1) {
    float band = (1.0 - smoothstep(y0 - 0.05, y0 + 0.05, p.y)) * smoothstep(y1 - 0.05, y1 + 0.05, p.y);
    if (band <= 0.0) {
        return vec3(0.0);
    }
    float sway = 0.12 * C * sin(t * 0.45 + p.x * 3.0 + n);
    vec2 q = vec2(p.x - sway, p.y);
    vec2 cell = floor(q / C);
    vec3 acc = vec3(0.0);
    for (int j = -1; j <= 1; j++) {
        for (int i = -1; i <= 1; i++) {
            if (n < 0.5 && abs(i) + abs(j) > 1) {
                continue;
            }
            vec2 c = cell + vec2(float(i), float(j));
            float h1 = hash21(c + 13.7 + u_seed);
            if (h1 > 0.85) {
                continue;
            }
            vec2 jit = (hash22(c + 7.3 + u_seed) - 0.5) * 0.8;
            vec2 center = (c + 0.5 + jit) * C;
            float R = C * (0.42 + 0.20 * hash21(c + 31.1 + u_seed));
            float dist = length(q - center);
            if (dist > R) {
                continue;
            }
            float v = 1.0 - smoothstep(R * (1.0 - e), R, dist);
            if (n > 1.5) {
                float rim = exp(-pow((dist - 0.85 * R) / (0.12 * R), 2.0));
                v *= 1.0 + 0.25 * rim;
            }
            float h2 = hash21(c + 53.9 + u_seed);
            vec3 col = mix(vec3(0.24, 0.22, 0.78), vec3(0.52, 0.42, 0.98), h2);
            float pale = step(hash21(c + 17.0 + u_seed), 1.0 / 12.0);
            col = mix(col, vec3(0.78, 0.74, 1.0), pale);
            float leaf = step(hash21(c + 29.0 + u_seed), 1.0 / 14.0);
            col = mix(col, vec3(0.14, 0.34, 0.24), leaf);
            float bright = (0.30 + 0.45 * h2 * h2) * brightK;
            acc += col * bright * v;
        }
    }
    return acc * band;
}

void main() {
    vec2 uv = gl_FragCoord.xy / u_res;
    float aspect = u_res.x / u_res.y;
    vec2 p = vec2((uv.x - 0.5) * aspect, uv.y - 0.5);
    p.x += 0.80 * u_side;                             // the picture moves aside for the side panel
    float t = u_time;
    float energy = clamp(u_energy, 0.0, 1.0);
    float px = 1.0 / u_res.y;

    // ---- SKY ----
    vec3 skyTop = vec3(0.006, 0.008, 0.030);
    vec3 skyLow = vec3(0.050, 0.055, 0.150);
    float skyT = smoothstep(0.05, 0.50, p.y);
    vec3 col = mix(skyLow, skyTop, skyT);

    // ---- STARS ----
    float ramp0 = smoothstep(-0.35, 0.75, p.x);
    float top0 = 0.06 + 0.13 * ridged(vec2(p.x * 1.7 + u_seed, 0.0)) * (1.0 - 0.45 * ramp0) + 0.11 * ramp0;
    float cellS = 0.060;
    vec2 sc = floor(p / cellS);
    vec2 sf = fract(p / cellS) - 0.5;
    float sh = hash21(sc + 3.7 + u_seed);
    if (sh < 0.72 && p.y > top0) {
        vec2 sj = (hash22(sc + u_seed * 7.0) - 0.5) * 0.7;
        float sdist = length(sf - sj) * cellS;
        float ssize = mix(1.0, 1.6, hash21(sc + 9.1)) * px;
        float sb = smoothstep(ssize + px, ssize - px, sdist);
        float tw = 0.65 + 0.35 * sin(t * (0.4 + sh * 0.8) + sh * 40.0);
        vec3 starCol = mix(vec3(0.75, 0.82, 1.0), vec3(1.0, 0.92, 0.78), hash21(sc + 9.1));
        float sbright = hash21(sc + 11.3 + u_seed);
        float bright = sbright * sbright * 0.9;
        col += starCol * sb * tw * bright;
    }

    // ---- RIDGES ----
    float drift = -t * 0.0054;
    vec3 ridgeCols[4];
    ridgeCols[0] = vec3(0.052, 0.056, 0.150);
    ridgeCols[1] = vec3(0.034, 0.036, 0.105);
    ridgeCols[2] = vec3(0.020, 0.022, 0.066);
    ridgeCols[3] = vec3(0.012, 0.013, 0.040);
    float tops[4];
    float heights[4];
    tops[0] = 0.06; heights[0] = 0.13;
    tops[1] = -0.02; heights[1] = 0.10;
    tops[2] = -0.11; heights[2] = 0.08;
    tops[3] = -0.20; heights[3] = 0.06;

    for (int i = 0; i < 4; i++) {
        float fi = float(i);
        float n = ridged(vec2(p.x * 1.7 + fi * 3.1 + u_seed, fi * 2.3));
        float top = tops[i] + heights[i] * n;
        if (i == 0) {
            float ramp = smoothstep(-0.35, 0.75, p.x);
            top = 0.06 + 0.13 * n * (1.0 - 0.45 * ramp) + 0.11 * ramp;
        }
        float aa = px * 2.0;
        float mask = smoothstep(top + aa, top - aa, p.y);
        col = mix(col, ridgeCols[i], mask);
        // Cold mist just below the ridge top, so the ridges stand apart.
        float mistBand = exp(-max(top - p.y, 0.0) * 10.0) * mask;
        float mistN = 0.35 + 0.65 * fbm2(vec2(p.x * 2.0 + drift, fi * 1.7 + u_seed));
        col += vec3(0.12, 0.14, 0.30) * mistBand * mistN * 0.90;
    }

    // ---- FRONT SLOPE: KURINJI BLOSSOMS ----
    float top = slopeTop(p.x);
    float slopeMask = smoothstep(top + 0.006, top - 0.006, p.y);
    if (slopeMask > 0.0) {
        vec3 slopeBase = mix(vec3(0.050, 0.050, 0.150), vec3(0.020, 0.022, 0.070), smoothstep(-0.10, -0.50, p.y));
        vec3 bl = vec3(0.0);
        bl += blossomLayer(p, 0.0, 0.0085, 0.75, 0.90, t, top, top - 0.10);
        bl += blossomLayer(p, 1.0, 0.0170, 0.55, 0.75, t, top - 0.03, -0.36);
        bl += blossomLayer(p, 2.0, 0.0340, 0.40, 0.55, t, -0.20, -0.50);
        bl += blossomLayer(p, 3.0, 0.0660, 0.35, 0.40, t, -0.32, -0.50);
        float side = mix(0.40, 1.0, smoothstep(-0.75, 0.40, p.x));
        bl *= side;
        vec2 q = (p - vec2(0.42, -0.16)) * vec2(3.2, 4.5);
        float honey = 0.65 * exp(-dot(q, q));
        bl = mix(bl, bl * vec3(2.2, 1.35, 0.70) + vec3(0.10, 0.055, 0.015), honey);
        vec3 slopeCol = slopeBase + bl;
        slopeCol = min(slopeCol, vec3(0.60));
        col = mix(col, slopeCol, slopeMask);
    }

    // ---- TONE CURVE ON SKY, RIDGES AND FLOWERS (before the kolam light) ----
    col = 1.0 - exp(-col * 1.25);

    // ---- KOLAM OF HONEY LIGHT (after the tone curve: gold stays gold) ----
    vec2 kc = vec2(0.42, 0.12 + 0.004 * sin(t * 0.3));
    vec2 kp = p - kc;
    float ang = t * (6.2831853 / 720.0);
    float ca = cos(ang);
    float sa = sin(ang);
    vec2 rp = vec2(kp.x * ca - kp.y * sa, kp.x * sa + kp.y * ca);
    float s = 0.076;
    vec2 g = rp / s;
    // Only compute the figure inside its box (with room for the halo).
    float hexC = max(abs(g.y) / 0.8660254, abs(g.x) + 0.5773503 * abs(g.y));
    float dd = max(hexC - 3.45, 0.0);
    float inBox = 1.0 - smoothstep(4.6, 5.2, hexC);
    if (inBox > 0.0) {
        vec3 kd = kolam(g);
        float kdD = kd.x;
        float kdHa = kd.y;
        float kdRl = kd.z;
        float rg = length(g);
        float w = 1.0 / (s * u_res.y);
        float hw = 0.036;
        float core = smoothstep(hw + w, hw - w, kdD);
        float midT = smoothstep(0.0, hw * 0.34, kdD);
        vec3 lineCol = mix(vec3(1.0, 0.80, 0.40) * 0.98, vec3(1.0, 0.94, 0.76), midT);
        // Faint honey tint inside the loops.
        float inside = 1.0 - smoothstep(3.35, 3.65, hexC);
        vec3 insideTint = vec3(1.0, 0.55, 0.15) * 0.05 * inside;
        // Near halo: inside the figure, then outside with u_c1, joining without a step.
        float outMask = smoothstep(3.45, 3.55, hexC);
        vec3 haloNear = vec3(1.0, 0.58, 0.16) * 0.34 * exp(-kdD * 9.0) * (1.0 - outMask);
        haloNear += u_c1 * 0.20 * exp(-dd * 3.0) * outMask;
        // Pulse running outward.
        float R = fract(t / 16.0) * 4.5;
        float pulse = 0.75 + 0.50 * exp(-pow((rg - R) / 0.8, 2.0));
        float gain = pulse * (1.0 + 0.25 * energy);
        col += lineCol * core * gain;
        col += insideTint * gain;
        col += haloNear * gain;
        // Honey drops at the dots: a real drop, disc radius 0.085, gradient from
        // (0.80,0.38,0.05) at the edge to (1.0,0.76,0.28), small white highlight upper left.
        float isDot = step(kdHa, 3.5);
        float dotR = 0.085;
        float dotCore = smoothstep(dotR + w, dotR - w, kdRl);
        float dotT = clamp(kdRl / dotR, 0.0, 1.0);
        vec3 dropCol = mix(vec3(1.0, 0.76, 0.28), vec3(0.80, 0.38, 0.05), dotT);
        float breathe = 0.75 + 0.25 * sin(t * 0.7 + hash21(vec2(kdHa, kdRl) + u_seed) * 6.2831853);
        col += dropCol * dotCore * isDot * breathe * 0.95;
        // Small white highlight at the upper left of each drop.
        float hl2 = smoothstep(0.022 + w, 0.022 - w, abs(kdRl - 0.045));
        col += vec3(1.0, 0.95, 0.80) * hl2 * isDot * 0.6;
    }
    // ---- FIREFLIES / BEES ----
    for (int i = 0; i < 14; i++) {
        float fi = float(i);
        vec2 h = hash22(vec2(fi * 3.7 + u_seed * 5.0, fi * 1.3));
        float rad = mix(0.28, 0.40, h.x);
        float spd = mix(0.15, 0.35, h.y) * (h.x > 0.5 ? 1.0 : -1.0);
        float a = t * spd + h.x * 6.2831853;
        vec2 bp = kc + vec2(cos(a) * rad, sin(a) * rad * 0.55);
        float bd = length(p - bp);
        float blink = 0.5 + 0.5 * sin(t * (0.9 + h.y * 1.2) + fi * 2.1);
        float b = exp(-bd * 90.0) * 0.9 * blink;
        col += vec3(1.0, 0.78, 0.35) * b;
    }

    // ---- BEES BETWEEN FLOWERS AND KOLAM ----
    for (int i = 0; i < 5; i++) {
        float fi = float(i);
        vec2 h = hash22(vec2(fi * 7.3 + u_seed * 3.0, fi * 2.1));
        float phase = fract(t * 0.035 + h.x);
        float bx = mix(-0.30, 0.70, h.y) + 0.14 * sin(phase * 6.2831853 + fi * 2.0);
        float by = mix(-0.26, 0.14, phase);
        vec2 bp = vec2(bx, by);
        vec2 bd = p - bp;
        // Body: ellipse 0.007 x 0.004, half as big as before.
        vec2 be = bd / vec2(0.007, 0.004);
        float body = smoothstep(1.0 + px * 200.0, 1.0 - px * 200.0, length(be));
        // Two dark stripes across the body.
        float stripe = smoothstep(0.35, 0.15, abs(be.x - 0.35)) + smoothstep(0.35, 0.15, abs(be.x + 0.35));
        body *= (1.0 - 0.55 * clamp(stripe, 0.0, 1.0));
        // Two thin light wings that blur.
        float wing = 0.0;
        wing += smoothstep(1.0 + px * 120.0, 1.0 - px * 120.0, length((bd - vec2(0.006, 0.005)) / vec2(0.006, 0.003))) * 0.30;
        wing += smoothstep(1.0 + px * 120.0, 1.0 - px * 120.0, length((bd - vec2(-0.006, 0.005)) / vec2(0.006, 0.003))) * 0.30;
        // Small warm glow.
        float glow = exp(-length(bd) * 140.0) * 0.30;
        col += vec3(1.0, 0.78, 0.35) * (body * 0.9 + wing + glow);
    }

    // ---- DEW ----
    for (int i = 0; i < 30; i++) {
        float fi = float(i);
        vec2 h = hash22(vec2(fi * 5.1 + u_seed * 2.0, fi * 2.7));
        vec2 dp = vec2((h.x - 0.5) * aspect, -0.20 - h.y * 0.28);
        float dd2 = length(p - dp);
        float glint = exp(-dd2 * 160.0) * (0.5 + 0.5 * sin(t * (0.3 + h.x * 0.5) + fi * 1.7));
        col += vec3(0.75, 0.85, 1.0) * glint * 0.35;
    }

    // ---- CURSOR GLOW ----
    vec2 cuv = vec2(u_cursor.x, u_cursor.y);
    float cd = length((p - vec2((cuv.x - 0.5) * aspect, cuv.y - 0.5)) * vec2(1.0, 1.4));
    col += u_c1 * exp(-cd * 5.0) * 0.05;

    // ---- FINISH ----
    col += (hash21(gl_FragCoord.xy + u_seed) - 0.5) / 255.0;
    fragColor = vec4(col, 1.0);
}
