// paalai.frag - the burnt land at noon: cracked earth, heat shimmer, a glowing padi kolam seam.
// Source: Silappatikaram 11, 64-66 (the land takes the shape called paalai).
// u_time: slow shimmer, ember drift, kites, dust devil; u_res: render size;
// u_energy: embers +25%; u_c1/c2/c3/bg: theme colors; u_cursor: soft glow near the text cursor;
// u_seed: per-start variation; u_daytime/u_moonage: unused here.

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

float segDist(vec2 p, vec2 a, vec2 b, out float t) {
    vec2 pa = p - a;
    vec2 ba = b - a;
    float h = clamp(dot(pa, ba) / max(dot(ba, ba), 1e-6), 0.0, 1.0);
    t = h;
    return length(pa - ba * h);
}

float ridgeHeight(float x) {
    return 0.10 + 0.045 * (0.5 + 0.5 * sin(x * 3.7 + 0.8) * sin(x * 1.9 + 2.1));
}

float ridgeHeight2(float x) {
    return 0.10 + 0.030 * (0.5 + 0.5 * sin(x * 5.1 + 2.4) * sin(x * 2.7 + 0.3));
}

vec3 skyColour(float y, float side) {
    vec3 sky = vec3(0.52, 0.27, 0.12);
    sky = mix(sky, vec3(0.34, 0.165, 0.085), smoothstep(0.10, 0.18, y));
    sky = mix(sky, vec3(0.185, 0.090, 0.058), smoothstep(0.18, 0.32, y));
    sky = mix(sky, vec3(0.085, 0.044, 0.036), smoothstep(0.32, 0.50, y));
    return sky * side;
}

// Voronoi mud: returns (crack, rim light). cellSize in w units.
vec2 mudLayer(vec2 w, float cellSize, float jitter, float threshBase, float threshNoise, float pw) {
    vec2 wc = w / cellSize;
    vec2 cell = floor(wc);
    vec2 f = fract(wc);
    float f1 = 1e9;
    vec2 nearest = vec2(0.0);
    vec2 nearestCell = vec2(0.0);
    for (int j = -1; j <= 1; j++) {
        for (int i = -1; i <= 1; i++) {
            vec2 g = vec2(float(i), float(j));
            vec2 o = hash22(cell + g) * jitter + (1.0 - jitter) * 0.5;
            vec2 r = g + o - f;
            float d = dot(r, r);
            if (d < f1) {
                f1 = d;
                nearest = r;
                nearestCell = cell + g;
            }
        }
    }
    vec2 A = nearest + f;
    float border = 1e9;
    vec2 bestN = vec2(1.0, 0.0);
    for (int j = -1; j <= 1; j++) {
        for (int i = -1; i <= 1; i++) {
            vec2 g = vec2(float(i), float(j));
            vec2 o = hash22(cell + g) * jitter + (1.0 - jitter) * 0.5;
            vec2 B = g + o;
            vec2 diff = B - A;
            float dl = dot(diff, diff);
            if (dl > 1e-6) {
                vec2 n = diff * inversesqrt(dl);
                float d = dot(0.5 * (A + B) - f, n);
                if (d < border) {
                    border = d;
                    bestN = n;
                }
            }
        }
    }
    float noise = vnoise(w * 9.0 + u_seed * 3.0);
    float thresh = threshBase + threshNoise * noise;
    float crack = smoothstep(thresh + pw, thresh - pw, border);
    float sunFacing = max(dot(bestN, normalize(vec2(1.0, 0.35))), 0.0);
    float rim = exp(-border * 22.0) * sunFacing;
    return vec2(crack, rim);
}

