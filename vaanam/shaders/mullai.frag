// mullai.frag - jasmine garland in a wet forest at evening, shallow depth of field.
// Source: mullai (jasmine) kolam, square lattice, gate closed at |m.x|+|m.y| = 1.5.
// u_time: flower opening cycle (80 s), swing, drops, mist, fireflies;
// u_res: render size; u_energy: brighter flower glow; u_c1/c2/c3/bg: theme colors;
// u_cursor: soft glow; u_seed: per-start variation; u_daytime/u_moonage: unused.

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

vec2 rot2(vec2 v, float a) {
    float c = cos(a);
    float s = sin(a);
    return vec2(v.x * c - v.y * s, v.x * s + v.y * c);
}

// Gate for the garland: closed when |m.x| + |m.y| = 1.5.
float gateClosed(vec2 m) {
    float s = abs(m.x) + abs(m.y);
    return (abs(s - 1.5) < 0.1) ? 1.0 : 0.0;
}

// Distance and normal (lattice space) to the strand in the tile centered at c.
vec3 tileDistN(vec2 g, vec2 c) {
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
    vec2 nn;
    if (closed) {
        d = abs(length(q) - 0.35355339);
        vec2 dir = fc + vec2(1e-5, 1e-5);
        nn = normalize(dir) * sign(length(fc) - 0.35355339);
    } else {
        d = abs(q.x + q.y - 0.5) * 0.70710678;
        vec2 dir = vec2(sign(fc.x), sign(fc.y));
        nn = normalize(dir + vec2(1e-5, 1e-5)) * sign(q.x + q.y - 0.5);
    }
    return vec3(d + extra, nn);
}

// Distance and normal to the kolam line, including neighbour tiles.
vec3 kolamDistN(vec2 g) {
    vec2 c = floor(g + 0.5);
    float d = 1e9;
    vec2 nrm = vec2(0.0);
    for (int i = 0; i < 5; i++) {
        vec2 off = (i == 0) ? vec2(0.0) : (i == 1) ? vec2(1.0, 0.0) : (i == 2) ? vec2(-1.0, 0.0) : (i == 3) ? vec2(0.0, 1.0) : vec2(0.0, -1.0);
        vec2 nc = c + off;
        if (abs(nc.x) + abs(nc.y) > 3.5) continue;
        vec3 r = tileDistN(g, nc);
        if (r.x < d) {
            d = r.x;
            nrm = r.yz;
        }
    }
    return vec3(d, nrm);
}

// Vesica leaf: half length L, half width W, axis along local y.
float vesica(vec2 q, float L, float W) {
    float R = (L * L + W * W) / (2.0 * W);
    float a = R - W;
    float d1 = length(q - vec2(0.0, a)) - R;
    float d2 = length(q + vec2(0.0, a)) - R;
    return max(d1, d2);
}

// Ease out back with a small overshoot.
float easeOutBack(float t) {
    float c1 = 1.70158;
    float c3 = c1 + 1.0;
    float u = t - 1.0;
    return 1.0 + c3 * u * u * u + c1 * u * u;
}

// Bokeh layer: cell grid nx x ny, probability prob, radius rmin..rmax.
vec3 bokehLayer(vec2 p, float aspect, float t, float seed, float nx, float ny, float prob, float rmin, float rmax) {
    vec3 acc = vec3(0.0);
    vec2 cellSize = vec2(aspect / nx, 1.0 / ny);
    vec2 g = p / cellSize;
    vec2 base = floor(g);
    for (int j = -1; j <= 1; j++) {
        for (int i = -1; i <= 1; i++) {
            vec2 c = base + vec2(float(i), float(j));
            vec2 h = hash22(c + vec2(seed * 3.0, seed * 7.0));
            if (h.x > prob) continue;
            vec2 center = (c + hash22(c + vec2(13.0, 7.0))) * cellSize;
            float r = mix(rmin, rmax, hash21(c + vec2(5.0, 11.0)));
            float d = length(p - center);
            if (d > r * 1.15) continue;
            float disc = smoothstep(r, r * 0.85, d);
            float rim = smoothstep(r * 0.85, r, d) * 0.25;
            float ch = hash21(c + vec2(17.0, 3.0));
            vec3 bc;
            if (ch < 0.4) {
                bc = vec3(0.16, 0.42, 0.22);
            } else if (ch < 0.7) {
                bc = vec3(0.42, 0.50, 0.16);
            } else {
                bc = vec3(0.95, 0.46, 0.22);
            }
            vec2 lq = (center - vec2(0.66, -0.10)) * vec2(1.7, 2.6);
            float nearLight = exp(-dot(lq, lq));
            bc = mix(bc, vec3(0.95, 0.46, 0.22), nearLight * 0.6);
            float bright = mix(0.06, 0.40, hash21(c + vec2(23.0, 29.0)));
            float tw = 0.6 + 0.4 * sin(t * 0.13 + h.y * 6.283 + seed);
            acc += bc * (disc + rim) * bright * tw;
        }
    }
    return acc;
}

