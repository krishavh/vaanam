// neithal.frag - evening at the sea: a crab draws a kolam on wet sand, a wave wipes it away.
// Source: Kuruntokai 351 (the crab of the wet hole draws lines with sharp claws on the wet sand).
// u_time: 72 s cycle (draw, shine, wave, retreat); u_res: render size; u_energy: glitter and glow +20%;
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

float voronoiBorder(vec2 p) {
    vec2 i = floor(p);
    vec2 f = fract(p);
    float d1 = 8.0;
    float d2 = 8.0;
    for (int y = -1; y <= 1; y++) {
        for (int x = -1; x <= 1; x++) {
            vec2 g = vec2(float(x), float(y));
            vec2 o = hash22(i + g);
            vec2 r = g + o - f;
            float d = dot(r, r);
            if (d < d1) {
                d2 = d1;
                d1 = d;
            } else if (d < d2) {
                d2 = d;
            }
        }
    }
    return sqrt(d2) - sqrt(d1);
}

vec3 skyAt(float y) {
    vec3 c0 = vec3(0.95, 0.46, 0.20);
    vec3 c1 = vec3(0.62, 0.24, 0.26);
    vec3 c2 = vec3(0.26, 0.14, 0.30);
    vec3 c3 = vec3(0.080, 0.070, 0.190);
    vec3 c4 = vec3(0.024, 0.030, 0.090);
    vec3 col = c0;
    col = mix(col, c1, smoothstep(0.12, 0.17, y));
    col = mix(col, c2, smoothstep(0.17, 0.25, y));
    col = mix(col, c3, smoothstep(0.25, 0.37, y));
    col = mix(col, c4, smoothstep(0.37, 0.50, y));
    return col;
}

// Gate for the square kolam: closed when min(|m.x|,|m.y|)=0.5 and max=1.0.
bool gateClosed(vec2 m) {
    float a = min(abs(m.x), abs(m.y));
    float b = max(abs(m.x), abs(m.y));
    return (abs(a - 0.5) < 0.1 && abs(b - 1.0) < 0.1);
}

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
        closed = gateClosed(m);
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
    float d = 1e9;
    if (isDot) {
        d = tileDistAt(g, c);
    }
    for (int i = 0; i < 4; i++) {
        vec2 off = (i == 0) ? vec2(1.0, 0.0) : (i == 1) ? vec2(-1.0, 0.0) : (i == 2) ? vec2(0.0, 1.0) : vec2(0.0, -1.0);
        vec2 nc = c + off;
        if (abs(nc.x) + abs(nc.y) <= 3.5) {
            d = min(d, tileDistAt(g, nc));
        }
    }
    return d;
}

float foamLine(float y, float y0, float w, float px) {
    float d = abs(y - y0);
    float aa = max(px, 1e-5);
    float v = 1.0 - smoothstep(w - aa, w + aa, d);
    return v * min(1.0, w / aa);
}

float segDist(vec2 p, vec2 a, vec2 b) {
    vec2 pa = p - a;
    vec2 ba = b - a;
    float h = clamp(dot(pa, ba) / max(dot(ba, ba), 1e-6), 0.0, 1.0);
    return length(pa - ba * h);
}

float ellDist(vec2 p, vec2 c, vec2 r) {
    vec2 q = (p - c) / r;
    return (length(q) - 1.0) * min(r.x, r.y);
}

float vesica(vec2 p, vec2 a, vec2 b, float w) {
    vec2 pa = p - a;
    vec2 ba = b - a;
    float h = clamp(dot(pa, ba) / max(dot(ba, ba), 1e-6), 0.0, 1.0);
    float d = length(pa - ba * h);
    float t = h * 2.0 - 1.0;
    return d - w * sqrt(max(1.0 - t * t, 0.0));
}

vec3 tone(vec3 c) {
    return 1.0 - exp(-c * 1.35);
}

