// karthigai.frag - the lamp night: full moon, six stars, lamps in rows on the street.
// Source: Akananuru 141 (full moon joins the six stars, lamps in rows in the streets).
// u_time: slow flicker, sway, ignition; u_res: render size; u_energy: taller flames, wider glow;
// u_c1/c2/c3/bg: theme colors; u_cursor: soft glow near the text cursor; u_seed: per-start variation.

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

// Gate for the sikku kolam: closed when min(|m.x|,|m.y|) = 0 and max = 1.5.
float gateClosed(vec2 m) {
    float a = min(abs(m.x), abs(m.y));
    float b = max(abs(m.x), abs(m.y));
    return (a < 0.1 && abs(b - 1.5) < 0.1) ? 1.0 : 0.0;
}

// Distance to the strand in the tile centered at c, for lattice point g.
float tileDistAt(vec2 g, vec2 c) {
    vec2 f = g - c;
    vec2 fc = clamp(f, vec2(-0.5), vec2(0.5));
    float extra = length(f - fc);
    vec2 q = abs(fc);
    bool horiz = q.x > q.y;
    vec2 n = c + (horiz ? vec2(sign(fc.x), 0.0) : vec2(0.0, sign(fc.y)));
    bool insideN = abs(n.x) + abs(n.y) <= 3.5;
    bool closed;
    if (!insideN) {
        closed = true;
    } else {
        vec2 m = (c + n) * 0.5;
        closed = gateClosed(m) > 0.5;
    }
    float d;
    if (closed) {
        d = abs(length(q) - 0.35355339);
    } else {
        d = abs(q.x + q.y - 0.5) * 0.70710678;
    }
    return d + extra;
}

float kolamDist(vec2 g) {
    vec2 c = floor(g + 0.5);
    bool isDot = abs(c.x) + abs(c.y) <= 3.5;
    if (!isDot) {
        return 10.0;
    }
    return tileDistAt(g, c);
}

// Flame at screen point lp relative to the lamp origin, size k, phase id, time t.
// Returns colour contribution (premultiplied by mask) and writes halo distance.
vec3 flameAt(vec2 lp, float k, float id, float t, float energy, float lit, float flick, out float haloD) {
    float h = 0.0300 * k * (1.0 + 0.07 * sin(t * 1.9 + id * 1.3)) * (1.0 + 0.08 * energy);
    float y0 = 0.0100 * k;
    float x0 = 0.0205 * k;
    float sway = (0.0035 * sin(t * 1.3 + 2.1 * id) + 0.0020 * sin(t * 3.1 + id)) * k;
    vec2 mid = vec2(x0 + sway * 0.35, y0 + h * 0.45);
    haloD = length(lp - mid);
    vec3 outCol = vec3(0.0);
    float fy = lp.y - y0;
    if (fy > 0.0 && fy < h) {
        float ty = clamp(fy / h, 0.0, 1.0);
        float dx = lp.x - x0 - sway * ty * ty;
        float fw = 0.0052 * k * 2.05 * pow(ty, 0.42) * pow(1.0 - ty, 0.85);
        if (fw > 1e-6) {
            float body = smoothstep(1.0, 0.55, abs(dx) / fw);
            if (body > 0.0) {
                float core = smoothstep(0.55, 0.0, abs(dx) / fw);
                vec3 c = mix(vec3(1.0, 0.50, 0.13), vec3(1.0, 0.83, 0.42), smoothstep(0.0, 0.55, core));
                c = mix(c, vec3(1.0, 0.97, 0.86), smoothstep(0.55, 1.0, core));
                c = mix(c, vec3(1.0, 0.42, 0.10), smoothstep(0.55, 1.0, ty) * 0.7);
                float low = smoothstep(0.18, 0.0, ty);
                float gap = smoothstep(0.0, 0.35, abs(dx) / max(fw, 1e-6));
                vec3 blue = vec3(0.25, 0.35, 0.95) * 0.5;
                c = mix(c, blue, low * (0.35 + 0.65 * gap));
                outCol = c * body * lit * flick * 1.15;
            }
        }
    }
    return outCol;
}

