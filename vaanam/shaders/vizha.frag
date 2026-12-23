// vizha.frag - festival street of Puhar at golden dusk: gate tower, sugarcane and plantain gates,
// thoranam swags, padi kolam on new sand, full pots, evening dust.
// u_time: slow sway, kolam sweep, dust; u_res: render size; u_energy: golden light +20%;
// u_c1/c2/c3/bg: theme colors; u_cursor: soft glow; u_seed: per-start variation;
// u_daytime/u_moonage: unused here.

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

float sdSegment(vec2 p, vec2 a, vec2 b) {
    vec2 pa = p - a;
    vec2 ba = b - a;
    float h = clamp(dot(pa, ba) / dot(ba, ba), 0.0, 1.0);
    return length(pa - ba * h);
}

float sdVesica(vec2 p, float L, float W) {
    // long axis along y, length L, width W
    float R = (L * L + W * W) / (4.0 * W);
    float d = sqrt(max(R * R - (W * 0.5) * (W * 0.5), 0.0));
    vec2 q = vec2(abs(p.x), abs(p.y));
    float a = length(q - vec2(d, 0.0));
    float b = length(q + vec2(d, 0.0));
    return max(a, b) - R;
}

float sdBox(vec2 p, vec2 b) {
    vec2 d = abs(p) - b;
    return length(max(d, 0.0)) + min(max(d.x, d.y), 0.0);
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
    float Lp = 0.5 * (r1 - r0);
    float R = (Lp * Lp + W * W) / (2.0 * W);
    float c = length(vec2(x, y + R - W)) - R;
    float d = abs(x) > Lp ? length(vec2(abs(x) - Lp, y)) : abs(c);
    return vec2(d, (c < 0.0 && abs(x) < Lp) ? 1.0 : 0.0);
}

// Flame at screen point lp relative to the lamp origin, size k, phase id, time t.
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

// Brass shading: dark edges, one bright stripe 0.25 from the right.
float brassShade(float nx) {
    float round = sqrt(max(1.0 - nx * nx, 0.0));
    float stripe = exp(-pow((nx - 0.5) / 0.25, 2.0));
    return 0.30 + 0.55 * round + 0.55 * stripe;
}

// Line mask with analytic pixel width.
float L(float d, float hw, float aw) {
    return smoothstep(hw + aw, max(hw - aw, 0.0), d) * min(1.0, hw / max(aw, 1e-6));
}