void main() {
    vec2 uv = gl_FragCoord.xy / u_res;
    float aspect = u_res.x / u_res.y;
    vec2 p = vec2((uv.x - 0.5) * aspect, uv.y - 0.5);
    p.x += 0.80 * u_side;                             // the picture moves aside for the side panel
    float t = u_time;
    float energy = clamp(u_energy, 0.0, 1.0);
    float px = 1.0 / u_res.y;

    // ---- EVENING SKY THROUGH THE TREES ----
    vec3 col = mix(vec3(0.018, 0.040, 0.036), vec3(0.10, 0.045, 0.036), smoothstep(0.0, 1.0, uv.x));
    vec2 q = (p - vec2(0.66, -0.10)) * vec2(1.7, 2.6);
    col += vec3(0.95, 0.34, 0.20) * 0.42 * exp(-dot(q, q));
    vec2 vq = (p - vec2(0.60, 0.22)) * vec2(1.4, 2.2);
    col += vec3(0.30, 0.16, 0.30) * 0.25 * exp(-dot(vq, vq));

    // ---- BLURRED TRUNKS ----
    for (int i = 0; i < 7; i++) {
        float fi = float(i);
        float bx = -0.85 + fi * 0.30 + (hash21(vec2(fi * 3.1, u_seed)) - 0.5) * 0.10;
        float wid = 0.035 + 0.02 * hash21(vec2(fi * 5.7, 2.0));
        float fw = 0.02 + 0.03 * hash21(vec2(fi * 7.3, 4.0));
        float wob = 0.03 * sin(p.y * 2.5 + fi * 1.7 + u_seed * 2.0) + 0.015 * sin(p.y * 6.0 + fi * 3.1);
        float dx = abs(p.x - (bx + wob));
        float edge = smoothstep(wid + fw, wid - fw, dx);
        vec3 trunk = vec3(0.012, 0.020, 0.018);
        col = mix(col, trunk, edge * 0.85);
        float rim = exp(-abs(dx - wid) * 40.0) * smoothstep(-0.2, 0.6, p.x - bx) * 0.25;
        col += vec3(0.95, 0.34, 0.20) * rim * 0.35;
    }

    // ---- BOKEH ----
    float textMask = smoothstep(0.05, 0.15, p.x);
    float bokehScale = mix(0.25, 1.0, textMask);
    vec3 bk = bokehLayer(p, aspect, t, u_seed, 11.0, 7.0, 0.4, 0.014, 0.050);
    bk += bokehLayer(p, aspect, t, u_seed + 5.0, 17.0, 11.0, 0.4, 0.014, 0.050);
    col += bk * bokehScale;

    // ---- OUT-OF-FOCUS LEAF MASSES ----
    vec2 ur = p - vec2(aspect * 0.45, 0.40);
    float urm = smoothstep(0.35, 0.15, length(ur * vec2(1.0, 1.4)));
    col = mix(col, vec3(0.020, 0.060, 0.036), urm * 0.8);
    float urEdge = exp(-abs(length(ur * vec2(1.0, 1.4)) - 0.25) * 12.0) * 0.12;
    col += vec3(0.16, 0.34, 0.12) * urEdge;
    vec2 le = p - vec2(0.0, -0.45);
    float lem = smoothstep(0.25, 0.10, length(le * vec2(0.6, 1.5)));
    col = mix(col, vec3(0.020, 0.060, 0.036), lem * 0.7);
    float leEdge = exp(-abs(length(le * vec2(0.6, 1.5)) - 0.18) * 12.0) * 0.10;
    col += vec3(0.16, 0.34, 0.12) * leEdge;

    // ---- KOLAM GARLAND ----
    vec2 kc = vec2(0.40, 0.00);
    vec2 kp = p - kc;
    float swing = 0.0105 * sin(t * 0.31415927);
    float ang = 0.12217305 + swing;
    vec2 rp = rot2(kp, -ang);
    float s = 0.100;
    vec2 g = rp / s;
    float pxL = px / s;

    vec3 kd = kolamDistN(g);
    float d = kd.x;
    vec2 nrm = kd.yz;
    vec2 c = floor(g + 0.5);
    vec2 f = g - c;
    bool isDot = abs(c.x) + abs(c.y) <= 3.5;

    // Vine: thin stem, half width 0.020, thickness noise, no glow.
    float thickNoise = 0.85 + 0.30 * vnoise(g * 3.0 + u_seed);
    float hw = 0.020 * thickNoise;
    float w = pxL;
    float line = smoothstep(hw + w, hw - w, d);
    if (w > hw) {
        line *= hw / w;
    }
    vec2 nrmS = rot2(nrm, ang);
    float warm = clamp(dot(nrmS, normalize(vec2(0.7, -0.7))), 0.0, 1.0);
    float cool = clamp(dot(nrmS, normalize(vec2(-0.7, 0.7))), 0.0, 1.0);
    float lit = warm * 0.8 + cool * 0.3;
    vec3 vineCol = mix(vec3(0.075, 0.150, 0.060), vec3(0.34, 0.46, 0.18), lit);
    float shadow = smoothstep(hw * 4.0 + w, hw * 2.0, d) * 0.20;
    col *= 1.0 - shadow;
    col = mix(col, vineCol, line * 0.92);

    // Leaves at the 4 diagonal points of each tile, only where hash > 0.25.
    for (int j = -1; j <= 1; j++) {
        for (int i = -1; i <= 1; i++) {
            vec2 tc = c + vec2(float(i), float(j));
            if (abs(tc.x) + abs(tc.y) > 3.5) continue;
            vec2 tf = g - tc;
            if (abs(tf.x) > 0.75 || abs(tf.y) > 0.75) continue;
            for (int k = 0; k < 4; k++) {
                vec2 corner = (k == 0) ? vec2(0.25, 0.25) : (k == 1) ? vec2(-0.25, 0.25) : (k == 2) ? vec2(0.25, -0.25) : vec2(-0.25, -0.25);
                vec2 lq = tf - corner;
                if (abs(lq.x) > 0.35 || abs(lq.y) > 0.35) continue;
                vec2 hh = hash22(tc * 4.0 + corner * 7.0 + vec2(u_seed * 3.0, 1.0));
                if (hh.x < 0.25) continue;
                float L = mix(0.20, 0.27, hh.y);
                float W = 0.085;
                float turn = (hh.x - 0.25) / 0.75 * 0.5236 + 0.3491;
                vec2 dir = normalize(corner);
                vec2 ldir = rot2(dir, turn);
                vec2 lperp = vec2(-ldir.y, ldir.x);
                vec2 lr = vec2(dot(lq, lperp), dot(lq, ldir));
                float ld = vesica(lr, L, W);
                float leafMask = smoothstep(pxL * 1.2, -pxL * 1.2, ld);
                if (leafMask > 0.0) {
                    float rib = exp(-abs(lr.x) * 90.0) * smoothstep(L, 0.0, abs(lr.y));
                    float sideRib = 0.0;
                    for (int sr = 1; sr <= 4; sr++) {
                        float off = float(sr) * 0.045;
                        sideRib += exp(-abs(abs(lr.x) - off) * 110.0) * smoothstep(L * (1.0 - float(sr) * 0.18), 0.0, abs(lr.y));
                    }
                    sideRib *= 0.22;
                    vec3 leafCol = mix(vec3(0.070, 0.200, 0.080), vec3(0.16, 0.34, 0.12), hh.y);
                    vec2 ldirS = rot2(ldir, ang);
                    float litEdge = clamp(dot(ldirS, normalize(vec2(0.7, -0.7))), 0.0, 1.0);
                    leafCol = mix(leafCol, vec3(0.70, 0.45, 0.25) * 0.35, litEdge * 0.5);
                    col = mix(col, leafCol, leafMask * 0.85);
                    col += vec3(0.36, 0.60, 0.30) * (rib + sideRib) * leafMask * 0.30;
                    // tiny water drop on some leaves
                    if (hh.y > 0.7) {
                        vec2 dropPos = ldir * L * 0.4 + lperp * 0.02;
                        float dd = length(lq - dropPos);
                        float drop = smoothstep(0.012 + pxL, 0.012 - pxL, dd);
                        col += vec3(0.85, 0.95, 0.90) * drop * 0.35;
                        col -= vec3(0.10, 0.15, 0.10) * smoothstep(0.020 + pxL, 0.012, dd) * 0.25;
                    }
                }
            }
        }
    }

    // Buds growing from the outer loops: foot on the loop line, pointing outwards.
    for (int j = -1; j <= 1; j++) {
        for (int i = -1; i <= 1; i++) {
            vec2 tc = c + vec2(float(i), float(j));
            if (abs(tc.x) + abs(tc.y) > 3.5) continue;
            vec2 tf = g - tc;
            if (abs(tf.x) > 0.75 || abs(tf.y) > 0.75) continue;
            for (int d = 0; d < 4; d++) {
                vec2 nd = (d == 0) ? vec2(1.0, 0.0) : (d == 1) ? vec2(-1.0, 0.0) : (d == 2) ? vec2(0.0, 1.0) : vec2(0.0, -1.0);
                vec2 n2 = tc + nd;
                if (abs(n2.x) + abs(n2.y) <= 3.5) continue;
                vec2 m2 = (tc + n2) * 0.5;
                for (int k = 0; k < 4; k++) {
                    vec2 corner = (k == 0) ? vec2(0.25, 0.25) : (k == 1) ? vec2(-0.25, 0.25) : (k == 2) ? vec2(0.25, -0.25) : vec2(-0.25, -0.25);
                    vec2 hb = hash22(tc * 3.0 + corner * 5.0 + vec2(u_seed * 2.0, 7.0));
                    if (hb.x > 0.5) continue;
                    vec2 bq = tf - corner;
                    if (abs(bq.x) > 0.35 || abs(bq.y) > 0.35) continue;
                    vec2 outDir = normalize((tc + corner) - m2);
                    float ownAng = (hb.y - 0.5) * 0.5236;
                    vec2 bdir = rot2(outDir, ownAng);
                    vec2 bperp = vec2(-bdir.y, bdir.x);
                    float bu = dot(bq, bdir);
                    float bv = dot(bq, bperp);
                    // short thin stem from the vine (bu = 0) to the bud foot (bu = 0.05)
                    float stemMask = smoothstep(0.006 + pxL, 0.006 - pxL, abs(bv)) * smoothstep(-pxL, pxL, bu) * smoothstep(0.05 + pxL, 0.05 - pxL, bu);
                    col = mix(col, vec3(0.10, 0.26, 0.10), stemMask * 0.85);
                    // calyx: 3 small green points at the foot
                    float calMask = 0.0;
                    for (int s = 0; s < 3; s++) {
                        float sa = (float(s) - 1.0) * 0.45;
                        vec2 sdir = rot2(bdir, sa);
                        vec2 sperp = vec2(-sdir.y, sdir.x);
                        vec2 sq = bq - bdir * 0.05;
                        float su = dot(sq, sdir);
                        float sv = dot(sq, sperp);
                        float sd = vesica(vec2(sv, su - 0.025), 0.025, 0.010);
                        calMask = max(calMask, smoothstep(pxL * 1.2, -pxL * 1.2, sd));
                    }
                    col = mix(col, vec3(0.10, 0.28, 0.10), calMask * 0.85);
                    // slim drop: 0.20 long, 0.055 wide, widest at 60 %, pointed tip
                    float u = (bu - 0.05) / 0.20;
                    if (u > 0.0 && u < 1.0) {
                        float hw = 0.055 * sin(3.14159265 * pow(u, 1.357));
                        float bd = abs(bv) - hw;
                        float budMask = smoothstep(pxL * 1.2, -pxL * 1.2, bd);
                        if (budMask > 0.0) {
                            vec3 budCol = mix(vec3(0.86, 0.92, 0.80), vec3(0.93, 0.66, 0.70), smoothstep(0.0, 0.85, u));
                            float edge = smoothstep(0.0, 0.6, bv / max(hw, 1e-4)) * 0.35;
                            budCol += vec3(0.20, 0.18, 0.16) * edge;
                            col = mix(col, budCol, budMask * 0.90);
                        }
                    }
                }
            }
        }
    }

    // Jasmine flowers on each dot.
    if (isDot) {
        float r = length(f);
        float a = atan(f.y, f.x);
        float distC = length(c);
        float start = (distC / 3.0) * 26.0;
        float cycle = mod(t, 80.0);
        float open = 0.0;
        if (cycle >= start && cycle < start + 6.0) {
            open = easeOutBack(clamp((cycle - start) / 6.0, 0.0, 1.0));
        } else if (cycle >= start + 6.0 && cycle < 70.0) {
            float breathe = 0.02 * sin((cycle - start) * 0.8) * smoothstep(70.0, 64.0, cycle);
            open = 1.0 + breathe;
        } else if (cycle >= 70.0) {
            open = 1.0 - smoothstep(70.0, 80.0, cycle);
        }
        open = clamp(open, 0.0, 1.08);
        float R = mix(0.112, 0.3024, open);
        float rot = hash21(c + vec2(u_seed * 7.0, 3.0)) * 6.283 + t * 0.03;
        float nPetal = 5.0 + floor(hash21(c + vec2(11.0, 5.0)) * 3.0);
        float halfOpen = step(0.8, hash21(c + vec2(19.0, 23.0)));
        float petalMask = 0.0;
        float shadeAcc = 0.0;
        for (int k = 0; k < 7; k++) {
            if (float(k) >= nPetal) break;
            float ai = rot + float(k) * 6.2831853 / nPetal;
            vec2 pdir = vec2(cos(ai), sin(ai));
            float u = dot(f, pdir) / R;
            if (u < 0.0 || u > 1.0) continue;
            float v = dot(f, vec2(-pdir.y, pdir.x));
            float hwP = 0.060 * pow(sin(3.14159265 * pow(u, 0.62)), 0.8);
            float gap = 0.010;
            float pd = abs(v) - (hwP - gap);
            float pm = smoothstep(pxL * 1.2, -pxL * 1.2, pd) * smoothstep(1.0, 0.98, u);
            if (pm > 0.0) {
                float fold = exp(-abs(v) * 80.0) * 0.25;
                float tipBright = 0.55 + 0.40 * u;
                float baseCream = 1.0 - smoothstep(0.0, 0.35, u);
                vec3 pc = vec3(0.96, 0.95, 0.90) * tipBright * 1.22;
                pc = min(pc, vec3(0.93));
                pc = mix(pc, vec3(0.98, 0.92, 0.78), baseCream * 0.4);
                vec2 pdirS = rot2(pdir, ang);
                float warmSide = clamp(dot(pdirS, normalize(vec2(0.7, -0.7))), 0.0, 1.0);
                float coolSide = clamp(dot(pdirS, normalize(vec2(-0.7, 0.7))), 0.0, 1.0);
                pc = mix(pc, vec3(1.0, 0.80, 0.66), warmSide * 0.42);
                pc = mix(pc, vec3(0.80, 0.88, 0.95), coolSide * 0.25);
                pc *= 1.0 - fold;
                petalMask = max(petalMask, pm);
                shadeAcc += pm * (0.55 + 0.40 * u);
                col = mix(col, pc, pm * 0.92);
            }
        }
        // Heart: small yellow-green tube opening.
        float heart = smoothstep(0.035 + pxL, 0.035 - pxL, r);
        vec3 heartCol = vec3(0.80, 0.85, 0.40);
        col = mix(col, heartCol, heart * 0.9);
        // Soft shadow on leaves below.
        vec2 shOff = f - vec2(0.04, -0.05);
        float shadowF = exp(-dot(shOff, shOff) * 60.0) * 0.35;
        col *= 1.0 - shadowF * 0.5;
        // Very soft white bloom.
        float bloom = 0.14 * exp(-r * 8.0) * (1.0 + 0.25 * energy);
        col += vec3(0.96, 0.95, 0.90) * bloom * (0.4 + 0.6 * open);
    }

    // ---- FALLING DROPS ----
    for (int i = 0; i < 5; i++) {
        float fi = float(i);
        float period = 5.0 + fi * 1.7;
        float ph = fract(t / period + hash21(vec2(fi * 4.1, u_seed)));
        float dx = (hash21(vec2(fi * 2.7, 8.0)) - 0.5) * aspect * 0.9 + 0.25;
        float y = 0.55 - ph * 1.1;
        float streak = exp(-abs(p.x - dx) * 900.0) * smoothstep(0.02, 0.0, abs(p.y - y));
        col += vec3(0.55, 0.70, 0.65) * streak * 0.10 * smoothstep(0.0, 0.15, ph) * smoothstep(1.0, 0.8, ph);
    }

    // ---- HANGING DROPS AT LEAF TIPS ----
    for (int i = 0; i < 6; i++) {
        float fi = float(i);
        vec2 hp = hash22(vec2(fi * 5.3 + u_seed, fi * 2.9 + 3.0));
        vec2 dp = vec2(hp.x * aspect, hp.y * 0.8 - 0.3);
        float grow = fract(t / (4.0 + fi * 1.3) + hp.y);
        float rad = 0.008 * smoothstep(0.0, 0.8, grow);
        float dd = length(p - dp);
        float drop = smoothstep(rad + px, rad - px, dd);
        col += vec3(0.75, 0.90, 0.85) * drop * 0.30 * smoothstep(0.0, 0.2, grow);
        col -= vec3(0.10, 0.15, 0.10) * smoothstep(rad * 1.6 + px, rad, dd) * 0.20;
    }

    // ---- FINE MIST ----
    float mist = fbm(p * 2.5 + vec2(t * 0.02, t * 0.01) + u_seed);
    col += vec3(0.30, 0.40, 0.38) * mist * 0.05;

    // ---- FIREFLIES ----
    for (int i = 0; i < 6; i++) {
        float fi = float(i);
        vec2 hp = hash22(vec2(fi * 6.3 + u_seed * 2.0, fi * 1.9 + 5.0));
        vec2 ip = vec2(hp.x * aspect, hp.y);
        ip += vec2(sin(t * 0.11 + fi * 2.1), cos(t * 0.09 + fi * 1.3)) * 0.06;
        float id = length(p - ip);
        float blink = 0.5 + 0.5 * sin(t * 0.4 + fi * 2.7);
        float insect = exp(-id * 160.0) * 0.22 * blink;
        col += vec3(0.85, 0.90, 0.70) * insect;
    }

    // Side mask for the quieter text side.
    float side = mix(0.42, 1.0, smoothstep(-0.75, 0.45, p.x));
    col *= side;

    // Soft cursor glow.
    vec2 cuv = vec2(u_cursor.x, u_cursor.y);
    float cd = length((p - vec2((cuv.x - 0.5) * aspect, cuv.y - 0.5)) * vec2(1.0, 1.4));
    col += u_c1 * exp(-cd * 5.0) * 0.05;

    // Dither.
    col += (hash21(gl_FragCoord.xy + u_seed) - 0.5) / 255.0;
    fragColor = vec4(col, 1.0);
}