void main() {
    vec2 uv = gl_FragCoord.xy / u_res;
    float aspect = u_res.x / u_res.y;
    vec2 p = vec2((uv.x - 0.5) * aspect, uv.y - 0.5);
    p.x += 0.80 * u_side;                             // the picture moves aside for the side panel
    float t = u_time;
    float energy = clamp(u_energy, 0.0, 1.0);
    float px = 1.0 / u_res.y;
    float cyc = mod(t + 20.0, 72.0);
    float side = mix(0.42, 1.0, smoothstep(-0.75, 0.45, p.x));

    // ---- SKY ----
    vec3 col = u_bg;
    if (p.y > 0.12) {
        vec3 sky = tone(skyAt(p.y) * side);

        // Sun, half set at the horizon.
        vec2 sunPos = vec2(0.52, 0.125);
        float sd = length(p - sunPos);
        float sunDisk = 1.0 - smoothstep(0.045 - px, 0.045 + px, sd);
        float sunGlow = exp(-sd * 5.0) * 0.35;
        sky += vec3(1.0, 0.62, 0.30) * (sunDisk * 0.95 + sunGlow);

        // Thin real clouds: 5 long streaks between p.y 0.17 and 0.40.
        float cloudBand = smoothstep(0.17, 0.20, p.y) * (1.0 - smoothstep(0.37, 0.40, p.y));
        float cloudN = fbm3(vec2(p.x * 2.2, p.y * 26.0));
        float cover = smoothstep(0.52, 0.70, cloudN) * cloudBand;
        float nearSun = exp(-abs(p.x - 0.52) * 1.8);
        vec3 cloudLit = mix(vec3(0.10, 0.06, 0.14), vec3(1.0, 0.50, 0.30) * 0.5, nearSun);
        sky = mix(sky, cloudLit, cover * 0.55);

        col = sky;
    }

    // ---- SEA ----
    float shoreY = -0.02 + 0.012 * sin(p.x * 5.0 + t * 0.15)
                 + 0.006 * (vnoise(vec2(p.x * 8.0 + t * 0.05, 1.7)) - 0.5);
    if (p.y >= shoreY && p.y <= 0.12) {
        float yh = 0.12;
        float depth = clamp((yh - p.y) / 0.14, 0.0, 1.0);
        float mirrorY = yh + (yh - p.y) * 0.55;
        vec3 refl = skyAt(mirrorY) * side;
        vec3 sea = refl * 0.55;
        // Bluer near the viewer.
        sea = mix(sea, vec3(0.030, 0.050, 0.085), depth * 0.45);

        // Fine horizontal wave lines.
        float waveN = vnoise(vec2(p.x * 12.0, (yh - p.y) * 420.0 / (1.0 + 40.0 * (yh - p.y)) + t * 0.5));
        sea *= 1.0 + (waveN - 0.5) * 0.44;

        // Tone curve on the base sea.
        sea = tone(sea);

        // Broken sun path: width grows toward the viewer.
        float colW = mix(0.012, 0.095, depth);
        float dx = abs(p.x - 0.52);
        float inCol = 1.0 - smoothstep(colW * 0.45, colW, dx);
        float n = vnoise(vec2(p.x * 40.0, p.y * 260.0 - t * 0.6));
        float th = mix(0.62, 0.48, depth);
        float glitter = smoothstep(th, th + 0.08, n) * inCol * (0.35 + 0.65 * depth);
        sea += vec3(1.0, 0.60, 0.28) * glitter * 0.80 * (1.0 + 0.20 * energy);

        // Slow swell lines moving toward the viewer.
        for (int i = 0; i < 3; i++) {
            float fi = float(i);
            float sy = fract((p.y + 0.02) * 7.0 + t * 0.035 + fi * 0.37);
            float swell = exp(-pow((sy - 0.5) * 7.0, 2.0));
            sea += vec3(0.25, 0.30, 0.38) * swell * 0.10;
        }

        // Three moving wave crests in the last third before the beach.
        // Each runs to the shore in 14 s: soft warm upper edge, dark front.
        for (int i = 0; i < 3; i++) {
            float fi = float(i);
            float phase = fract(t / 14.0 + fi / 3.0);
            float yN = mix(0.12, -0.02, phase);
            float yc = yN + 0.004 * sin(p.x * 9.0 + fi * 2.0)
                     + 0.003 * (vnoise(vec2(p.x * 14.0, fi)) - 0.5);
            float dY = p.y - yc;
            float edge = exp(-pow(dY / 0.0045, 2.0));
            float frontDark = exp(-pow((dY + 0.006) / 0.006, 2.0));
            sea += vec3(0.80, 0.52, 0.42) * edge * 0.16 * (0.5 + 0.5 * vnoise(vec2(p.x * 7.0, fi * 3.0 + t * 0.1)));
            sea *= 1.0 - 0.25 * frontDark;
        }
        col = sea;
    }

    // ---- BEACH ----
    if (p.y < shoreY) {
        float beach = smoothstep(shoreY + 0.006, shoreY - 0.006, p.y);
        if (beach > 0.0) {
            float yh = 0.12;
            float H = 0.50;
            float z = H / max(yh - p.y, 0.001);
            vec2 w = vec2(p.x * z, z);

            // Wet sand mirrors the evening.
            vec3 refl = skyAt(2.0 * yh - p.y) * side;
            vec3 sand = vec3(0.130, 0.086, 0.078) * side
                      + refl * 0.42 * exp(-(yh - p.y) * 3.0);
            sand += skyAt(0.24 - p.y) * side * 0.40 * exp(-(0.12 - p.y) * 2.2);
            // Long warm shine under the sun.
            sand += vec3(1.0, 0.52, 0.26) * 0.30
                  * exp(-pow((p.x - 0.52) / 0.20, 2.0))
                  * exp(-(yh - p.y) * 2.2);

            // Fine grain +-6 %.
            float grain = hash21(gl_FragCoord.xy * 0.7 + u_seed * 13.0);
            sand *= 1.0 + (grain - 0.5) * 0.12;

            // Ripple marks near the sea.
            float nearSea = smoothstep(-0.35, -0.02, p.y);
            float ripple = sin(w.y * 60.0 + 3.0 * fbm2(w * 4.0)) * 0.5 + 0.5;
            sand += vec3(0.030, 0.025, 0.020) * ripple * 0.05 * nearSea;

            // Tone curve on the base sand, then a floor so the lower edge is not black.
            sand = tone(sand);
            sand = max(sand, vec3(0.05));

            // Foam edge: soft broken lines, broken by a slow noise over long distances.
            float foam = 0.0;
            for (int i = 0; i < 2; i++) {
                float fi = float(i);
                float off = (fi - 0.5) * 0.006;
                float fy = shoreY + off
                         + 0.004 * sin(t * 6.2831853 / 11.0 + fi * 1.7)
                         + (vnoise(vec2(p.x * 20.0 + fi * 5.0, t * 0.07)) - 0.5) * 0.005;
                float broken = smoothstep(0.30, 0.62, vnoise(vec2(p.x * 3.0 + fi * 3.0, t * 0.05)));
                foam += foamLine(p.y, fy, 0.004, px) * broken * (0.55 - 0.25 * fi);
            }
            sand += vec3(0.95, 0.80, 0.72) * foam * 0.55 * 0.7;

            // ---- KOLAM ----
            vec2 wc = vec2(0.56, 1.66);
            float ang = 0.78539816 + 0.12;
            float ca = cos(ang);
            float sa = sin(ang);
            vec2 dvec = w - wc;
            vec2 g = vec2(dvec.x * ca - dvec.y * sa, dvec.x * sa + dvec.y * ca) / 0.160;

            float d = kolamDist(g);
            float pxL = 0.7 * (z + z * z / H) / (0.160 * u_res.y);
            float aa = max(pxL, 1e-5);
            float hw = 0.055;
            float core = 1.0 - smoothstep(hw - aa, hw + aa, d);
            core *= min(1.0, hw / aa);

            // Drawing order: spiral from the centre outward.
            float o = 0.80 * fract(atan(g.y, g.x) / 6.2831853 + 0.25)
                    + 0.20 * clamp(length(g) / 4.0, 0.0, 1.0);
            float draw = 1.02 * cyc / 34.0;
            float visible;
            if (cyc < 34.0) {
                visible = 1.0 - smoothstep(draw - 0.02, draw + 0.02, o);
            } else {
                visible = 1.0;
            }
            float front = exp(-pow((o - draw) * 28.0, 2.0)) * step(cyc, 34.0) * core;

            // Kolam light: evening light in the wet furrow.
            float sunFacing = exp(-length(p - vec2(0.52, 0.125)) * 2.2);
            vec3 grooveCol = vec3(1.0, 0.76, 0.46) * 0.98;
            float groove = core * visible;
            vec3 kolamLight = grooveCol * groove;
            kolamLight += vec3(1.0, 0.50, 0.22) * 0.26 * exp(-d * 6.0) * visible * (1.0 + 0.20 * energy);
            kolamLight += vec3(1.0, 0.75, 0.45) * front * 0.35;

            // ---- CRAB ----
            if (cyc < 44.0) {
                vec2 wcr;
                if (cyc < 34.0) {
                    float f = (draw - 0.18) / 0.80;
                    float crabAng = 6.2831853 * (f - 0.25);
                    vec2 crabG = vec2(cos(crabAng), sin(crabAng)) * 3.95;
                    wcr = wc + vec2(crabG.x * ca + crabG.y * sa, -crabG.x * sa + crabG.y * ca) * 0.160;
                } else {
                    float walk = (cyc - 34.0) / 10.0;
                    wcr = wc + vec2(0.60 + walk * 1.60, 0.10);
                }
                vec2 cs = vec2(wcr.x / wcr.y, yh - H / wcr.y);
                float k = 0.030 * 1.6 / wcr.y;
                vec2 q = (p - cs) / k;
                if (abs(q.x) < 1.6 && abs(q.y) < 1.6) {
                    float aa = 1.5 * px / k;
                    vec2 sunP = vec2(0.52, 0.125);
                    vec2 sunDir = normalize(sunP - cs);
                    vec2 figP = vec2(wc.x / wc.y, yh - H / wc.y);
                    vec2 figDir = normalize(figP - cs);

                    // shadow
                    float sh = ellDist(q, vec2(0.10, -0.30), vec2(0.95, 0.22));
                    float shadow = 1.0 - smoothstep(-aa, aa, sh);
                    sand *= 1.0 - 0.45 * shadow;

                    // legs
                    float legMask = 0.0;
                    for (int s = 0; s < 2; s++) {
                        float side = (s == 0) ? -1.0 : 1.0;
                        for (int j = 0; j < 4; j++) {
                            float fj = float(j);
                            vec2 a0 = vec2(side * 0.50, 0.00);
                            vec2 a1 = vec2(side * (0.78 + 0.10 * fj), 0.22 - 0.05 * fj);
                            a1.y += 0.05 * sin(t * 9.0 + fj * 1.7 + side);
                            vec2 a2 = vec2(side * (0.98 + 0.12 * fj), -0.26 - 0.04 * fj);
                            float d1 = segDist(q, a0, a1) - 0.060;
                            float d2 = segDist(q, a1, a2) - 0.060;
                            legMask = max(legMask, 1.0 - smoothstep(-aa, aa, min(d1, d2)));
                        }
                    }
                    sand = mix(sand, vec3(0.36, 0.14, 0.08), legMask);

                    // claws
                    float clawMask = 0.0;
                    float glint = 0.0;
                    for (int s = 0; s < 2; s++) {
                        float side = (s == 0) ? -1.0 : 1.0;
                        vec2 a0 = vec2(side * 0.42, 0.10);
                        vec2 a1 = vec2(side * 0.66, 0.40);
                        float arm = segDist(q, a0, a1) - 0.035;
                        clawMask = max(clawMask, 1.0 - smoothstep(-aa, aa, arm));
                        vec2 dir = normalize(vec2(side * 0.5, 0.85));
                        float open = 0.35 * sin(t * 1.3 + side * 0.7);
                        float ca1 = cos(open);
                        float sa1 = sin(open);
                        vec2 d1 = vec2(dir.x * ca1 - dir.y * sa1, dir.x * sa1 + dir.y * ca1);
                        vec2 d2 = vec2(dir.x * ca1 + dir.y * sa1, -dir.x * sa1 + dir.y * ca1);
                        vec2 tip1 = a1 + d1 * 0.24;
                        vec2 tip2 = a1 + d2 * 0.20;
                        float f1 = vesica(q, a1, tip1, 0.075);
                        float f2 = vesica(q, a1, tip2, 0.060);
                        clawMask = max(clawMask, 1.0 - smoothstep(-aa, aa, min(f1, f2)));
                        if (side * figDir.x > 0.0) {
                            glint += exp(-length(q - tip1) * 14.0) + exp(-length(q - tip2) * 14.0);
                        }
                    }
                    sand = mix(sand, vec3(0.36, 0.14, 0.07), clawMask * 0.92);

                    // body: ellipse cut below by a soft plane at q.y = -0.16
                    float s = aa;
                    float e = length((q - vec2(0.0, 0.05)) / vec2(0.62, 0.36));
                    float body = (1.0 - smoothstep(1.0 - s, 1.0 + s, e))
                               * smoothstep(-0.16 - s, -0.16 + s, q.y);
                    float bd = (e - 1.0) * 0.36;
                    vec2 nq = normalize(q - vec2(0.0, 0.05) + vec2(1e-5));
                    float lit = clamp(dot(q - vec2(0.0, 0.05), sunDir) * 0.9 + 0.5, 0.0, 1.0);
                    vec3 bodyCol = mix(vec3(0.34, 0.13, 0.07), vec3(0.62, 0.28, 0.13), lit);
                    float rimBand = smoothstep(-0.07 - aa, -0.07 + aa, bd) * (1.0 - smoothstep(-aa, aa, bd));
                    float facing = smoothstep(0.0, 0.6, dot(nq, sunDir));
                    bodyCol += vec3(1.0, 0.62, 0.34) * 0.8 * rimBand * facing;
                    // 5 pale spots
                    float spots = 0.0;
                    spots += 1.0 - smoothstep(0.04 - aa, 0.04 + aa, length(q - vec2(0.00, 0.14)));
                    spots += 1.0 - smoothstep(0.04 - aa, 0.04 + aa, length(q - vec2(-0.24, 0.04)));
                    spots += 1.0 - smoothstep(0.04 - aa, 0.04 + aa, length(q - vec2(0.24, 0.04)));
                    spots += 1.0 - smoothstep(0.04 - aa, 0.04 + aa, length(q - vec2(-0.12, -0.08)));
                    spots += 1.0 - smoothstep(0.04 - aa, 0.04 + aa, length(q - vec2(0.12, -0.08)));
                    bodyCol = mix(bodyCol, vec3(0.95, 0.75, 0.55), clamp(spots, 0.0, 1.0) * 0.45);
                    sand = mix(sand, bodyCol, body);

                    // eyes
                    float eyeMask = 0.0;
                    float glintEye = 0.0;
                    for (int s = 0; s < 2; s++) {
                        float side = (s == 0) ? -1.0 : 1.0;
                        vec2 e0 = vec2(side * 0.14, 0.41);
                        vec2 e1 = vec2(side * 0.14, 0.61);
                        float stalk = segDist(q, e0, e1) - 0.015;
                        eyeMask = max(eyeMask, 1.0 - smoothstep(-aa, aa, stalk));
                        float ball = length(q - vec2(side * 0.14, 0.63)) - 0.05;
                        eyeMask = max(eyeMask, 1.0 - smoothstep(-aa, aa, ball));
                        glintEye += 1.0 - smoothstep(0.012 - aa, 0.012 + aa, length(q - vec2(side * 0.14 - 0.015, 0.645)));
                    }
                    sand = mix(sand, vec3(0.16, 0.06, 0.03), eyeMask * 0.95);
                    sand += vec3(1.0, 0.92, 0.80) * glintEye * 0.7;

                    // warm glint at the claw that touches the sand
                    sand += vec3(1.0, 0.75, 0.45) * glint * 0.55 * (1.0 + 0.20 * energy);
                }
            }

            // ---- SHELLS ----
            // 9 small fan shells (half disc with 7 ribs), scattered, with shadow.
            for (int i = 0; i < 9; i++) {
                float fi = float(i);
                float wy = 1.15 + hash21(vec2(fi, 11.0)) * 1.85;
                float wx = (hash21(vec2(fi, 12.0)) * 2.0 - 1.0) * 0.78 * wy;
                if (wx > -0.25 && wx < 1.30 && wy > 0.95 && wy < 2.35) {
                    wx = -0.30 - hash21(vec2(fi, 13.0)) * 0.45 * wy;
                }
                vec2 sw = vec2(wx, wy);
                float r = 0.006 + hash21(vec2(fi, 14.0)) * 0.006;
                vec2 q = w - sw;
                float ang = hash21(vec2(fi, 15.0)) * 6.2831853;
                float ca2 = cos(ang);
                float sa2 = sin(ang);
                vec2 qr = vec2(q.x * ca2 - q.y * sa2, q.x * sa2 + q.y * ca2);
                float disc = 1.0 - smoothstep(r * 0.85, r, length(qr));
                float halfMask = smoothstep(0.0, 0.15, qr.y);
                float ribs = 0.5 + 0.5 * cos(atan(qr.y, qr.x) * 7.0);
                float shell = disc * halfMask * (0.55 + 0.45 * ribs);
                float shadow = 1.0 - smoothstep(r, r * 1.6, length(q - vec2(0.004, -0.004)));
                sand += vec3(0.85, 0.78, 0.68) * shell * 0.40;
                sand *= 1.0 - 0.22 * shadow * (1.0 - shell);
            }

            // ---- WAVE WIPE ----
            // Water comes from the sea side (greater w.y) and runs over the figure.
            float waveEdgeW = 4.0;
            if (cyc >= 58.0 && cyc < 62.0) {
                float u = (cyc - 58.0) / 4.0;
                float e = 1.0 - pow(1.0 - u, 3.0);
                waveEdgeW = mix(4.0, 0.98, e);
            } else if (cyc >= 62.0 && cyc < 63.0) {
                waveEdgeW = 0.98;
            } else if (cyc >= 63.0 && cyc < 70.0) {
                float u = (cyc - 63.0) / 7.0;
                float e = u * u * (3.0 - 2.0 * u);
                waveEdgeW = mix(0.98, 4.0, e);
            } else if (cyc >= 70.0) {
                waveEdgeW = 4.0;
            }

            float underWater = smoothstep(waveEdgeW - 0.02, waveEdgeW + 0.02, w.y);

            // Kolam fades out within 1.2 s after the edge has passed this w.y.
            float cycPass = 58.0 + 4.0 * (1.0 - pow(clamp(1.0 - (4.0 - w.y) / 3.02, 0.0, 1.0), 1.0 / 3.0));
            float kolamFade = 1.0 - clamp((cyc - cycPass) / 1.2, 0.0, 1.0);
            sand += kolamLight * kolamFade;

            // Water behind the edge: black-blue mirror of the sky, fine ripples, sun column.
            vec3 waterCol = skyAt(0.24 - p.y) * side * 0.55;
            waterCol *= 1.0 + (vnoise(vec2(w.x * 6.0, w.y * 6.0 - t * 1.2)) - 0.5) * 0.40;
            float wDepth = clamp((0.12 - p.y) / 0.14, 0.0, 1.0);
            float wColW = mix(0.012, 0.095, wDepth);
            float wInCol = 1.0 - smoothstep(wColW * 0.45, wColW, abs(p.x - 0.52));
            float wN = vnoise(vec2(p.x * 40.0, p.y * 260.0 - t * 0.6));
            float wTh = mix(0.62, 0.48, wDepth);
            float wGlitter = smoothstep(wTh, wTh + 0.08, wN) * wInCol * 0.6;
            waterCol += vec3(1.0, 0.60, 0.28) * wGlitter * 0.80 * (1.0 + 0.20 * energy);
            sand = mix(sand, waterCol, underWater);

            // Foam edge: solid soft foam at the edge, lace with growing holes behind.
            float edge = waveEdgeW + 0.05 * (fbm3(vec2(w.x * 5.0, t * 0.3)) - 0.5);
            float edgeDist = w.y - edge;
            float solidFoam = smoothstep(-0.008, 0.004, edgeDist) * (1.0 - smoothstep(0.030, 0.045, edgeDist));
            float h = mix(0.42, 0.06, smoothstep(0.03, 0.30, edgeDist));
            float lace = smoothstep(h, h - 0.16, voronoiBorder(w * 11.0 + vec2(0.0, -t * 0.3)));
            float laceMask = smoothstep(0.030, 0.045, edgeDist) * (1.0 - smoothstep(0.28, 0.32, edgeDist));
            // Bubbles in the foam, and holes where it breaks up: not a net of even lines.
            float bub = 0.55 + 0.45 * vnoise(w * vec2(60.0, 60.0) + vec2(0.0, t * 0.6));
            float torn = smoothstep(0.30, 0.68, fbm3(w * vec2(4.0, 9.0) + vec2(t * 0.05, -t * 0.12)) + 0.22 * (1.0 - smoothstep(0.03, 0.22, edgeDist)));
            float waveFoam = max(solidFoam * (0.70 + 0.30 * bub), lace * laceMask * torn * bub * 0.62);
            float sunSide = 0.55 + 0.45 * exp(-abs(p.x - 0.52) * 1.2);
            float wetShadow = exp(-pow((edgeDist + 0.015) / 0.015, 2.0));
            sand *= 1.0 - 0.35 * wetShadow;
            sand += vec3(1.0, 0.86, 0.78) * waveFoam * 0.50 * sunSide;

            // Wet shining sand and foam rests left after the wave recedes.
            if (cyc >= 63.0) {
                float wet = smoothstep(0.98, 1.6, w.y) * (1.0 - underWater);
                sand += vec3(0.35, 0.30, 0.26) * wet * 0.25;
                float rest = vnoise(vec2(w.x * 9.0 + 2.0, w.y * 9.0 + t * 0.1));
                // Behind the edge edgeDist is negative: the rests thin out with the distance and dry in seconds.
                float dry = 1.0 - smoothstep(64.0, 69.5, cyc);
                float thin = smoothstep(0.09, 0.0, voronoiBorder(w * 9.0 + 3.7));
                float restMask = thin * smoothstep(0.45, 0.80, rest) * exp(min(edgeDist, 0.0) * 1.6) * (1.0 - underWater) * dry;
                sand += vec3(1.0, 0.85, 0.75) * restMask * 0.16;
            }

            col = mix(col, sand, beach);
        }
    }

    // Soft wide cursor glow.
    vec2 cuv = vec2(u_cursor.x, u_cursor.y);
    float cd = length((p - vec2((cuv.x - 0.5) * aspect, cuv.y - 0.5)) * vec2(1.0, 1.4));
    col += mix(u_c1, u_c2, 0.5) * exp(-cd * 5.0) * 0.05;

    // Dither.
    col += (hash21(gl_FragCoord.xy + u_seed * 17.0) - 0.5) / 255.0;
    fragColor = vec4(col, 1.0);
}
