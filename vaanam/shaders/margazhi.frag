// margazhi.frag - before dawn in Margazhi: one old Tamil house, lamps lit, kolam on the wet street.
// Source: poem of Margazhi (Venus risen, Jupiter low in the west); kolam 41-dot square lattice.
// u_time: mist drift, flame sway, 40 s east breath; u_res: render size; u_energy: lamp light;
// u_c1/c2/c3/bg: theme colors; u_cursor: soft glow at the text cursor; u_seed: per-start variation.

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

// Closed side rule for the square kolam: closed when |m.x| + |m.y| is 2.5.
float gateClosed(vec2 m) {
    float a = abs(m.x);
    float b = abs(m.y);
    return (abs(a + b - 2.5) < 0.1) ? 1.0 : 0.0;
}

// Distance to the strand in the tile centered at c, for lattice point g.
float tileDistAt(vec2 g, vec2 c) {
    vec2 f = g - c;
    vec2 fc = clamp(f, vec2(-0.5), vec2(0.5));
    float extra = length(f - fc);
    vec2 q = abs(fc);
    bool horiz = q.x > q.y;
    vec2 n = c + (horiz ? vec2(sign(fc.x), 0.0) : vec2(0.0, sign(fc.y)));
    bool insideN = abs(n.x) + abs(n.y) <= 4.5;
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

// Distance to the kolam line, including halo outside the 41 dots.
float kolamDist(vec2 g) {
    vec2 c = floor(g + 0.5);
    bool isDot = abs(c.x) + abs(c.y) <= 4.5;
    float d = 1e9;
    if (isDot) {
        d = tileDistAt(g, c);
    }
    for (int i = 0; i < 4; i++) {
        vec2 off = (i == 0) ? vec2(1.0, 0.0) : (i == 1) ? vec2(-1.0, 0.0) : (i == 2) ? vec2(0.0, 1.0) : vec2(0.0, -1.0);
        vec2 nc = c + off;
        if (abs(nc.x) + abs(nc.y) <= 4.5) {
            d = min(d, tileDistAt(g, nc));
        }
    }
    return d;
}

// Pumpkin flower: five broad petals with pointed tips, radius R in lattice units.
float flowerShape(vec2 q, float R) {
    float r = length(q);
    float a = atan(q.y, q.x);
    float petal = R * (0.50 + 0.50 * pow(abs(cos(2.5 * a)), 0.7));
    return smoothstep(petal + 0.02, petal - 0.02, r);
}

// Soft box: 1.2 px edge.
float softBox(float x, float lo, float hi, float px) {
    return smoothstep(lo - px, lo + px, x) * smoothstep(hi + px, hi - px, x);
}

// Smooth row light along the plinth lamps, soft ends inside the house width,
// plus the two niches and the door slit as points. No nearest-two loop.
float rowLight(vec2 q) {
    float lampY = -0.052;
    float inX = smoothstep(0.02, 0.12, q.x) * smoothstep(0.78, 0.68, q.x);
    float row = 0.55 * exp(-abs(q.y - lampY) * 9.0) * inX;
    vec2 n1 = q - vec2(0.320, 0.075);
    vec2 n2 = q - vec2(0.490, 0.075);
    vec2 dr = q - vec2(0.405, 0.0675);
    row += 0.5 * 0.0030 / (dot(n1, n1) + 0.0030);
    row += 0.5 * 0.0030 / (dot(n2, n2) + 0.0030);
    row += 0.5 * 0.0030 / (dot(dr, dr) + 0.0030);
    return clamp(row, 0.0, 1.2);
}

// Vesica leaf: length len, width wid, centered at q.
float leafShape(vec2 q, float len, float wid) {
    float ty = clamp(q.y / (len * 0.5), -1.0, 1.0);
    float halfW = wid * 0.5 * sqrt(max(1.0 - ty * ty, 0.0));
    return smoothstep(halfW + 0.0008, halfW - 0.0008, abs(q.x)) * smoothstep(1.0, 0.9, abs(ty));
}

// True flame profile: height 0.017, half width 0.0030.
float flameShape(vec2 q, float sway) {
    float ty = clamp(q.y / 0.017, 0.0, 1.0);
    float fw = 0.0030 * 2.05 * pow(ty, 0.42) * pow(1.0 - ty, 0.85);
    float dx = abs(q.x - sway * ty * ty);
    return smoothstep(fw + 0.0006, fw - 0.0006, dx) * smoothstep(0.0, 0.001, ty) * smoothstep(1.0, 0.98, ty);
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

// Whole lamp (bowl, rim, oil, spout, wick, flame) at screen point lp relative to the
// lamp origin, size k, phase id, time t. Adds to col.
void lamp(vec2 lp, float k, float phase, float t, float energy, float lit, float flick, inout vec3 col) {
    vec2 shq = vec2(lp.x / (0.026 * k), (lp.y + 0.001 * k) / (0.008 * k));
    float sh = smoothstep(1.0, 0.6, length(shq));
    col *= (1.0 - 0.55 * sh);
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
    vec2 rq = vec2(lp.x / (0.0200 * k), (lp.y - rimY) / (0.0062 * k));
    float rr = length(rq);
    float ring = smoothstep(0.0016 * k / (0.0200 * k) + 0.08, 0.0016 * k / (0.0200 * k) - 0.08, abs(rr - 1.0));
    float front = smoothstep(-0.5, 0.5, -lp.y / (0.0062 * k));
    vec3 rimCol = vec3(0.62, 0.29, 0.15) * (0.7 + 0.5 * front) * (0.9 + 0.2 * flick);
    col = mix(col, rimCol, ring * 0.9);
    if (rr < 0.95) {
        vec3 oil = vec3(0.30, 0.15, 0.04);
        float spot = exp(-dot(vec2((lp.x - 0.004 * k) / (0.006 * k), (lp.y - rimY) / (0.003 * k)), vec2((lp.x - 0.004 * k) / (0.006 * k), (lp.y - rimY) / (0.003 * k))));
        oil += vec3(1.0, 0.75, 0.35) * spot * 0.9 * (0.8 + 0.2 * flick);
        col = mix(col, oil, smoothstep(0.95, 0.85, rr));
    }
    vec2 sq = vec2((lp.x - 0.0195 * k) / (0.006 * k), (lp.y - 0.0088 * k) / (0.0032 * k));
    float spout = smoothstep(1.0, 0.8, length(sq));
    col = mix(col, vec3(0.50, 0.22, 0.11), spout * 0.9);
    vec2 wq = vec2((lp.x - 0.014 * k) / (0.006 * k), (lp.y - 0.0095 * k) / (0.0012 * k));
    float wick = smoothstep(1.0, 0.7, length(wq));
    col = mix(col, vec3(0.08, 0.05, 0.03), wick * 0.8);
    float tipGlow = exp(-length(lp - vec2(0.0205 * k, 0.0100 * k)) * 300.0 / k);
    col += vec3(1.0, 0.35, 0.1) * tipGlow * 0.8 * lit * flick;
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

    // ---- SKY ----
    vec3 col = u_bg;
    if (p.y > 0.00) {
        vec3 s0 = vec3(0.215, 0.200, 0.300);
        vec3 s1 = vec3(0.115, 0.140, 0.250);
        vec3 s2 = vec3(0.050, 0.074, 0.160);
        vec3 s3 = vec3(0.018, 0.028, 0.074);
        vec3 sky = s0;
        if (p.y < 0.16) {
            sky = mix(s0, s1, p.y / 0.16);
        } else if (p.y < 0.30) {
            sky = mix(s1, s2, (p.y - 0.16) / 0.14);
        } else {
            sky = mix(s2, s3, clamp((p.y - 0.30) / 0.20, 0.0, 1.0));
        }
        // First light in the east, stronger behind the roof. Only in the sky.
        float east = exp(-pow((p.x - 0.70) / 0.35, 2.0)) * exp(-max(p.y - 0.10, 0.0) * 5.0) * smoothstep(-0.06, 0.02, p.y);
        sky += vec3(0.42, 0.22, 0.20) * east;
        // 70 sharp stars, 1 to 1.5 px, fewer toward the east.
        for (int i = 0; i < 70; i++) {
            float fi = float(i);
            vec2 sp = hash22(vec2(fi * 7.3 + u_seed * 3.0, fi * 2.1 + 1.7));
            sp = vec2(sp.x * aspect - aspect * 0.5, sp.y * 0.50 + 0.02);
            float eastFade = 1.0 - smoothstep(0.20, 0.75, sp.x);
            float sd = length(p - sp);
            float star = smoothstep(0.8 * px + px, 0.8 * px - px, sd) * 0.55 * eastFade * (0.5 + 0.5 * sin(t * 0.15 + fi * 1.9));
            sky += vec3(0.75, 0.82, 1.0) * star;
        }
        // Venus at (0.12, 0.395): brighter core, smaller halo.
        vec2 vp = vec2(0.12, 0.395);
        vec2 vd = p - vp;
        float vr = length(vd);
        float venus = smoothstep(0.0028 + px, 0.0028 - px, vr);
        float vcross = exp(-abs(vd.x) * 180.0) * exp(-abs(vd.y) * 40.0) + exp(-abs(vd.y) * 180.0) * exp(-abs(vd.x) * 40.0);
        float vhalo = exp(-vr * 40.0) * 0.5;
        sky += vec3(1.0, 0.98, 0.92) * (venus * 1.4 + vcross * 0.10 + vhalo);
        // Jupiter low in the west, going down: small, cream, dim.
        vec2 jp = vec2(-0.70, 0.06);
        vec2 jd = p - jp;
        float jr = length(jd);
        float jupiter = smoothstep(0.0022 + px, 0.0022 - px, jr);
        float jhalo = exp(-jr * 40.0) * 0.12;
        sky += vec3(0.95, 0.88, 0.72) * (jupiter * 0.55 + jhalo);
        // Tone curve on the sky before any lamp or kolam light.
        sky = sky / (1.0 + sky * 1.2);
        col = sky;
    } else {
        // ---- STREET ----
        float yh = 0.02;
        float H = 0.40;
        float z = H / max(yh - p.y, 0.001);
        vec2 w = vec2(p.x * z, z);
        float L = rowLight(p);
        float earth = 0.8 + 0.4 * fbm(w * 2.5);
        vec3 ground = vec3(0.105, 0.082, 0.074) * (0.54 + 1.215 * L) * earth;
        // Sky sheen.
        float sheen = exp(-max(yh - p.y, 0.0) * 4.0) * 0.135;
        ground += vec3(0.030, 0.036, 0.058) * sheen;
        // Puddle-like wet spots mirror lamps and sky more.
        float wet = smoothstep(0.55, 0.70, fbm(w * 1.7 + u_seed));
        ground = mix(ground, ground * 1.6 + vec3(0.030, 0.036, 0.058) * 0.8, wet * 0.5);
        // Soft mirror of the lamps: long vertical shine under each real lamp only.
        float i0 = clamp(floor((p.x - 0.08) / 0.052), 0.0, 13.0);
        for (int k = 0; k < 2; k++) {
            float fi = i0 + float(k);
            if (fi > 13.0) continue;
            float lx = 0.08 + fi * 0.052;
            if (lx > 0.78) continue;
            if (abs(lx - 0.45) < 0.06) continue;
            float dx = p.x - lx;
            float shine = exp(-pow(dx / 0.012, 2.0)) * exp(-(-0.06 - p.y) * 9.0) * 0.16;
            ground += u_c1 * shine;
        }
        // Blue dawn mirror at the left side.
        float dawn = smoothstep(0.10, -0.30, p.x) * 0.3375;
        ground += vec3(0.030, 0.036, 0.058) * dawn;
        ground = ground / (1.0 + ground * 1.2);
        col = ground;
    }

    // ---- TREES ----
    // Far tree line at the left, very low contrast.
    if (p.x < 0.05 && p.y > 0.02 && p.y < 0.09) {
        float tl = fbm(vec2(p.x * 8.0 + u_seed, p.y * 20.0));
        float mask = smoothstep(0.02, 0.04, p.y) * smoothstep(0.09, 0.07, p.y) * smoothstep(0.05, -0.02, p.x);
        col = mix(col, vec3(0.055, 0.072, 0.120), tl * mask * 0.35);
    }
    // Two coconut palms at x = 0.02 and x = -0.14.
    for (int i = 0; i < 2; i++) {
        float fi = float(i);
        float tx = (i == 0) ? 0.02 : -0.14;
        float crownY = (i == 0) ? 0.30 : 0.22;
        vec2 tp = p - vec2(tx, 0.0);
        if (abs(tp.x) < 0.16 && tp.y > -0.02 && tp.y < crownY + 0.14) {
            // Curved trunk.
            float curve = 0.03 * sin(tp.y * 6.0 + fi * 1.3);
            float trunk = exp(-pow((tp.x - curve) / 0.007, 2.0)) * smoothstep(0.0, 0.02, tp.y) * smoothstep(crownY, crownY - 0.02, tp.y);
            col = mix(col, vec3(0.040, 0.050, 0.085), trunk * 0.85);
            // Crown: 13 fronds as arcs, 7 segments each, with hanging leaflets.
            vec2 cp = p - vec2(tx + 0.03 * sin(crownY * 6.0 + fi * 1.3), crownY);
            float cr = length(cp);
            if (cr < 0.16) {
                float ca = atan(cp.y, cp.x);
                float frond = 0.0;
                for (int j = 0; j < 13; j++) {
                    float fj = float(j);
                    float fa = fj * 0.4833 + fi * 0.7;
                    float arc = abs(ca - fa);
                    arc = min(arc, 6.2831853 - arc);
                    float len = 0.13 * (0.7 + 0.3 * sin(fj * 2.1));
                    float u = clamp(cr / len, 0.0, 1.0);
                    float droop = 0.04 * u * u;
                    float d = abs(arc) * cr;
                    float thick = 0.0040 * (1.0 - 0.6 * u);
                    float leaf = smoothstep(thick + 0.001, thick - 0.001, d) * smoothstep(1.0, 0.85, u) * smoothstep(0.0, 0.05, u);
                    // Leaflets: comb along the arc parameter u.
                    float comb = 0.0;
                    for (int k = 0; k < 24; k++) {
                        float fk = float(k);
                        float uk = (fk + 0.5) / 24.0;
                        float llen = 0.020 * sin(3.1416 * min(uk + 0.1, 1.0));
                        float lx = (uk - u) * len;
                        float ly = d - llen;
                        float lmask = smoothstep(0.0015, 0.0005, abs(lx)) * smoothstep(llen + 0.001, llen - 0.001, abs(d)) * smoothstep(0.0, 0.002, d);
                        comb = max(comb, lmask);
                    }
                    frond = max(frond, max(leaf, comb * 0.7));
                }
                col = mix(col, vec3(0.040, 0.050, 0.085), frond * 0.85);
            }
        }
    }
    // ---- HOUSE ----
    // Raised veranda (thinnai): plinth from p.y = -0.060 to 0.000.
    if (p.x > -0.015 && p.x < 0.765 && p.y > -0.062 && p.y < 0.002) {
        float inX = softBox(p.x, -0.015, 0.765, px);
        float inY = softBox(p.y, -0.060, 0.000, px);
        float plinth = inX * inY;
        // Vertical red and white stripes, width 0.022.
        float stripe = step(0.5, fract((p.x + 0.015) / 0.022));
        vec3 red = vec3(0.30, 0.085, 0.060);
        vec3 white = vec3(0.42, 0.40, 0.38);
        vec3 stripeCol = mix(red, white, stripe);
        float L = rowLight(p);
        stripeCol *= (0.30 + 1.1 * L * 1.25);
        col = mix(col, stripeCol, plinth * 0.95);
        // Top edge lighter.
        float topEdge = exp(-abs(p.y - 0.000) * 300.0) * inX;
        col += vec3(0.10, 0.09, 0.08) * topEdge * 0.5;
    }
    // Three stone steps in front of the door (x 0.39..0.51), each 0.018 high, lower wider.
    for (int i = 0; i < 3; i++) {
        float fi = float(i);
        float y0 = -0.060 - fi * 0.018;
        float y1 = y0 + 0.018;
        float halfW = 0.06 + fi * 0.012;
        float inX = softBox(p.x, 0.405 - halfW, 0.405 + halfW, px);
        float inY = softBox(p.y, y0, y1, px);
        float stepMask = inX * inY;
        float L = rowLight(p);
        vec3 stepCol = vec3(0.16, 0.15, 0.14) * (0.4 + 0.6 * L);
        col = mix(col, stepCol, stepMask * 0.95);
    }

    // Back wall of the veranda, p.y 0.000 to 0.170.
    if (p.x > -0.015 && p.x < 0.765 && p.y > 0.000 && p.y < 0.172) {
        float inX = softBox(p.x, -0.015, 0.765, px);
        float inY = softBox(p.y, 0.000, 0.170, px);
        float wall = inX * inY;
        float L = rowLight(p);
        vec3 wallCol = vec3(0.30, 0.27, 0.27) * (0.35 + L * vec3(1.25, 0.85, 0.48) * 1.6);
        col = mix(col, wallCol, wall * 0.95);
        // Wooden double door at x 0.385..0.475, height 0.135.
        float doorX = softBox(p.x, 0.340, 0.430, px);
        float doorY = softBox(p.y, 0.000, 0.135, px);
        float door = doorX * doorY;
        vec3 doorCol = vec3(0.105, 0.055, 0.032) * (0.4 + 0.6 * L);
        // 2 x 3 carved fields.
        vec2 dp = vec2(p.x - 0.340, p.y);
        vec2 fp = vec2(fract(dp.x / 0.045), fract(dp.y / 0.045));
        float field = smoothstep(0.08, 0.12, fp.x) * smoothstep(0.92, 0.88, fp.x) * smoothstep(0.08, 0.12, fp.y) * smoothstep(0.92, 0.88, fp.y);
        float edge = smoothstep(0.04, 0.08, fp.x) * smoothstep(0.96, 0.92, fp.x) * smoothstep(0.04, 0.08, fp.y) * smoothstep(0.96, 0.92, fp.y) - field;
        doorCol *= 0.75 + 0.25 * field;
        doorCol += vec3(0.35, 0.22, 0.10) * edge * 0.4;
        col = mix(col, doorCol, door * 0.95);
        // Brass knobs.
        vec2 k1 = p - vec2(0.370, 0.0675);
        vec2 k2 = p - vec2(0.400, 0.0675);
        float knob = smoothstep(0.004 + px, 0.004 - px, length(k1)) + smoothstep(0.004 + px, 0.004 - px, length(k2));
        col = mix(col, vec3(0.75, 0.55, 0.20), knob * door * 0.9);
        // Carved frame: light edge.
        float frame = exp(-abs(p.x - 0.340) * 400.0) + exp(-abs(p.x - 0.430) * 400.0) + exp(-abs(p.y - 0.135) * 400.0);
        col += vec3(0.45, 0.30, 0.15) * frame * door * 0.6;
        // String of mango leaves over the door: 11 single vesica leaves, alternating angles.
        for (int i = 0; i < 11; i++) {
            float fi = float(i);
            float lx = 0.340 + fi * 0.009;
            float ang = (mod(fi, 2.0) < 0.5) ? 0.35 : -0.35;
            float ca = cos(ang);
            float sa = sin(ang);
            vec2 lq = p - vec2(lx, 0.132);
            vec2 rq = vec2(lq.x * ca - lq.y * sa, lq.x * sa + lq.y * ca);
            float leaf = leafShape(rq, 0.016, 0.006);
            col = mix(col, vec3(0.04, 0.12, 0.04), leaf * 0.85);
        }
        // Door half open: warm slit of light, 0.006 wide, brightest in the middle height.
        float slit = softBox(p.x, 0.382, 0.388, px) * softBox(p.y, 0.000, 0.135, px);
        float slitMid = exp(-pow((p.y - 0.0675) / 0.05, 2.0));
        col += vec3(1.0, 0.66, 0.30) * slit * slitMid * 0.9;
        // Two lamp niches (maadam) beside the door at x = 0.300 and 0.470, p.y = 0.075.
        for (int i = 0; i < 2; i++) {
            float nx = (i == 0) ? 0.300 : 0.470;
            vec2 nq = p - vec2(nx, 0.075);
            float arch = smoothstep(0.009 + px, 0.009 - px, abs(nq.x)) * smoothstep(0.013 + px, 0.013 - px, abs(nq.y));
            float archTop = smoothstep(0.0, 0.004, nq.y + 0.013) * smoothstep(0.013, 0.009, nq.y);
            float niche = arch * archTop;
            col = mix(col, vec3(0.06, 0.04, 0.03), niche * 0.9);
            // Flame inside.
            float fl = flameShape(nq - vec2(0.0, -0.006), 0.001 * sin(t * 3.0 + float(i)));
            col += vec3(1.0, 0.75, 0.35) * fl * 0.9;
            col += u_c1 * exp(-length(nq) * 80.0) * 0.25;
        }
    }

    // Five wooden pillars (six) at x = 0.035, 0.195, 0.305, 0.465, 0.585, 0.725.
    for (int i = 0; i < 6; i++) {
        float fi = float(i);
        float px0 = (i == 0) ? 0.035 : (i == 1) ? 0.195 : (i == 2) ? 0.305 : (i == 3) ? 0.465 : (i == 4) ? 0.585 : 0.725;
        if (abs(p.x - px0) < 0.02 && p.y > -0.060 && p.y < 0.172) {
            float inX = softBox(p.x, px0 - 0.0065, px0 + 0.0065, px);
            float inY = softBox(p.y, -0.060, 0.170, px);
            float pillar = inX * inY;
            // Round shading: dark left, warm light on the side to the door.
            float side = clamp((p.x - (px0 - 0.0065)) / 0.013, 0.0, 1.0);
            float L = rowLight(p);
            vec3 pcol = vec3(0.12, 0.07, 0.04) * (0.4 + 0.6 * side);
            pcol += vec3(0.30, 0.18, 0.08) * L * side * 0.6 * 1.25;
            pcol += vec3(0.25, 0.14, 0.06) * smoothstep(0.0, -0.06, p.y) * 0.4;
            col = mix(col, pcol, pillar * 0.95);
            // Stone base, wider, 0.010 high.
            float base = softBox(p.x, px0 - 0.010, px0 + 0.010, px) * softBox(p.y, -0.060, -0.050, px);
            col = mix(col, vec3(0.14, 0.13, 0.12), base * 0.9);
            // Carved bracket at the top: two small curves.
            float br = exp(-abs(p.x - px0) * 120.0) * smoothstep(0.150, 0.160, p.y) * smoothstep(0.170, 0.160, p.y);
            col += vec3(0.20, 0.12, 0.06) * br * 0.5;
        }
    }

    // Tiled roof in front: eave p.y = 0.160 up to ridge p.y = 0.285, slightly narrower at top.
    if (p.x > -0.035 && p.x < 0.785 && p.y > 0.155 && p.y < 0.290) {
        float roofT = clamp((p.y - 0.160) / 0.125, 0.0, 1.0);
        float halfW = mix(0.39, 0.34, roofT);
        float inX = softBox(p.x, 0.385 - halfW, 0.385 + halfW, px);
        float inY = softBox(p.y, 0.160, 0.285, px);
        float roof = inX * inY;
        // Half-round country tiles: columns of width 0.0135.
        float colX = (p.x - 0.385) / 0.0135;
        float ci = floor(colX);
        float cf = fract(colX) - 0.5;
        float pipe = cos(cf * 3.14159265);
        // Rows every 0.021 shifted by hash.
        float rowY = (p.y - 0.160) / 0.021;
        float ri = floor(rowY);
        float rf = fract(rowY);
        float shift = hash21(vec2(ci + 100.0, ri + 100.0));
        float tileEnd = smoothstep(0.0, 0.15, rf) * smoothstep(1.0, 0.85, rf);
        float h = hash21(vec2(ci + 100.0, ri + 100.0 + shift));
        vec3 tileCol = vec3(0.165, 0.082, 0.062) * (0.7 + 0.45 * h);
        tileCol = mix(tileCol, vec3(0.10, 0.12, 0.20), 0.30);
        tileCol *= 0.6 + 0.4 * pipe;
        tileCol *= 0.8 + 0.2 * tileEnd;
        // Moss spots.
        float moss = smoothstep(0.75, 0.95, vnoise(p * 60.0 + u_seed));
        tileCol = mix(tileCol, vec3(0.08, 0.14, 0.06), moss * 0.4);
        // 15 percent more brightness.
        tileCol *= 1.15;
        // Underside of the eaves: first 0.03 above p.y 0.16.
        float L = rowLight(p);
        if (p.y < 0.190) {
            tileCol *= (0.6 + L);
        }
        col = mix(col, tileCol, roof * 0.95);
        // Eave line: row of round tile ends, dark gap under it.
        float eave = exp(-abs(p.y - 0.160) * 300.0) * inX;
        col += vec3(0.12, 0.08, 0.06) * eave * 0.5;
        float gap = softBox(p.y, 0.155, 0.160, px) * inX;
        col = mix(col, vec3(0.02, 0.02, 0.03), gap * 0.8);
        // Round tile ends along the eave, period 0.0135.
        float eaveEnd = smoothstep(0.006 + px, 0.006 - px, abs(fract((p.x - 0.385) / 0.0135) - 0.5) * 0.0135) * exp(-abs(p.y - 0.160) * 400.0) * inX;
        col += vec3(0.20, 0.12, 0.08) * eaveEnd * 0.6;
        // Ridge line with a small rounded cap and a blue rim from the first light.
        float ridge = exp(-abs(p.y - 0.285) * 250.0) * inX;
        col += vec3(0.18, 0.10, 0.08) * ridge * 0.6;
        col += vec3(0.10, 0.14, 0.24) * ridge * 0.4;
    }

    // Left land: low hedge and field line fading into mist.
    if (p.x < 0.05 && p.y > -0.07 && p.y < 0.02) {
        float outline = -0.02 + 0.025 * (fbm(vec2(p.x * 10.0 + u_seed, 1.7)) - 0.5);
        float land = smoothstep(outline + 0.008, outline - 0.008, p.y) * smoothstep(-0.065, -0.045, p.y) * smoothstep(0.05, -0.02, p.x);
        col = mix(col, vec3(0.045, 0.056, 0.085), land * 0.85);
    }

    // ---- LAMPS ----
    // Oil lamps in a row on the plinth edge, every 0.052 in x from 0.06 to 0.78 (not on steps).
    for (int i = 0; i < 14; i++) {
        float fi = float(i);
        float lx = 0.06 + fi * 0.052;
        if (lx > 0.78) break;
        if (abs(lx - 0.43) < 0.06) continue;
        vec2 lp = vec2(lx, -0.052);
        vec2 d = p - lp;
        float r = length(d);
        if (r < 0.06) {
            float flick = 0.88 + 0.12 * (0.5 + 0.5 * sin(t * 1.1 + fi * 1.7));
            lamp(d, 0.425, fi * 1.7, t, energy, 1.0, flick, col);
            // Halo.
            col += u_c1 * (0.30 * exp(-r * 110.0) + 0.07 * exp(-r * 24.0)) * (1.0 + 0.2 * energy);
        }
    }
    // Two lamps on the lowest step.
    for (int i = 0; i < 2; i++) {
        float fi = float(i);
        vec2 lp = vec2(0.40 + fi * 0.06, -0.058);
        vec2 d = p - lp;
        float r = length(d);
        if (r < 0.06) {
            float flick = 0.88 + 0.12 * (0.5 + 0.5 * sin(t * 1.1 + fi * 2.3));
            lamp(d, 0.425, fi * 2.3, t, energy, 1.0, flick, col);
            col += u_c1 * (0.30 * exp(-r * 110.0) + 0.07 * exp(-r * 24.0)) * (1.0 + 0.2 * energy);
        }
    }

    // ---- KOLAM ----
    if (p.y < -0.060) {
        float yh = 0.02;
        float H = 0.40;
        float zk = H / max(yh - p.y, 0.001);
        vec2 wk = vec2(p.x * zk, zk);
        vec2 wc = vec2(0.385 * 1.42, 1.40);
        float ang = 0.78539816;
        float ca = cos(ang);
        float sa = sin(ang);
        vec2 dk = wk - wc;
        vec2 rk = vec2(dk.x * ca - dk.y * sa, dk.x * sa + dk.y * ca);
        float s = 0.0988;
        vec2 g = rk / s;
        float rlen = length(rk);
        float inside = smoothstep(4.6 * s + 0.02, 4.6 * s - 0.02, rlen);
        float d = kolamDist(g);
        // Analytic pixel size on the ground.
        float wpx = 0.7 * (zk + zk * zk / H) / (s * u_res.y);
        float hw = 0.062;
        float core = smoothstep(hw + wpx, hw - wpx, d);
        // Matt rice flour: grainy, uneven edge.
        float edgeNoise = 0.9 + 0.25 * vnoise(g * 30.0);
        float brightNoise = 0.80 + 0.35 * vnoise(g * 45.0);
        float dust = smoothstep(hw + wpx * 2.5, hw, d) * 0.25 * vnoise(g * 60.0);
        float L = rowLight(p);
        vec3 powder = vec3(0.96, 0.93, 0.88) * (0.56 + 0.6 * L) * brightNoise;
        float lineMask = core * edgeNoise + dust;
        float rightFade = smoothstep(0.95, 0.88, p.x);
        float leftFade = smoothstep(-0.10, -0.04, p.x);
        float figMask = inside * rightFade * leftFade;
        col += powder * lineMask * figMask;
        // Faint bloom only.
        col += vec3(0.95, 0.92, 0.88) * 0.05 * exp(-d * 4.0) * figMask;

        // Pumpkin flowers on the four corner dots and a bigger one in the middle.
        vec2 dots[5];
        dots[0] = vec2(4.0, 0.0);
        dots[1] = vec2(-4.0, 0.0);
        dots[2] = vec2(0.0, 4.0);
        dots[3] = vec2(0.0, -4.0);
        dots[4] = vec2(0.0, 0.0);
        for (int i = 0; i < 5; i++) {
            vec2 dc = dots[i];
            vec2 dq = g - dc;
            float R = (i == 4) ? 0.744 : 0.48;
            if (length(dq) < R * 1.2) {
                float fl = flowerShape(dq, R);
                float fr = length(dq);
                float fa = atan(dq.y, dq.x);
                float petalR = R * (0.50 + 0.50 * pow(abs(cos(2.5 * fa)), 0.7));
                float tipMix = clamp(fr / max(petalR, 0.001), 0.0, 1.0);
                vec3 fcol = mix(vec3(1.0, 0.66, 0.10), vec3(1.0, 0.84, 0.28), tipMix);
                // 3 darker ribs in each petal.
                float ribs = 0.5 + 0.5 * cos(2.5 * fa * 3.0);
                fcol *= 0.75 + 0.25 * ribs;
                float lightF = 0.45 + 0.5 * L;
                col += fcol * fl * lightF * figMask;
                // Deep throat with a green-yellow heart.
                float throat = smoothstep(0.12 + px, 0.12 - px, fr);
                col = mix(col, vec3(0.25, 0.30, 0.08), throat * fl * figMask * 0.8);
                // Contact shadow.
                float shadow = smoothstep(R * 1.1, R * 0.9, fr) * (1.0 - fl);
                col *= 1.0 - 0.3 * shadow * figMask;
                // Small round ball of dark earth-green under each flower.
                float ball = smoothstep(0.144 + px, 0.144 - px, fr);
                col = mix(col, vec3(0.06, 0.10, 0.05), ball * figMask * 0.7);
            }
        }
        // Dots of the grid: small, white, in the middle of the loops.
        vec2 gc = floor(g + 0.5);
        if (abs(gc.x) + abs(gc.y) <= 4.5) {
            vec2 gd = g - gc;
            float dotR = 0.06;
            float dotMask = smoothstep(dotR + px, dotR - px, length(gd));
            col += vec3(0.95, 0.93, 0.90) * dotMask * figMask * 0.8;
        }
    }

    // ---- MIST ----
    // Two slow layers, blue, drifting left.
    vec2 mp1 = vec2(p.x * 1.2 + t * 0.008, p.y * 2.0);
    float mist1 = fbm(mp1 + u_seed);
    float leftMist = smoothstep(0.10, -0.30, p.x) * 0.45;
    float houseMist = smoothstep(0.05, 0.25, p.x) * smoothstep(0.85, 0.65, p.x) * 0.08;
    float streetMist = smoothstep(-0.06, -0.30, p.y) * smoothstep(-0.50, -0.30, p.y) * 0.15;
    col = mix(col, vec3(0.17, 0.20, 0.30), mist1 * (leftMist + houseMist + streetMist));
    vec2 mp2 = vec2(p.x * 1.8 + t * 0.012, p.y * 3.0);
    float mist2 = fbm(mp2 + u_seed * 1.7);
    float nearMist = smoothstep(0.10, -0.35, p.y) * 0.10;
    col = mix(col, vec3(0.17, 0.20, 0.30), mist2 * nearMist);
    // Low mist in front of the left land, melting sky, mist and street.
    float lowMist = smoothstep(0.06, 0.02, p.y) * smoothstep(-0.05, -0.02, p.y) * smoothstep(0.10, -0.20, p.x) * 0.45;
    col = mix(col, vec3(0.16, 0.19, 0.29), lowMist);
    // Mist over the sky's lower edge at the left.
    float edgeMist = smoothstep(0.10, 0.0, p.y) * smoothstep(-0.10, 0.0, p.y) * smoothstep(0.15, -0.25, p.x);
    col = mix(col, vec3(0.14, 0.17, 0.26), edgeMist * 0.5);

    // ---- LIFE ----
    // Slow breath of the first light, period 40 s, 8 percent. Sky only; street gets 6 % as mirror.
    float breath = 0.08 * (0.5 + 0.5 * sin(t * 6.2831853 / 40.0));
    float eastShape = exp(-pow((p.x - 0.70) / 0.35, 2.0)) * exp(-max(p.y - 0.10, 0.0) * 5.0) * smoothstep(-0.06, 0.02, p.y);
    float eastMirror = (p.y < 0.0) ? 0.06 : 1.0;
    col += vec3(0.42, 0.22, 0.20) * breath * eastShape * eastMirror;
    // Long narrow light falling from the door slit over the steps and street to the kolam.
    if (p.y < 0.0) {
        float fallT = clamp(-p.y / 0.30, 0.0, 1.0);
        float fallHalf = mix(0.003, 0.05, fallT);
        float fall = smoothstep(fallHalf + 0.01, fallHalf - 0.01, abs(p.x - 0.385)) * smoothstep(0.0, -0.02, p.y) * smoothstep(-0.26, -0.18, p.y);
        col += vec3(1.0, 0.66, 0.30) * fall * 0.22 * (1.0 - 0.5 * fallT);
    }
    // Two moths around the niche lamps.
    for (int i = 0; i < 2; i++) {
        float fi = float(i);
        vec2 lamp = vec2((i == 0) ? 0.300 : 0.470, 0.075);
        vec2 mo = vec2(sin(t * 0.9 + fi * 2.1), cos(t * 0.7 + fi * 1.3)) * 0.018;
        float md = length(p - (lamp + mo));
        col += vec3(0.9, 0.8, 0.6) * exp(-md * 180.0) * 0.30;
    }
    // Thin thread of incense smoke at the door.
    if (p.x > 0.41 && p.x < 0.45 && p.y > 0.135 && p.y < 0.22) {
        float sx = 0.43 + 0.008 * sin(p.y * 40.0 + t * 0.5) * (p.y - 0.135) * 10.0;
        float smoke = exp(-pow((p.x - sx) / 0.0015, 2.0)) * smoothstep(0.135, 0.15, p.y) * smoothstep(0.22, 0.18, p.y);
        col += vec3(0.30, 0.32, 0.38) * smoke * 0.25;
    }

    // ---- SIDE MASK ----
    float side = mix(0.42, 1.0, smoothstep(-0.75, 0.45, p.x));
    col *= side;

    // Soft light at the text cursor.
    vec2 cuv = vec2(u_cursor.x, u_cursor.y);
    float cd = length((p - vec2((cuv.x - 0.5) * aspect, cuv.y - 0.5)) * vec2(1.0, 1.4));
    col += u_c1 * exp(-cd * 5.0) * 0.05;

    // Dither.
    float dither = (hash21(gl_FragCoord.xy + u_seed) - 0.5) / 255.0;
    col += vec3(dither);
    fragColor = vec4(col, 1.0);
}