// Lamp light at ground point w: sum over the 25 kolam lamps when near the kolam,
// else a cheap single falloff from the centre with the same value at the border.
float lampLight(vec2 w, vec2 wc, float s, float t) {
    float rotS = 0.70710678;
    vec2 dc = w - wc;
    float r2 = dot(dc, dc);
    if (r2 > 1.69) {
        // Border value of the full sum: 25 lamps, each ~1/(1+90*d^2), clamped.
        float border = 0.55 * 25.0 / (1.0 + 90.0 * r2);
        return clamp(border, 0.0, 1.0);
    }
    float sum = 0.0;
    for (int dsum = 3; dsum >= -3; dsum--) {
        for (int i = -3; i <= 3; i++) {
            int j = dsum - i;
            if (j < -3 || j > 3) continue;
            if (abs(i) + abs(j) > 3) continue;
            float fi = float(i);
            float fj = float(j);
            vec2 w_ij = wc + vec2((fi - fj) * rotS, (fi + fj) * rotS) * s;
            vec2 dw = w - w_ij;
            float r = length(vec2(fi, fj));
            float ign = (r / 3.0) * 14.0;
            float lit = smoothstep(ign - 1.5, ign + 1.5, t);
            float flick = 0.88 + 0.12 * (0.5 + 0.5 * sin(t * 1.1 + (fi * 7.0 + fj * 13.0) * 0.7));
            sum += lit * flick / (1.0 + 90.0 * dot(dw, dw));
        }
    }
    return clamp(sum * 0.55, 0.0, 1.0);
}

// Whole lamp (bowl, rim, oil, spout, wick, flame) at screen point lp relative to the
// lamp origin, size k, phase id, time t. Adds to col.
void lamp(vec2 lp, float k, float phase, float t, float energy, float lit, float flick, inout vec3 col) {
    // Contact shadow.
    vec2 shq = vec2(lp.x / (0.026 * k), (lp.y + 0.001 * k) / (0.008 * k));
    float sh = smoothstep(1.0, 0.6, length(shq));
    col *= (1.0 - 0.55 * sh);
    // Body: lower half ellipse under rim y = 0.0095, narrowing to foot.
    float rimY = 0.0095 * k;
    float footW = 0.009 * k;
    float bodyW = 0.0200 * k;
    float depth = 0.0125 * k;
    if (lp.y <= rimY && lp.y >= rimY - depth) {
        float yy = clamp((rimY - lp.y) / depth, 0.0, 1.0);
        float hwB = footW + (bodyW - footW) * sqrt(yy);
        float bx = lp.x / hwB;
        if (abs(bx) < 1.0) {
            float shade = mix(0.45, 1.0, smoothstep(-1.0, 1.0, bx));
            float band = exp(-pow((bx - 0.35) * 3.0, 2.0)) * 0.25;
            float warm = 1.0 + 0.6 * smoothstep(0.4, 1.0, yy);
            float n = 0.92 + 0.16 * vnoise(vec2(lp.x * 200.0, lp.y * 200.0) + phase);
            vec3 clay = vec3(0.42, 0.17, 0.085) * (shade + band) * warm * n;
            col = mix(col, clay, smoothstep(1.0, 0.92, abs(bx)));
        }
    }
    // Rim ring.
    vec2 rq = vec2(lp.x / (0.0200 * k), (lp.y - rimY) / (0.0062 * k));
    float rr = length(rq);
    float ring = smoothstep(0.0016 * k / (0.0200 * k) + 0.08, 0.0016 * k / (0.0200 * k) - 0.08, abs(rr - 1.0));
    float front = smoothstep(-0.5, 0.5, -lp.y / (0.0062 * k));
    vec3 rimCol = vec3(0.62, 0.29, 0.15) * (0.7 + 0.5 * front) * (0.9 + 0.2 * flick);
    col = mix(col, rimCol, ring * 0.9);
    // Oil inside ring.
    if (rr < 0.95) {
        vec3 oil = vec3(0.30, 0.15, 0.04);
        float spot = exp(-dot(vec2((lp.x - 0.004 * k) / (0.006 * k), (lp.y - rimY) / (0.003 * k)), vec2((lp.x - 0.004 * k) / (0.006 * k), (lp.y - rimY) / (0.003 * k))));
        oil += vec3(1.0, 0.75, 0.35) * spot * 0.9 * (0.8 + 0.2 * flick);
        col = mix(col, oil, smoothstep(0.95, 0.85, rr));
    }
    // Spout beak.
    vec2 sq = vec2((lp.x - 0.0195 * k) / (0.006 * k), (lp.y - 0.0088 * k) / (0.0032 * k));
    float spout = smoothstep(1.0, 0.8, length(sq));
    col = mix(col, vec3(0.50, 0.22, 0.11), spout * 0.9);
    // Wick.
    vec2 wq = vec2((lp.x - 0.014 * k) / (0.006 * k), (lp.y - 0.0095 * k) / (0.0012 * k));
    float wick = smoothstep(1.0, 0.7, length(wq));
    col = mix(col, vec3(0.08, 0.05, 0.03), wick * 0.8);
    float tipGlow = exp(-length(lp - vec2(0.0205 * k, 0.0100 * k)) * 300.0 / k);
    col += vec3(1.0, 0.35, 0.1) * tipGlow * 0.8 * lit * flick;
    // Flame.
    float hd = 0.0;
    col += flameAt(lp, k, phase, t, energy, lit, flick, hd);
}