// Tall standing brass lamp (kuthu vilakku) at screen point lp relative to its foot.
void drawLamp(vec2 lp, float t, float energy, inout vec3 col) {
    // Five flames around the bowl rim: halo first, no box test, so it never ends in a rectangle.
    for (int i = 0; i < 5; i++) {
        float fi = float(i);
        float a = (fi - 2.0) * 0.55;
        vec2 fp = vec2(sin(a) * 0.030, 0.178 + cos(a) * 0.004);
        float kf = 0.65;
        vec2 flp = lp - fp + vec2(0.0205 * kf, 0.0100 * kf);
        float hd;
        float flick = 0.88 + 0.12 * (0.5 + 0.5 * sin(t * 1.3 + fi * 2.1));
        vec3 fc = flameAt(flp, kf, fi * 1.7, t, energy, 1.0, flick, hd);
        col += fc;
        col += vec3(1.0, 0.62, 0.24) * (0.35 * exp(-hd * 60.0) + 0.10 * exp(-hd * 14.0)) * flick;
    }
    if (lp.y < -0.01 || lp.y > 0.23 || abs(lp.x) > 0.06) return;
    // Foot: 3 stepped rings.
    float foot = 0.0;
    foot = max(foot, smoothstep(0.030, 0.028, length(vec2(lp.x, (lp.y - 0.004) * 2.5))));
    foot = max(foot, smoothstep(0.024, 0.022, length(vec2(lp.x, (lp.y - 0.010) * 2.5))));
    foot = max(foot, smoothstep(0.018, 0.016, length(vec2(lp.x, (lp.y - 0.016) * 2.5))));
    // Slim shaft.
    float shaft = smoothstep(0.0045, 0.0035, abs(lp.x)) * step(0.016, lp.y) * step(lp.y, 0.17);
    // 3 brass rings on the shaft: width 0.010, height 0.006.
    float rings = 0.0;
    rings = max(rings, smoothstep(0.0050, 0.0040, abs(lp.x)) * smoothstep(0.0030, 0.0020, abs(lp.y - 0.05)));
    rings = max(rings, smoothstep(0.0050, 0.0040, abs(lp.x)) * smoothstep(0.0030, 0.0020, abs(lp.y - 0.09)));
    rings = max(rings, smoothstep(0.0050, 0.0040, abs(lp.x)) * smoothstep(0.0030, 0.0020, abs(lp.y - 0.13)));
    // Round bowl at 0.17, a little deeper, with a bright rim.
    float bowl = smoothstep(0.036, 0.033, length(vec2(lp.x, (lp.y - 0.168) * 3.0)));
    float bowlRim = smoothstep(0.0045, 0.0020, abs(length(vec2(lp.x, (lp.y - 0.170) * 3.0)) - 0.036));
    // Slim brass finial spike with a small knob, lit from below.
    float cone = smoothstep(0.0075 * (1.0 - clamp((lp.y - 0.180) / 0.030, 0.0, 1.0)),
                            0.0060 * (1.0 - clamp((lp.y - 0.180) / 0.030, 0.0, 1.0)),
                            abs(lp.x)) * step(0.180, lp.y) * step(lp.y, 0.210);
    float knob = smoothstep(0.0065, 0.0045, length(lp - vec2(0.0, 0.184)));
    float body = max(max(foot, shaft), max(max(rings, bowl), max(cone, knob)));
    if (body > 0.0) {
        float hw = 0.030;
        if (lp.y > 0.016 && lp.y < 0.17) hw = 0.0045;
        else if (lp.y >= 0.17) hw = 0.036;
        float nx = clamp(lp.x / max(hw, 1e-4), -1.0, 1.0);
        float shade = brassShade(nx);
        vec3 brass = vec3(0.62, 0.40, 0.14) * shade;
        brass += vec3(1.0, 0.55, 0.20) * 0.20 * smoothstep(0.10, 0.21, lp.y);
        col = mix(col, brass, body);
    }
    // Bright rim of the bowl.
    col += vec3(1.0, 0.72, 0.34) * bowlRim * 0.55;
    // Finial lit from below by the flames.
    float finGlow = exp(-length(lp - vec2(0.0, 0.180)) * 90.0);
    col += vec3(1.0, 0.62, 0.24) * finGlow * 0.35;
}

// Small full pot (purna kumbham) at screen point q relative to its foot.
void drawPot(vec2 q, inout vec3 col) {
    if (q.y < -0.01 || q.y > 0.10 || abs(q.x) > 0.05) return;
    float hw = 0.0;
    if (q.y >= 0.0 && q.y <= 0.027) {
        float u = (q.y - 0.0135) / 0.0135;
        hw = 0.034 * sqrt(max(1.0 - u * u, 0.0));
    } else if (q.y > 0.027 && q.y <= 0.031) {
        hw = 0.010;
    } else if (q.y > 0.031 && q.y <= 0.036) {
        hw = 0.010 + 0.008 * (q.y - 0.031) / 0.005;
    }
    if (hw > 0.0 && abs(q.x) < hw) {
        float nx = q.x / hw;
        float shade = brassShade(nx);
        vec3 brass = vec3(0.62, 0.40, 0.14) * shade;
        col = mix(col, brass, smoothstep(hw, hw - 0.0015, abs(q.x)));
    }
    // 5 mango leaves standing out like a crown.
    for (int i = 0; i < 5; i++) {
        float fi = float(i) - 2.0;
        float ang = fi * 0.42;
        vec2 lp = q - vec2(0.0, 0.034);
        float ca = cos(ang);
        float sa = sin(ang);
        vec2 rq = vec2(lp.x * ca - lp.y * sa, lp.x * sa + lp.y * ca);
        rq.y -= 0.016;
        float dl = sdVesica(rq, 0.032, 0.011);
        float leaf = smoothstep(0.0012, -0.0012, dl);
        vec3 lc = vec3(0.16, 0.30, 0.10);
        lc += vec3(0.45, 0.30, 0.12) * exp(-abs(dl) * 80.0) * 0.25;
        col = mix(col, lc, leaf);
    }
    // Coconut half sunk between the leaves.
    vec2 cq = q - vec2(0.0, 0.040);
    float coco = smoothstep(0.012, 0.010, length(cq * vec2(1.0, 1.3)));
    col = mix(col, vec3(0.16, 0.09, 0.05), coco);
}