void main() {
    vec2 uv = gl_FragCoord.xy / u_res;
    float aspect = u_res.x / u_res.y;
    vec2 p = vec2((uv.x - 0.5) * aspect, uv.y - 0.5);
    p.x += 0.80 * u_side;                             // the picture moves aside for the side panel
    float t = u_time;
    float energy = clamp(u_energy, 0.0, 1.0);
    float px = 1.0 / u_res.y;

    // ---- HEAT SHIMMER ----
    float heat = smoothstep(-0.30, 0.10, p.y) * (1.0 - smoothstep(0.08, 0.34, p.y));
    p.x += heat * 0.0045 * sin(p.y * 95.0 - t * 1.9 + 2.0 * vnoise(vec2(p.x * 7.0, t * 0.35)));
    p.y += heat * 0.0020 * sin(p.y * 70.0 + p.x * 9.0 - t * 1.3);

    float side = mix(0.42, 1.0, smoothstep(-0.75, 0.45, p.x));

    // ---- SKY ----
    vec3 sky = skyColour(p.y, side);

    // Dust streaks lying flat.
    float dust = fbm(vec2(p.x * 1.3 + t * 0.008, p.y * 9.0 + u_seed));
    sky += vec3(0.30, 0.18, 0.10) * 0.05 * dust * smoothstep(0.10, 0.20, p.y);

    // Sun.
    vec2 sunPos = vec2(0.60, 0.40);
    float sd = length(p - sunPos);
    float sunDisc = smoothstep(0.030 + px, 0.030 - px, sd);
    float sunGlow = exp(-sd * 3.2) * 0.42;
    float sunRing = exp(-pow((sd - 0.16) * 12.0, 2.0)) * 0.05;
    sky += vec3(1.0, 0.93, 0.74) * sunDisc;
    sky += vec3(1.0, 0.60, 0.28) * sunGlow;
    sky += vec3(1.0, 0.72, 0.42) * sunRing;

    // Two kites circling far up.
    for (int i = 0; i < 2; i++) {
        float fi = float(i);
        float ang = t * (6.2831853 / 40.0) + fi * 2.4;
        vec2 c = vec2(0.30 + 0.10 * cos(ang), 0.36 + 0.06 * sin(ang));
        float beat = 0.5 + 0.5 * sin(t * 0.7 + fi * 2.1);
        float midY = 0.0025 + 0.003 * beat;
        float tt;
        float d1 = min(segDist(p, c, c + vec2(-0.008, midY), tt),
                       segDist(p, c + vec2(-0.008, midY), c + vec2(-0.016, 0.005), tt));
        float d2 = min(segDist(p, c, c + vec2(0.008, midY), tt),
                       segDist(p, c + vec2(0.008, midY), c + vec2(0.016, 0.005), tt));
        float bd = min(d1, d2);
        float bird = smoothstep(0.0016 + px, 0.0016 - px, bd);
        sky = mix(sky, vec3(0.045, 0.025, 0.020), bird * 0.85);
    }

    // ---- FAR HILLS ----
    float r1 = ridgeHeight(p.x);
    float r2 = ridgeHeight2(p.x);
    float hill1 = smoothstep(r1 + px, r1 - px, p.y) * smoothstep(0.09 - px, 0.09 + px, p.y);
    float hill2 = smoothstep(r2 + px, r2 - px, p.y) * smoothstep(0.09 - px, 0.09 + px, p.y);
    vec3 col = sky;
    col = mix(col, vec3(0.20, 0.10, 0.06), hill1);
    col = mix(col, vec3(0.13, 0.065, 0.045), hill2);

    // ---- GROUND ----
    float yh = 0.10;
    float H = 0.48;
    float groundMask = smoothstep(yh + px, yh - px, p.y);
    if (groundMask > 0.001) {
        float z = H / max(yh - p.y, 0.0025);
        vec2 w = vec2(p.x * z, z);
        float pw = 0.7 * (z + z * z / H) / u_res.y;
        float detail = smoothstep(0.002, 0.014, yh - p.y);

        // Earth base.
        float en = fbm(w * 2.0 + u_seed);
        vec3 earth = vec3(0.150, 0.066, 0.036) * 1.7 * (0.7 + 0.6 * en);
        // Nearer = darker.
        earth *= mix(1.0, 0.55, smoothstep(0.0, 0.10, yh - p.y));
        // Never black at the bottom.
        earth = max(earth, vec3(0.032, 0.018, 0.012));

        // Coarse cracks.
        vec2 m1 = mudLayer(w, 0.17, 0.75, 0.012, 0.010, pw);
        // Fine cracks.
        vec2 m2 = mudLayer(w, 0.06, 0.75, 0.004, 0.004, pw);
        m1 *= detail;
        m2 *= detail;
        m1 = clamp(m1, vec2(0.0), vec2(1.0));
        m2 = clamp(m2, vec2(0.0), vec2(1.0));

        vec3 crackCol = vec3(0.020, 0.010, 0.008);
        earth = mix(earth, crackCol, m1.x);
        earth += earth * 0.325 * m1.y * (1.0 - m1.x);
        earth = mix(earth, crackCol, m2.x * 0.4);

        // Tone curve on ground before kolam light.
        earth = 1.0 - exp(-earth * 1.35);
        earth = min(earth, vec3(0.45));
        col = mix(col, earth, groundMask);
    }

    // ---- MIRAGE ----
    {
        float m = smoothstep(yh - 0.032, yh - 0.020, p.y);
        m *= 1.0 - smoothstep(yh - 0.008, yh - 0.004, p.y);
        m *= 0.45 + 0.4 * vnoise(vec2(p.x * 9.0 + 0.2 * t, p.y * 160.0 - 0.6 * t));
        m *= mix(0.55, 1.0, smoothstep(-0.75, 0.10, p.x));
        vec3 mir = skyColour(yh + (yh - p.y) * 2.0, side) * 0.62 + vec3(0.03, 0.035, 0.04);
        col = mix(col, mir, clamp(m, 0.0, 1.0));
    }

    // ---- THORN TREE ----
    float baseY = ridgeHeight(0.72);
    vec2 tp = vec2(p.x - 0.72, p.y - baseY);
    if (abs(tp.x) < 0.12 && tp.y > -0.02 && tp.y < 0.20) {
        float dmin = 1e9;
        float wmin = 0.002;
        float tt;
        float d;
        // Trunk.
        d = segDist(tp, vec2(0.0, 0.0), vec2(0.004, 0.16), tt);
        if (d < dmin) { dmin = d; wmin = mix(0.0032, 0.0010, tt); }
        // 9 bare branches.
        d = segDist(tp, vec2(0.004, 0.040), vec2(-0.035, 0.075), tt);
        if (d < dmin) { dmin = d; wmin = mix(0.0018, 0.0006, tt); }
        d = segDist(tp, vec2(0.004, 0.055), vec2(0.045, 0.085), tt);
        if (d < dmin) { dmin = d; wmin = mix(0.0018, 0.0006, tt); }
        d = segDist(tp, vec2(0.004, 0.070), vec2(-0.050, 0.115), tt);
        if (d < dmin) { dmin = d; wmin = mix(0.0018, 0.0006, tt); }
        d = segDist(tp, vec2(0.004, 0.085), vec2(0.040, 0.125), tt);
        if (d < dmin) { dmin = d; wmin = mix(0.0018, 0.0006, tt); }
        d = segDist(tp, vec2(0.004, 0.100), vec2(-0.040, 0.145), tt);
        if (d < dmin) { dmin = d; wmin = mix(0.0018, 0.0006, tt); }
        d = segDist(tp, vec2(0.004, 0.115), vec2(0.030, 0.155), tt);
        if (d < dmin) { dmin = d; wmin = mix(0.0018, 0.0006, tt); }
        d = segDist(tp, vec2(0.004, 0.130), vec2(-0.025, 0.160), tt);
        if (d < dmin) { dmin = d; wmin = mix(0.0018, 0.0006, tt); }
        d = segDist(tp, vec2(0.004, 0.145), vec2(0.015, 0.160), tt);
        if (d < dmin) { dmin = d; wmin = mix(0.0018, 0.0006, tt); }
        d = segDist(tp, vec2(0.004, 0.060), vec2(0.060, 0.060), tt);
        if (d < dmin) { dmin = d; wmin = mix(0.0018, 0.0006, tt); }
        // 6 finer twigs.
        d = segDist(tp, vec2(-0.035, 0.075), vec2(-0.052, 0.090), tt);
        if (d < dmin) { dmin = d; wmin = mix(0.0010, 0.0004, tt); }
        d = segDist(tp, vec2(0.045, 0.085), vec2(0.062, 0.098), tt);
        if (d < dmin) { dmin = d; wmin = mix(0.0010, 0.0004, tt); }
        d = segDist(tp, vec2(-0.050, 0.115), vec2(-0.068, 0.128), tt);
        if (d < dmin) { dmin = d; wmin = mix(0.0010, 0.0004, tt); }
        d = segDist(tp, vec2(0.040, 0.125), vec2(0.056, 0.140), tt);
        if (d < dmin) { dmin = d; wmin = mix(0.0010, 0.0004, tt); }
        d = segDist(tp, vec2(-0.040, 0.145), vec2(-0.055, 0.160), tt);
        if (d < dmin) { dmin = d; wmin = mix(0.0010, 0.0004, tt); }
        d = segDist(tp, vec2(0.030, 0.155), vec2(0.042, 0.170), tt);
        if (d < dmin) { dmin = d; wmin = mix(0.0010, 0.0004, tt); }
        // A few thorns.
        d = segDist(tp, vec2(0.004, 0.050), vec2(0.012, 0.058), tt);
        if (d < dmin) { dmin = d; wmin = 0.0008; }
        d = segDist(tp, vec2(0.004, 0.090), vec2(-0.004, 0.098), tt);
        if (d < dmin) { dmin = d; wmin = 0.0008; }
        d = segDist(tp, vec2(0.004, 0.120), vec2(0.012, 0.128), tt);
        if (d < dmin) { dmin = d; wmin = 0.0008; }

        float tree = smoothstep(wmin + px, wmin - px, dmin);
        col = mix(col, vec3(0.030, 0.017, 0.014), tree);

        // Short noon shadow right under it.
        float sh = exp(-dot(vec2(tp.x * 1.0, tp.y * 6.0), vec2(tp.x * 1.0, tp.y * 6.0)) * 500.0);
        col *= 1.0 - 0.35 * sh;
    }

    // ---- KOLAM (PADI) ----
    if (p.y < yh) {
        float near = smoothstep(0.015, 0.060, yh - p.y);
        float z = H / max(yh - p.y, 0.0025);
        vec2 w = vec2(p.x * z, z);
        vec2 wc = vec2(0.50, 1.60);
        float s = 0.376;
        float ang = 0.10;
        float ca = cos(ang);
        float sa = sin(ang);
        vec2 h = vec2((w.x - wc.x) * ca - (w.y - wc.y) * sa,
                      (w.x - wc.x) * sa + (w.y - wc.y) * ca) / s;

        // Far half shimmer.
        h.y += 0.020 * sin(h.y * 9.0 - t * 0.8) * smoothstep(-0.2, 1.0, h.y);

        float ax = abs(h.x);
        float ay = abs(h.y);
        float da = max(ax, ay);
        float hd = (ax + ay) * 0.70710678;
        float ds = min(da, hd);

        // Star outline lines: pairs at 1.00/0.90 and 0.60/0.52.
        float d1 = abs(ds - 1.00);
        float d2 = abs(ds - 0.90);
        float d3 = abs(ds - 0.60);
        float d4 = abs(ds - 0.52);
        // Small turned square at hd = 0.26, 0.20.
        float d5 = abs(hd - 0.26);
        float d6 = abs(hd - 0.20);

        // 8 small loops outside at the star points.
        float dloop = 1e9;
        for (int k = 0; k < 8; k++) {
            float a = float(k) * 0.78539816;
            vec2 dir = vec2(cos(a), sin(a));
            vec2 c = dir * (1.4142 * 1.0 + 0.055);
            float dl = abs(length(h - c) - 0.075);
            dloop = min(dloop, dl);
        }

        // 8 inner dots.
        float ddot = 1e9;
        for (int k = 0; k < 8; k++) {
            float a = float(k) * 0.78539816 + 0.39269908;
            vec2 dir = vec2(cos(a), sin(a));
            vec2 c = dir * 0.50;
            float dd = length(h - c);
            ddot = min(ddot, dd);
        }

        float dmin = min(min(min(d1, d2), min(d3, d4)), min(min(d5, d6), dloop));
        float hw = 0.016;
        float pw = 0.7 * (z + z * z / H) / (s * u_res.y);
        float seam = smoothstep(hw + pw, hw - pw, dmin);
        float dotMask = smoothstep(0.028 + pw, 0.028 - pw, ddot);

        // Ember brightness along the line.
        float ember = 0.62 + 0.55 * fbm(h * 6.0 + vec2(0.0, t * 0.05));
        ember *= 1.0 + 0.25 * energy;

        // Crack crossing widens and heats the seam.
        float crossHeat = 0.0;
        if (p.y < yh) {
            float zz = H / max(yh - p.y, 0.0025);
            vec2 ww = vec2(p.x * zz, zz);
            float pww = 0.7 * (zz + zz * zz / H) / u_res.y;
            vec2 mm = mudLayer(ww, 0.17, 0.75, 0.012, 0.010, pww);
            crossHeat = mm.x;
        }
        float seamW = hw + 0.016 * crossHeat;
        seam = smoothstep(seamW + pw, seamW - pw, dmin);

        vec3 coreCol = vec3(1.0, 0.80, 0.46) * 0.95;
        vec3 haloCol = u_c1 * (0.38 * exp(-dmin * 26.0) + 0.14 * exp(-dmin * 7.0));
        float lineGain = seam * ember * (1.0 + 0.175 * crossHeat);
        col += coreCol * lineGain * near;
        col += haloCol * ember * (1.0 + 0.175 * crossHeat) * near;
        col += u_c1 * dotMask * 0.85 * ember * near;

        // Light the plates beside the seam.
        col += u_c1 * 0.10 * exp(-dmin * 3.0) * ember * near;
    }

    // ---- DUST DEVIL ----
    float devilX = 0.10 + 0.05 * sin(t * (6.2831853 / 60.0));
    vec2 dp = vec2(p.x - devilX, p.y - 0.10);
    if (dp.y > 0.0 && dp.y < 0.09 && abs(dp.x) < 0.04) {
        float colH = dp.y / 0.09;
        float sway = 0.012 * sin(dp.y * 80.0 + t * 2.0) * colH;
        float dx = abs(dp.x - sway);
        float devil = exp(-dx * 180.0) * (1.0 - colH) * 0.18;
        devil *= 0.6 + 0.4 * sin(dp.y * 120.0 - t * 3.0);
        col += vec3(0.45, 0.30, 0.18) * devil;
    }

    // Fine sand grains drifting left near the viewer.
    for (int i = 0; i < 10; i++) {
        float fi = float(i);
        vec2 gp = hash22(vec2(fi * 2.3 + u_seed * 7.0, fi * 1.7));
        gp.x = fract(gp.x - t * 0.004 * (0.5 + fi * 0.1));
        gp.y = -0.45 + gp.y * 0.35;
        vec2 sp = vec2((gp.x - 0.5) * aspect, gp.y);
        float gd = length(p - sp);
        float grain = exp(-gd * 220.0) * 0.12;
        col += vec3(0.55, 0.38, 0.22) * grain;
    }

    // ---- CURSOR GLOW ----
    vec2 cuv = vec2(u_cursor.x, u_cursor.y);
    float cd = length((p - vec2((cuv.x - 0.5) * aspect, cuv.y - 0.5)) * vec2(1.0, 1.4));
    col += u_c1 * exp(-cd * 5.0) * 0.05;

    // Dither.
    float dth = (hash21(gl_FragCoord.xy + u_seed) - 0.5) / 255.0;
    col += vec3(dth);

    fragColor = vec4(col, 1.0);
}