void main() {
    vec2 uv = gl_FragCoord.xy / u_res;
    float aspect = u_res.x / u_res.y;
    vec2 p = vec2((uv.x - 0.5) * aspect, uv.y - 0.5);
    p.x += 0.80 * u_side;                             // the picture moves aside for the side panel
    float t = u_time;
    float energy = clamp(u_energy, 0.0, 1.0);
    float px = 1.0 / u_res.y;
    bool inText = (uv.x < 0.55 && uv.y > 0.30);

    // ---- SKY ----
    vec3 col = vec3(0.010, 0.012, 0.034);
    if (p.y > 0.06) {
        float skyT = clamp((p.y - 0.06) / 0.44, 0.0, 1.0);
        col = mix(vec3(0.050, 0.034, 0.070), vec3(0.010, 0.012, 0.034), skyT);
    }

    // ---- MOON ----
    vec2 moonC = vec2(0.60, 0.33);
    float moonD = length(p - moonC);
    float moonR = 0.042;

    // ---- STARS ----
    vec2 starGrid = vec2(0.055, 0.055);
    vec2 starCell = floor(p / starGrid);
    for (int sy = -1; sy <= 1; sy++) {
        for (int sx = -1; sx <= 1; sx++) {
            vec2 cell = starCell + vec2(float(sx), float(sy));
            vec2 rnd = hash22(cell + u_seed * 17.0);
            vec2 sp = (cell + rnd) * starGrid;
            float sd = length(p - sp);
            float h = hash21(cell * 1.7 + 3.1);
            if (h > 0.32) continue;
            if (length(sp - moonC) < 0.12) continue;
            float bright = pow(h / 0.32, 3.0) * 0.7;
            float r = (1.0 + 0.3 * hash21(cell * 2.3 + 5.7)) * px;
            float star = smoothstep(r, r - px, sd);
            float dim = inText ? 0.35 : 1.0;
            col += vec3(0.85, 0.88, 1.0) * star * bright * dim;
            if (h < 0.012) {
                col += vec3(0.80, 0.84, 1.0) * exp(-sd * 260.0) * 0.10 * dim;
            }
        }
    }

    // ---- MOON DISC ----
    vec2 md = (p - moonC) / moonR;
    vec3 mn = vec3(md.x, md.y, sqrt(max(1.0 - dot(md, md), 0.0)));
    float maria = fbm(mn.xy * 2.6 + 4.0);
    float maria2 = fbm(mn.xy * 7.0);
    float shade = 0.90 * (1.0 - 0.16 * smoothstep(0.42, 0.62, maria) - 0.08 * smoothstep(0.45, 0.60, maria2)) * (0.82 + 0.18 * mn.z);
    float limb = smoothstep(moonR + px, moonR - px, moonD);
    vec3 moonCol = vec3(0.97, 0.93, 0.82) * shade;
    col = mix(col, moonCol, limb);
    // Halo two parts.
    col += vec3(0.95, 0.85, 0.65) * exp(-moonD * 5.5) * 0.20;
    col += vec3(0.80, 0.78, 0.70) * exp(-moonD * 22.0) * 0.10;
    // Thin cirrus veil around the moon.
    float cirrus = fbm(vec2(p.x * 6.0 + t * 0.01, p.y * 14.0) + u_seed);
    float veil = smoothstep(0.55, 0.85, cirrus) * exp(-moonD * 9.0);
    col += vec3(0.85, 0.82, 0.78) * veil * 0.05;

    // ---- PLEIADES ----
    vec2 pleiC = moonC + vec2(-0.105, 0.045);
    for (int i = 0; i < 6; i++) {
        float fi = float(i);
        vec2 off = vec2(0.0);
        if (i == 0) off = vec2(0.0, 0.0);
        else if (i == 1) off = vec2(0.011, 0.009);
        else if (i == 2) off = vec2(-0.010, 0.010);
        else if (i == 3) off = vec2(0.017, -0.005);
        else if (i == 4) off = vec2(-0.004, -0.012);
        else off = vec2(-0.019, 0.001);
        vec2 sp = pleiC + off;
        float sd = length(p - sp);
        float b = 1.0 - 0.1 * fi;
        float star = smoothstep(0.0016 + px, 0.0016 - px, sd);
        col += vec3(0.95, 0.92, 0.85) * star * 0.9 * b;
        col += vec3(0.80, 0.78, 0.70) * exp(-sd * 90.0) * 0.25 * b;
    }
    // Common faint blue haze.
    col += vec3(0.45, 0.55, 0.85) * exp(-length(p - pleiC) * 40.0) * 0.03;

    // ---- STREET ----
    float yh = 0.16;
    float H = 0.55;
    vec2 wc = vec2(0.475, 1.46);
    float s = 0.160;
    vec2 w = vec2(0.0);
    float light = 0.0;
    if (p.y < yh) {
        float z = H / (yh - p.y);
        w = vec2(p.x * z, z);
        light = lampLight(w, wc, s, t);
        // Old stone slabs: jittered 0.62 x 0.40 grid.
        vec2 slab = vec2(w.x / 0.62, w.y / 0.40);
        vec2 sj = floor(slab);
        vec2 sf = fract(slab);
        float jx = (hash21(sj + 3.0) - 0.5) * 0.12;
        float jy = (hash21(sj + 7.0) - 0.5) * 0.12;
        vec2 jf = vec2(sf.x - 0.5 - jx, sf.y - 0.5 - jy);
        float joint = smoothstep(0.006, 0.0, min(min(sf.x, 1.0 - sf.x), min(sf.y, 1.0 - sf.y)));
        float slabB = 0.85 + 0.30 * hash21(sj + 11.0);
        float grain = 0.94 + 0.12 * vnoise(w * 60.0);
        vec3 ground = vec3(0.115, 0.072, 0.050) * (0.10 + light * 0.9) * slabB * grain;
        ground *= (1.0 - 0.55 * joint);
        ground += vec3(0.020, 0.024, 0.038) * (0.5 + 0.5 * smoothstep(-0.4, 0.6, p.x));
        ground += vec3(0.020, 0.024, 0.038) * 0.35 * (1.0 - joint);
        col = ground;
    }

    // ---- HOUSES ----
    if (p.y > yh && p.y < yh + 0.10) {
        // Second paler row behind.
        float bx2 = floor(p.x / 0.13);
        float h2 = hash21(vec2(bx2, 31.0 + u_seed));
        float bh2 = 0.030 + 0.020 * h2;
        float roof2 = yh + bh2 + 0.012 * (1.0 - abs(fract(p.x / 0.13) - 0.5) * 2.0);
        if (p.y < roof2) {
            vec3 haze = vec3(0.030, 0.036, 0.060) * (0.7 + 0.3 * h2);
            col = mix(col, haze, 0.7);
        }
        // Front row.
        float bx = floor(p.x / 0.13);
        float h = hash21(vec2(bx, 7.0 + u_seed));
        float bw = 0.10 + 0.07 * h;
        float bh = 0.030 + 0.020 * hash21(vec2(bx, 13.0 + u_seed));
        float lx = (bx + 0.5) * 0.13;
        float dx = abs(p.x - lx);
        if (dx < bw * 0.5) {
            float wallTop = yh + bh;
            if (p.y < wallTop) {
                float foot = clamp((p.y - yh) / bh, 0.0, 1.0);
                vec3 wall = vec3(0.050, 0.034, 0.026) * (0.35 + 0.65 * (1.0 - foot));
                wall += u_c1 * 0.16 * (1.0 - foot);
                // Door niche.
                float door = smoothstep(0.012, 0.008, dx) * smoothstep(yh + 0.020, yh + 0.016, p.y);
                wall = mix(wall, vec3(0.010, 0.007, 0.006), door * 0.8);
                col = wall;
            }
            // Pitched tile roof with overhang.
            float roofBase = wallTop;
            float roofH = 0.022;
            float over = 0.012;
            float rx = clamp((dx - bw * 0.5) / over, 0.0, 1.0);
            float roofY = roofBase + roofH * (1.0 - rx);
            if (p.y > roofBase && p.y < roofY) {
                float tile = 0.5 + 0.5 * sin(p.x * 260.0);
                vec3 roof = vec3(0.070, 0.030, 0.020) * (0.6 + 0.4 * tile);
                roof += u_c1 * 0.05 * (1.0 - (p.y - roofBase) / roofH);
                col = roof;
            }
        }
        // Posts.
        for (int n = 0; n < 2; n++) {
            float px0 = lx + (n == 0 ? -bw * 0.42 : bw * 0.42);
            float pd = abs(p.x - px0);
            float post = smoothstep(0.003, 0.001, pd) * step(p.y, yh + bh * 0.9);
            col = mix(col, vec3(0.030, 0.020, 0.014), post);
        }
    }

    // ---- PALMS ----
    if (p.y > yh && p.y < yh + 0.22) {
        for (int n = 0; n < 2; n++) {
            float fn = float(n);
            float px0 = (n == 0) ? 0.18 : 0.72;
            float ph = (n == 0) ? 0.15 : 0.12;
            float top = yh + ph;
            // Box test for the whole palm (trunk and fronds).
            if (abs(p.x - px0) > 0.10 || p.y > top + 0.06) continue;
            float curve = 0.012 * sin((p.y - yh) * 18.0 + fn * 2.0);
            float trunk = smoothstep(0.004, 0.001, abs(p.x - px0 - curve)) * step(p.y, top);
            col = mix(col, vec3(0.020, 0.016, 0.014), trunk);
            for (int f = 0; f < 11; f++) {
                float ff = float(f);
                float a = -0.35 + ff * 0.385;
                float ca = cos(a);
                float sa = sin(a);
                float best = 1e9;
                for (int seg = 0; seg < 6; seg++) {
                    float u0 = float(seg) / 6.0;
                    float u1 = float(seg + 1) / 6.0;
                    vec2 q0 = vec2(px0 + ca * 0.085 * u0, top + sa * 0.050 * u0 - 0.060 * u0 * u0);
                    vec2 q1 = vec2(px0 + ca * 0.085 * u1, top + sa * 0.050 * u1 - 0.060 * u1 * u1);
                    vec2 pa = p - q0;
                    vec2 ba = q1 - q0;
                    float hh = clamp(dot(pa, ba) / max(dot(ba, ba), 1e-8), 0.0, 1.0);
                    float dd = length(pa - ba * hh);
                    float uu = mix(u0, u1, hh);
                    float th = 0.0035 * (1.0 - 0.7 * uu);
                    float comb = 0.014 * (1.0 - uu) * smoothstep(0.35, 0.65, fract(uu * 26.0));
                    float d2 = dd - th - comb * step(0.0, -pa.y);
                    best = min(best, d2);
                }
                float frond = smoothstep(0.0012, 0.0, best);
                col = mix(col, vec3(0.022, 0.026, 0.032), frond);
            }
        }
    }

    // ---- KOLAM ----
    if (p.y < yh) {
        vec2 dvec = w - wc;
        vec2 g = vec2((dvec.x + dvec.y) * 0.70710678, (-dvec.x + dvec.y) * 0.70710678) / s;
        float d = kolamDist(g);
        float hw = 0.046 * (0.92 + 0.2 * vnoise(g * 26.0));
        float wpx = 0.7 * (w.y + w.y * w.y / H) / (s * u_res.y);
        float core = smoothstep(hw + wpx, hw - wpx, d) * min(1.0, hw / wpx);
        float grain = 0.86 + 0.28 * vnoise(g * 40.0);
        vec3 flour = vec3(0.93, 0.83, 0.68) * clamp(0.10 + light * 0.62, 0.0, 0.78);
        flour *= mix(vec3(1.0), vec3(1.0, 0.86, 0.66), clamp(light * 1.4, 0.0, 1.0));
        col += flour * core * grain;
    }

    // ---- LAMPS ON THE KOLAM DOTS ----
    if (p.y < yh) {
        float rotS = 0.70710678;
        for (int dsum = 3; dsum >= -3; dsum--) {
            for (int i = -3; i <= 3; i++) {
                int j = dsum - i;
                if (j < -3 || j > 3) continue;
                if (abs(i) + abs(j) > 3) continue;
                float fi = float(i);
                float fj = float(j);
                vec2 w_ij = wc + vec2((fi - fj) * rotS, (fi + fj) * rotS) * s;
                vec2 sp = vec2(w_ij.x / w_ij.y, yh - H / w_ij.y);
                float k = 1.75 * 1.2 / w_ij.y;
                vec2 lp = p - sp;
                float phase = fi * 7.0 + fj * 13.0;
                float r = length(vec2(fi, fj));
                float ign = (r / 3.0) * 14.0;
                float lit = smoothstep(ign - 1.5, ign + 1.5, t);
                float flick = 0.88 + 0.12 * (0.5 + 0.5 * sin(t * 1.1 + phase * 0.7));
                // Halo and ground light for all.
                float haloD = length(lp - vec2(0.0205 * k, 0.025 * k));
                col += vec3(1.0, 0.62, 0.24) * (0.42 * exp(-haloD * 95.0 / k) + 0.10 * exp(-haloD * 24.0 / k)) * lit * flick * (1.0 + 0.25 * energy);
                vec2 dw = w - w_ij;
                col += u_c1 * exp(-dot(dw, dw) * 60.0) * 0.16 * lit * flick;
                // Box test for detail.
                if (abs(lp.x) > 0.035 * k || abs(lp.y - 0.02 * k) > 0.035 * k) continue;
                lamp(lp, k, phase, t, energy, lit, flick, col);
            }
        }
    }

    // ---- STREET SIDE LAMPS ----
    if (p.y < yh) {
        for (int n = 0; n < 12; n++) {
            float fn = float(n);
            float wy = 0.9 + 0.35 * fn;
            for (int side = 0; side < 2; side++) {
                float wx = (side == 0) ? 0.02 : 1.45;
                vec2 wl = vec2(wx, wy);
                vec2 sp = vec2(wl.x / wl.y, yh - H / wl.y);
                float k = 1.75 * 1.2 / wl.y;
                vec2 lp = p - sp;
                float flick = 0.88 + 0.12 * (0.5 + 0.5 * sin(t * 1.3 + fn * 2.1 + float(side) * 3.7));
                float lit = smoothstep(0.0, 3.0, t - fn * 0.4);
                float gd = length(lp);
                float halo = 0.42 * exp(-gd * 95.0 / k) + 0.10 * exp(-gd * 24.0 / k);
                col += vec3(1.0, 0.62, 0.24) * halo * lit * flick * (1.0 + 0.25 * energy);
                if (n < 8) {
                    if (abs(lp.x) < 0.05 * k && lp.y > -0.02 * k && lp.y < 0.06 * k) {
                        lamp(lp, k, fn * 3.1 + float(side) * 1.7, t, energy, lit, flick, col);
                    }
                } else {
                    float r = 0.004 * k;
                    float point = smoothstep(r + px, r - px, gd);
                    col += vec3(1.0, 0.80, 0.45) * point * flick * lit * 0.9;
                }
            }
        }
    }

    // ---- ROW OF LAMPS AT THE FEET OF THE HOUSES ----
    if (p.y > yh - 0.01 && p.y < yh + 0.02) {
        float stepX = 0.045;
        float bx0 = floor(p.x / stepX);
        float k = 0.35;
        for (int nb = 0; nb < 2; nb++) {
            float bx = bx0 + float(nb);
            float h = hash21(vec2(bx, 21.0 + u_seed));
            float lx = (bx + 0.5) * stepX;
            float ly = yh + 0.004;
            vec2 lp = p - vec2(lx, ly);
            float gd = length(lp);
            float flick = 0.88 + 0.12 * (0.5 + 0.5 * sin(t * 1.5 + bx * 2.3));
            float halo = 0.42 * exp(-gd * 95.0 / k) + 0.10 * exp(-gd * 24.0 / k);
            col += vec3(1.0, 0.62, 0.24) * halo * (0.5 + 0.5 * h) * flick;
            if (abs(lp.x) < 0.05 * k && abs(lp.y) < 0.05 * k) {
                lamp(lp, k, bx * 1.7, t, energy, 1.0, flick, col);
            } else {
                float point = smoothstep(0.0022 + px, 0.0022 - px, gd);
                col += vec3(1.0, 0.78, 0.42) * point * flick * (0.5 + 0.5 * h);
            }
        }
    }

    // ---- GARLANDS ----
    if (p.y > yh + 0.02 && p.y < yh + 0.08) {
        for (int n = 0; n < 6; n++) {
            float fn = float(n);
            float x0 = 0.02 + 0.13 * fn;
            float u = (p.x - x0) / 0.13;
            if (u < 0.0 || u > 1.0) continue;
            float yc = yh + 0.052 - 0.020 * (1.0 - pow(2.0 * u - 1.0, 2.0));
            float cu = floor(u * 26.0);
            float cx = x0 + (cu + 0.5) / 26.0 * 0.13;
            float uc = (cx - x0) / 0.13;
            float cy = yh + 0.052 - 0.020 * (1.0 - pow(2.0 * uc - 1.0, 2.0));
            float d = length(vec2(p.x - cx, p.y - cy));
            float h = hash21(vec2(cu, fn + 5.0));
            float disc = smoothstep(0.0022, 0.0012, d);
            col += vec3(0.80, 0.42, 0.10) * disc * 0.40 * (0.7 + 0.3 * h);
        }
    }

    // ---- SMOKE ----
    for (int n = 0; n < 3; n++) {
        float fn = float(n);
        float sx = 0.30 + fn * 0.18;
        float sy = yh - 0.05 - fn * 0.03;
        float curl = 0.010 * sin(p.y * 40.0 + t * 0.4 + fn * 2.0);
        float d = abs(p.x - sx - curl);
        float thread = exp(-d * 220.0) * smoothstep(yh - 0.02, yh - 0.10, p.y) * smoothstep(0.0, 0.3, p.y + 0.5);
        col += vec3(0.55, 0.50, 0.45) * thread * 0.03;
    }

    // ---- CURSOR GLOW ----
    vec2 cuv = vec2(u_cursor.x, u_cursor.y);
    float cd = length((p - vec2((cuv.x - 0.5) * aspect, cuv.y - 0.5)) * vec2(1.0, 1.4));
    col += u_c1 * exp(-cd * 5.0) * 0.05;

    // ---- DITHER ----
    float dither = (hash21(gl_FragCoord.xy + u_seed) - 0.5) / 255.0;
    col += vec3(dither);

    fragColor = vec4(col, 1.0);
}