void main() {
    vec2 uv = gl_FragCoord.xy / u_res;
    float aspect = u_res.x / u_res.y;
    vec2 p = vec2((uv.x - 0.5) * aspect, uv.y - 0.5);
    p.x += 0.80 * u_side;                             // the picture moves aside for the side panel
    float t = u_time;
    float energy = clamp(u_energy, 0.0, 1.0);
    float px = 1.0 / u_res.y;
    float yh = 0.05;
    float H = 0.44;
    float vx = 0.36;

    // One smooth side mask: quieter text side on the left.
    float side = mix(0.42, 1.0, smoothstep(-0.75, 0.45, p.x));

    // ---- SKY ----
    vec3 col = vec3(0.0);
    if (p.y > yh - 0.02) {
        float sy = p.y;
        vec3 s0 = vec3(0.88, 0.44, 0.20);
        vec3 s1 = vec3(0.52, 0.21, 0.17);
        vec3 s2 = vec3(0.23, 0.095, 0.150);
        vec3 s3 = vec3(0.075, 0.038, 0.085);
        vec3 sky = mix(s0, s1, smoothstep(0.05, 0.14, sy));
        sky = mix(sky, s2, smoothstep(0.14, 0.30, sy));
        sky = mix(sky, s3, smoothstep(0.30, 0.50, sy));
        // Left third 50% darker.
        float leftDark = mix(0.5, 1.0, smoothstep(-0.55, 0.10, p.x));
        sky *= leftDark;
        // Soft haze near the horizon.
        float haze = exp(-max(sy - yh, 0.0) * 14.0);
        sky += vec3(0.35, 0.16, 0.08) * haze * 0.25;
        col = sky;
    }

    // ---- GROUND ----
    float z = 1.0;
    vec2 w = vec2(0.0);
    float light = 0.0;
    if (p.y < yh) {
        z = H / max(yh - p.y, 0.001);
        w = vec2((p.x - vx) * z, z);
        // Lamp light on the sand: two foot places in w coordinates.
        vec2 wl1 = vec2(-0.5657, 1.2571);
        vec2 wl2 = vec2(0.4274, 1.2571);
        light = 0.05 / (dot(w - wl1, w - wl1) + 0.05)
              + 0.05 / (dot(w - wl2, w - wl2) + 0.05);
        light = clamp(light, 0.0, 1.0);
        vec3 base = vec3(0.150, 0.085, 0.055) * side * (0.82 + 0.30 * fbm(w * 2.5));
        vec3 mirror = vec3(0.95, 0.42, 0.16) * 0.30 * exp(-(0.05 - p.y) * 9.0) * side;
        vec3 sandCol = base + mirror + vec3(1.0, 0.60, 0.28) * light * 0.30;
        // Fine grain +-6 %.
        sandCol *= 0.94 + 0.12 * hash21(gl_FragCoord.xy + u_seed * 3.0);
        // Lower edge of the picture.
        float low = smoothstep(-0.30, -0.50, p.y);
        sandCol = mix(sandCol, vec3(0.055, 0.034, 0.026), low * 0.85);
        // Lower left a little lighter.
        sandCol *= 1.0 + 0.30 * smoothstep(0.10, -0.55, p.x) * smoothstep(-0.05, -0.35, p.y);
        // Lower half of the street 40 % lighter.
        sandCol *= 1.0 + 0.40 * smoothstep(0.0, -0.25, p.y);
        col = sandCol;
    }

    // ---- GATE TOWER ----
    {
        vec2 tp = p - vec2(vx, yh);
        float th = 0.26;
        float ty = tp.y / th;
        if (ty > -0.02 && ty < 1.08 && abs(tp.x) < 0.14) {
            float storey = floor(clamp(ty, 0.0, 0.999) * 6.0);
            float sy = fract(clamp(ty, 0.0, 0.999) * 6.0);
            float hw = mix(0.085, 0.040, clamp(ty, 0.0, 1.0));
            hw += 0.006 * (1.0 - smoothstep(0.0, 0.18, sy));
            // Rounded top.
            float topRound = smoothstep(1.0, 0.94, ty);
            float dx = abs(tp.x);
            float dTower = max(dx - hw, max(-tp.y, tp.y - th));
            float edge = smoothstep(px * 1.2, -px * 1.2, dTower);
            // Finials: 5 small spikes on top.
            float fin = 0.0;
            for (int i = 0; i < 5; i++) {
                float fi = float(i) - 2.0;
                float fx = fi * 0.016;
                float fh = 0.020 - abs(fi) * 0.002;
                float dF = sdBox(vec2(tp.x - fx, tp.y - th - fh * 0.5), vec2(0.0035, fh * 0.5));
                fin = max(fin, smoothstep(px * 1.2, -px * 1.2, dF));
            }
            float sil = max(edge * topRound, fin);
            vec3 silCol = vec3(0.095, 0.040, 0.050);
            // Warm rim on the right side.
            float rim = exp(-max(dx - hw, 0.0) * 90.0) * smoothstep(-0.02, 0.02, tp.x) * 0.35;
            silCol += vec3(0.55, 0.25, 0.10) * rim;
            col = mix(col, silCol, sil);
            // Tiny warm windows, 3 to 5 per storey.
            if (ty > 0.02 && ty < 0.98) {
                float cols = 5.0;
                float cx = (tp.x / hw) * 0.5 + 0.5;
                float cell = floor(cx * cols);
                float fx = fract(cx * cols) - 0.5;
                float fy = fract(sy * 3.0) - 0.5;
                float on = step(0.35, hash21(vec2(cell + storey * 7.0, storey + 3.0)));
                float win = smoothstep(0.22, 0.10, abs(fx)) * smoothstep(0.28, 0.12, abs(fy));
                win *= on * step(0.0, cx) * step(cx, 1.0);
                col += vec3(1.0, 0.68, 0.30) * win * 0.75 * edge;
            }
        }
        // Lower houses beside the tower: flat boxes with pitched tile roofs.
        for (int i = 0; i < 4; i++) {
            float fi = float(i);
            float hx = (i < 2) ? (0.18 + fi * 0.07) : (0.46 + (fi - 2.0) * 0.07);
            float hw = 0.045 + 0.015 * hash21(vec2(fi, 4.0));
            float hh = 0.055 + 0.030 * hash21(vec2(fi, 9.0));
            vec2 hp = p - vec2(hx, yh);
            if (abs(hp.x) > hw + 0.02 || hp.y < -0.01 || hp.y > hh + 0.04) continue;
            float dH = sdBox(hp - vec2(0.0, hh * 0.5), vec2(hw, hh * 0.5));
            float house = smoothstep(px * 1.2, -px * 1.2, dH);
            vec3 hc = vec3(0.080, 0.036, 0.045);
            col = mix(col, hc, house * 0.9);
            // Pitched tile roof.
            float roofH = 0.025;
            float ry = hp.y - hh;
            if (ry > 0.0 && ry < roofH) {
                float rw = hw * (1.0 - ry / roofH);
                float roof = smoothstep(px * 1.2, -px * 1.2, abs(hp.x) - rw);
                float tile = 0.5 + 0.5 * sin(hp.x * 220.0 + ry * 40.0);
                vec3 rc = vec3(0.070, 0.030, 0.020) * (0.6 + 0.4 * tile);
                rc += vec3(0.55, 0.25, 0.10) * exp(-abs(hp.x) * 60.0) * 0.15;
                col = mix(col, rc, roof);
            }
            // Small warm window.
            float wx = fract(hp.x * 18.0 + fi) - 0.5;
            float wy = fract(hp.y * 14.0) - 0.5;
            float ww = smoothstep(0.18, 0.06, abs(wx)) * smoothstep(0.22, 0.08, abs(wy));
            ww *= step(0.4, hash21(vec2(fi, 2.0))) * step(0.0, hp.y) * step(hp.y, hh);
            col += vec3(1.0, 0.62, 0.26) * ww * 0.55 * house;
        }
    }

    // ---- SUGARCANE AND PLANTAIN GATES ----
    for (int n = 0; n < 5; n++) {
        float fn = float(n);
        float zz = 1.0 + 0.8 * fn;
        float hgt = 0.52 / zz;
        float hw = 0.0045 / zz;
        float bx = vx + 0.60 / zz;
        for (int s = 0; s < 2; s++) {
            if (s == 1 && zz <= 1.7) continue;
            float baseX = (s == 0) ? bx : (vx - 0.52 / zz);
            float dir = (s == 0) ? -1.0 : 1.0;
            float dark = (s == 1) ? 0.5 : 1.0;
            float haze = smoothstep(1.0, 4.5, zz) * 0.65;
            // Bounding box for this cane group.
            if (abs(p.x - baseX) > 0.16 / zz || p.y < yh - 0.01 || p.y > yh + hgt + 0.14 / zz) continue;
            vec3 caneCol = vec3(0.16, 0.13, 0.07) * dark;
            caneCol = mix(caneCol, vec3(0.55, 0.30, 0.12), haze);
            // 3 stems.
            for (int k = 0; k < 3; k++) {
                float off = (float(k) - 1.0) * 0.012 / zz;
                float yy = clamp((p.y - yh) / hgt, 0.0, 1.0);
                float bend = dir * 0.020 / zz * yy * yy;
                float sx = baseX + off + bend;
                float dStem = abs(p.x - sx) - hw;
                float stem = smoothstep(px * 1.2, -px * 1.2, dStem);
                stem *= step(yh, p.y) * step(p.y, yh + hgt);
                float ky = fract((p.y - yh) / (0.035 / zz));
                float knot = smoothstep(0.18, 0.0, abs(ky - 0.5));
                vec3 sc = caneCol * (0.75 + 0.35 * knot);
                float rim = exp(-abs(dStem) * 120.0 * zz) * 0.35;
                sc += vec3(0.75, 0.38, 0.14) * rim * dark;
                col = mix(col, sc, stem * (1.0 - haze * 0.5));
            }
            // 7 long leaves at the top, bending down at the ends.
            vec2 top = vec2(baseX + dir * 0.020 / zz, yh + hgt);
            for (int l = 0; l < 7; l++) {
                float fl = float(l);
                float ang = (-0.9 + fl * 0.3) * dir;
                float len = 0.10 / zz;
                float wid = 0.010 / zz;
                vec2 q = p - top;
                float ca = cos(ang);
                float sa = sin(ang);
                vec2 rq = vec2(q.x * ca - q.y * sa, q.x * sa + q.y * ca);
                float u = clamp(rq.y / len, 0.0, 1.0);
                rq.x -= (0.045 / zz) * u * u * dir;
                float dl = sdVesica(vec2(rq.x, rq.y - len * 0.5), len, wid);
                float leaf = smoothstep(px * 1.2, -px * 1.2, dl);
                leaf *= step(0.0, rq.y) * step(rq.y, len);
                vec3 lc = vec3(0.20, 0.22, 0.08) * dark;
                lc = mix(lc, vec3(0.55, 0.35, 0.14), haze);
                lc += vec3(0.75, 0.45, 0.18) * exp(-abs(dl) * 90.0 * zz) * 0.25;
                col = mix(col, lc, leaf * (1.0 - haze * 0.6));
            }
        }
    }
    // One plantain between the canes on each side: 5 broad leaves from one point.
    for (int s = 0; s < 2; s++) {
        float zz = (s == 0) ? 1.4 : 2.2;
        float baseX = (s == 0) ? (vx + 0.60 / zz) : (vx - 0.52 / zz);
        float dir = (s == 0) ? -1.0 : 1.0;
        float dark = (s == 1) ? 0.5 : 1.0;
        float haze = smoothstep(1.0, 4.5, zz) * 0.65;
        float hgt = 0.52 / zz;
        vec2 top = vec2(baseX, yh + hgt * 0.85);
        if (abs(p.x - top.x) > 0.15 / zz || p.y < top.y - 0.02 || p.y > top.y + 0.14 / zz) continue;
        for (int l = 0; l < 5; l++) {
            float fl = float(l) - 2.0;
            float ang = fl * 0.45 * dir;
            float len = 0.13 / zz;
            float wid = 0.035 / zz;
            vec2 q = p - top;
            float ca = cos(ang);
            float sa = sin(ang);
            vec2 rq = vec2(q.x * ca - q.y * sa, q.x * sa + q.y * ca);
            float dl = sdVesica(vec2(rq.x, rq.y - len * 0.5), len, wid);
            // Torn edges.
            float tear = (vnoise(vec2(rq.y * 80.0 / zz, fl * 3.0)) - 0.5) * 0.004 / zz;
            dl += tear;
            float leaf = smoothstep(px * 1.2, -px * 1.2, dl);
            vec3 lc = vec3(0.10, 0.18, 0.07) * dark;
            lc = mix(lc, vec3(0.45, 0.30, 0.12), haze);
            // Middle rib.
            float rib = smoothstep(0.0015 / zz, 0.0, abs(rq.x)) * step(0.0, rq.y) * step(rq.y, len);
            lc += vec3(0.30, 0.35, 0.15) * rib * 0.5;
            lc += vec3(0.55, 0.30, 0.12) * exp(-abs(dl) * 70.0 * zz) * 0.20;
            col = mix(col, lc, leaf * (1.0 - haze * 0.6));
        }
    }

    // ---- THORANAM ----
    {
        float pts[5];
        pts[0] = 0.00;
        pts[1] = 0.22;
        pts[2] = 0.44;
        pts[3] = 0.66;
        pts[4] = 0.88;
        // 4 swags.
        for (int i = 0; i < 4; i++) {
            float x0 = pts[i];
            float x1 = pts[i + 1];
            float u = (p.x - x0) / (x1 - x0);
            if (u > -0.02 && u < 1.02) {
                float uc = clamp(u, 0.0, 1.0);
                float yc = 0.47 - 0.085 * (1.0 - pow(2.0 * uc - 1.0, 2.0));
                float slope = 0.34 * (2.0 * uc - 1.0) / (x1 - x0);
                float d = abs(p.y - yc) / sqrt(1.0 + slope * slope);
                // String.
                float str = smoothstep(0.0022 + px, 0.0022 - px, d);
                col += vec3(0.55, 0.38, 0.22) * str * 0.35;
                // Pearls every 0.014: only the two nearest to p.x.
                float n = floor((p.x - x0) / 0.014);
                for (int k = 0; k < 2; k++) {
                    float nn = n + float(k);
                    float pxp = x0 + nn * 0.014;
                    float uu = (pxp - x0) / (x1 - x0);
                    if (uu >= 0.0 && uu <= 1.0) {
                        float yp = 0.47 - 0.085 * (1.0 - pow(2.0 * uu - 1.0, 2.0));
                        vec2 pp = vec2(pxp, yp);
                        float dp = length(p - pp);
                        float pearl = smoothstep(0.0045 + px, 0.0045 - px, dp);
                        vec3 pc = vec3(1.0, 0.92, 0.82) * 0.65;
                        float hi = smoothstep(0.0018 + px, 0.0018 - px, length(p - pp - vec2(-0.0014, 0.0014)));
                        col += pc * pearl + vec3(1.0, 0.98, 0.92) * hi * 0.8;
                        col += vec3(1.0, 0.80, 0.55) * exp(-dp * 90.0) * 0.12;
                    }
                }
                // Mango leaves between the pearls every 0.028.
                float nl = floor((p.x - x0) / 0.028);
                for (int k = 0; k < 2; k++) {
                    float nn = nl + float(k);
                    float lxp = x0 + nn * 0.028;
                    float uu = (lxp - x0) / (x1 - x0);
                    if (uu >= 0.0 && uu <= 1.0) {
                        float yp = 0.47 - 0.085 * (1.0 - pow(2.0 * uu - 1.0, 2.0));
                        vec2 lp = p - vec2(lxp, yp - 0.015);
                        float dl = sdVesica(lp, 0.030, 0.009);
                        float leaf = smoothstep(px * 1.2, -px * 1.2, dl);
                        vec3 lc = vec3(0.09, 0.17, 0.07);
                        float rib = smoothstep(0.0012, 0.0, abs(lp.x)) * step(0.0, lp.y) * step(lp.y, 0.030);
                        lc += vec3(0.30, 0.35, 0.15) * rib * 0.5;
                        lc += vec3(0.35, 0.22, 0.08) * exp(-abs(dl) * 80.0) * 0.25;
                        col = mix(col, lc, leaf);
                    }
                }
            }
        }
        // Hanging strings and mango leaves at each point.
        for (int i = 0; i < 5; i++) {
            float xp = pts[i] + 0.004 * sin(t * 0.6 + float(i));
            float yp = 0.47;
            // 7 pearls.
            for (int k = 1; k <= 7; k++) {
                vec2 pp = vec2(xp, yp - float(k) * 0.014);
                float dp = length(p - pp);
                float pearl = smoothstep(0.0045 + px, 0.0045 - px, dp);
                float hi = smoothstep(0.0018 + px, 0.0018 - px, length(p - pp - vec2(-0.0014, 0.0014)));
                col += vec3(1.0, 0.92, 0.82) * 0.65 * pearl;
                col += vec3(1.0, 0.98, 0.92) * hi * 0.8;
                col += vec3(1.0, 0.80, 0.55) * exp(-dp * 90.0) * 0.10;
            }
            // Mango leaf: vesica 0.05 x 0.014, hanging down.
            vec2 lp = p - vec2(xp, yp - 0.098 - 0.025);
            float dl = sdVesica(lp, 0.050, 0.014);
            float leaf = smoothstep(px * 1.2, -px * 1.2, dl);
            vec3 lc = vec3(0.09, 0.17, 0.07);
            lc += vec3(0.35, 0.22, 0.08) * exp(-abs(dl) * 80.0) * 0.25;
            col = mix(col, lc, leaf);
        }
    }

    // ---- PADI KOLAM ----
    if (p.y < yh) {
        vec2 wc = vec2(-0.10, 1.68);
        float s = 0.335;
        float ang = 0.78539816;
        float ca = cos(ang);
        float sa = sin(ang);
        vec2 d = w - wc;
        vec2 h = vec2(d.x * ca - d.y * sa, d.x * sa + d.y * ca) / s;
        float b = max(abs(h.x), abs(h.y));
        float aw = 0.7 * (z + z * z / H) / (s * u_res.y);
        float hw = 0.012;
        float dLine = 1e9;
        // White lines at b = 1.00, 0.93, 0.80, 0.50, 0.44.
        float white = 0.0;
        white = max(white, L(abs(b - 1.00), hw, aw));
        white = max(white, L(abs(b - 0.93), hw, aw));
        white = max(white, L(abs(b - 0.80), hw, aw));
        white = max(white, L(abs(b - 0.50), hw, aw));
        white = max(white, L(abs(b - 0.44), hw, aw));
        dLine = min(dLine, abs(b - 1.00));
        dLine = min(dLine, abs(b - 0.93));
        dLine = min(dLine, abs(b - 0.80));
        dLine = min(dLine, abs(b - 0.50));
        dLine = min(dLine, abs(b - 0.44));
        // Corner loops: circles radius 0.10 at (+-1.09, +-1.09), only where b > 1.0.
        {
            vec2 ah = abs(h);
            float dc = abs(length(ah - vec2(1.09)) - 0.10);
            float mask = step(1.0, b);
            white = max(white, L(dc, hw, aw) * mask);
            dLine = min(dLine, mix(1e9, dc, mask));
            float dotD = length(ah - vec2(1.09));
            float dot = smoothstep(0.030 + aw, 0.030 - aw, dotD) * mask;
            col += u_c3 * dot * 0.75;
        }
        // Side half circles where b > 1.0.
        {
            vec2 q = (abs(h.x) > abs(h.y)) ? vec2(abs(h.x) - 1.0, h.y) : vec2(abs(h.y) - 1.0, h.x);
            float mask = step(1.0, b);
            float d1 = abs(length(q) - 0.20);
            float d2 = abs(length(q) - 0.13);
            float d3 = abs(length(vec2(q.x, abs(q.y) - 0.42)) - 0.12);
            white = max(white, L(d1, hw, aw) * mask);
            white = max(white, L(d2, hw, aw) * mask);
            white = max(white, L(d3, hw, aw) * mask);
            dLine = min(dLine, mix(1e9, min(d1, min(d2, d3)), mask));
        }
        // Between b = 0.50 and 0.80: a row of small rings every 0.20 along the sides.
        {
            float along = (abs(h.x) > abs(h.y)) ? h.y : h.x;
            float cell = round(along / 0.20);
            float a1 = along - cell * 0.20;
            float mask = step(0.50, b) * step(b, 0.80) * step(abs(cell), 2.0);
            float dr = abs(length(vec2(b - 0.65, a1)) - 0.055);
            white = max(white, L(dr, hw, aw) * mask);
            dLine = min(dLine, mix(1e9, dr, mask));
            float dotD = length(vec2(b - 0.65, a1));
            float dot = smoothstep(0.018 + aw, 0.018 - aw, dotD) * mask;
            col += u_c3 * dot * 0.75;
        }
        // Middle: lotus of 8 petals, front and behind, plus circle 0.05.
        {
            vec2 p1 = petal(h, 8.0, 0.05, 0.38, 0.085, 0.0);
            vec2 p2 = petal(h, 8.0, 0.12, 0.40, 0.06, 0.3927);
            float dl = p1.x;
            if (p1.y < 0.5) dl = min(dl, p2.x);
            dl = min(dl, abs(length(h) - 0.05));
            white = max(white, L(dl, hw, aw));
            dLine = min(dLine, dl);
        }
        // Red (kaavi) bands where b in 0.93..1.00 and 0.44..0.50, under the white lines.
        float redBand = smoothstep(0.93 - aw, 0.93 + aw, b) * smoothstep(1.00 + aw, 1.00 - aw, b);
        redBand += smoothstep(0.44 - aw, 0.44 + aw, b) * smoothstep(0.50 + aw, 0.50 - aw, b);
        col = mix(col, vec3(0.52, 0.09, 0.06) * (0.55 + 0.6 * light), clamp(redBand, 0.0, 1.0) * 0.85);
        // White lines: clear and bright.
        vec3 whiteCol = vec3(0.98, 0.90, 0.80) * (0.62 + 0.45 * light);
        col += whiteCol * white;
        // Faint warm glow around the figure.
        col += vec3(1.0, 0.60, 0.30) * 0.05 * exp(-dLine * 14.0);
    }

    // ---- LAMPS AND FULL POTS ----
    // Two tall standing brass lamps at the screen places (-0.09, -0.30) and (0.70, -0.30).
    drawLamp(p - vec2(-0.09, -0.30), t, energy, col);
    drawLamp(p - vec2(0.70, -0.30), t, energy, col);
    // Beside each lamp a small full pot (purna kumbham), on the outer side.
    drawPot(p - vec2(-0.14, -0.30), col);
    drawPot(p - vec2(0.75, -0.30), col);

    // ---- EVENING DUST ----
    for (int i = 0; i < 15; i++) {
        float fi = float(i);
        vec2 mp = hash22(vec2(fi * 3.7 + u_seed * 5.0, fi * 1.3));
        mp = mp * vec2(aspect, 1.0) - vec2(aspect * 0.5, 0.5);
        mp += vec2(sin(t * 0.05 + fi), cos(t * 0.04 + fi * 2.0)) * 0.04;
        float md = length(p - mp);
        float m = exp(-md * 140.0) * 0.22 * (0.5 + 0.5 * sin(t * 0.3 + fi * 1.7));
        col += vec3(1.0, 0.72, 0.35) * m * (0.8 + 0.2 * energy);
    }

    // Haze near the tower.
    {
        vec2 hd = p - vec2(vx, yh + 0.10);
        col += vec3(0.55, 0.28, 0.12) * exp(-dot(hd, hd) * 18.0) * 0.18;
    }

    // Side mask for the text area.
    col *= side;

    // Soft cursor glow.
    vec2 cuv = vec2(u_cursor.x, u_cursor.y);
    float cd = length((p - vec2((cuv.x - 0.5) * aspect, cuv.y - 0.5)) * vec2(1.0, 1.4));
    col += u_c1 * exp(-cd * 5.0) * 0.05;

    // Dither.
    col += (hash21(gl_FragCoord.xy + u_seed) - 0.5) / 255.0;
    fragColor = vec4(col, 1.0);
}
