// Ursid: a fireball over a tropical garden, a few minutes after sunset.
//
// The garden, the palms and the bank of clouds are a picture (u_mask: colour times coverage in rgb,
// coverage in a), made from a photo of a real evening. The air, the stars, the Little Bear and the
// meteors behind it are drawn here, and the light of the fireball falls on the clouds and the leaves.
//
// u_fireball  x = age in seconds (below 0: none), y = strength, z = random number, w = flight time
// u_time      twinkle, wind, small meteors      u_seed    another star field each start
// u_energy    a little more afterglow            u_mask_size  0,0 while the picture is not there yet
//
// Lengths are in picture heights; x runs from 0 to the aspect, y up.

const float PLATE_W = 1.900;   // size of the picture in heights
const float PLATE_H = 0.642;

float h11(float n) { return fract(sin(n * 127.1) * 43758.5453); }
float h21(vec2 p) { vec3 q = fract(vec3(p.xyx) * 0.1031); q += dot(q, q.yzx + 33.33); return fract((q.x + q.y) * q.z); }
vec2 h22(vec2 p) { vec3 q = fract(vec3(p.xyx) * vec3(0.1031, 0.1030, 0.0973)); q += dot(q, q.yzx + 33.33); return fract((q.xx + q.yz) * q.zy); }

float vnoise(vec2 p) {
    vec2 i = floor(p), f = fract(p);
    f = f * f * f * (f * (f * 6.0 - 15.0) + 10.0);
    return mix(mix(h21(i), h21(i + vec2(1.0, 0.0)), f.x), mix(h21(i + vec2(0.0, 1.0)), h21(i + vec2(1.0, 1.0)), f.x), f.y);
}
float fbm(vec2 p) {
    float s = 0.0, a = 0.5;
    mat2 r = mat2(0.80, 0.60, -0.60, 0.80);
    for (int i = 0; i < 5; i++) { s += a * vnoise(p); p = r * p * 2.03 + 17.3; a *= 0.5; }
    return s;
}

// The air: colours measured in the photo, bottom to top, west (right) and east (left).
vec3 ramp(float y, vec3 a, vec3 b, vec3 c, vec3 d, vec3 e, vec3 f) {
    vec3 r = mix(a, b, smoothstep(0.150, 0.215, y));
    r = mix(r, c, smoothstep(0.195, 0.300, y));
    r = mix(r, d, smoothstep(0.270, 0.440, y));
    r = mix(r, e, smoothstep(0.400, 0.680, y));
    return mix(r, f, smoothstep(0.600, 1.050, y));
}
vec3 air(vec2 p, float asp) {
    float w = clamp(1.0 - (asp - p.x) / 1.45, 0.0, 1.0);          // 1 at the right edge
    vec3 west = ramp(p.y, vec3(1.000, 0.690, 0.330), vec3(0.960, 0.700, 0.450), vec3(0.700, 0.640, 0.560),
                     vec3(0.360, 0.430, 0.530), vec3(0.150, 0.205, 0.350), vec3(0.050, 0.068, 0.155));
    vec3 east = ramp(p.y, vec3(0.580, 0.400, 0.400), vec3(0.460, 0.350, 0.420), vec3(0.300, 0.270, 0.390),
                     vec3(0.170, 0.185, 0.315), vec3(0.085, 0.102, 0.205), vec3(0.030, 0.040, 0.098));
    vec3 c = mix(east, west, smoothstep(0.05, 0.95, w));
    // the last light sits low, right of the palm
    float g = exp(-pow((w - 0.86) / 0.30, 2.0)) * exp(-max(p.y - 0.13, 0.0) * 9.0);
    return c + vec3(0.26, 0.105, 0.005) * g * (1.0 + 0.4 * u_energy);
}

// One layer of stars: cell size, share of cells with a star.
vec3 stars(vec2 p, float cell, float share, float seed, float px) {
    vec2 g = p / cell, id = floor(g);
    vec3 s = vec3(0.0);
    for (int j = -1; j <= 1; j++) for (int i = -1; i <= 1; i++) {
        vec2 c = id + vec2(float(i), float(j));
        vec2 r = h22(c + seed * 31.7);
        float k = h21(c * 1.7 + seed * 11.3);
        if (k > share) continue;
        float m = pow(h21(c + seed * 5.1 + 40.0), 5.0);
        float d = length((c + r - g) * cell);
        float rad = max(px * 0.62, 0.00055 + 0.00075 * m);
        float tw = 1.0 + 0.22 * sin(u_time * (0.7 + 2.0 * r.x) + 40.0 * r.y);
        float v = (0.10 + 0.90 * m) * tw * (exp(-d * d / (rad * rad)) + 0.05 * m * exp(-d / 0.0045));
        s += v * mix(vec3(0.78, 0.87, 1.0), vec3(1.0, 0.88, 0.74), step(0.80, r.y));
    }
    return s;
}

float seg(vec2 p, vec2 a, vec2 b, out float h) {
    vec2 q = p - a, v = b - a;
    h = clamp(dot(q, v) / max(dot(v, v), 1e-7), 0.0, 1.0);
    return length(q - v * h);
}
vec3 star(vec2 p, vec2 at, float b, vec3 tint, float px) {
    float d = length(p - at), r = max(px * 0.8, 0.00075 + 0.0010 * b);
    return tint * ((0.45 + 0.65 * b) * exp(-d * d / (r * r)) + 0.075 * b * exp(-d / 0.0060) + 0.018 * b * exp(-d / 0.024));
}

void main() {
    float asp = u_res.x / u_res.y, px = 1.0 / u_res.y;
    float west = asp - 0.52 * u_side;                 // right edge of the picture: it moves aside for the side panel
    vec2 p = gl_FragCoord.xy * px;
    vec3 col = air(p, west);

    vec2 bc = vec2(0.335 * asp, 0.790); float bs = 0.215;
    vec2 R = bc + bs * vec2(0.031, -0.345);                          // the point where all Ursids come from

    // ---- where the fireball is and how much light it gives
    float F = 0.0, S = 0.0, t = 0.0, run = 0.0, after = 0.0, z = 0.0, way = 1.0, dH = 9.0, pulse = 0.0;
    vec2 H = vec2(-9.0), dir = vec2(1.0, 0.0), A = R, E = R;
    bool fire = u_fireball.x >= 0.0 && u_fireball.y > 0.0;
    const vec3 TEAL = vec3(0.05, 0.86, 0.78), BLUE = vec3(0.09, 0.40, 1.0), ICE = vec3(0.72, 0.97, 1.0), GOLD = vec3(1.0, 0.70, 0.34);
    if (fire) {
        float age = u_fireball.x, T = max(u_fireball.w, 0.2); z = u_fireball.z; S = u_fireball.y;
        E = vec2(west - mix(0.70, 0.50, z), 0.225 + 0.10 * h11(z * 9.0 + 2.0));     // it bursts just above the clouds
        dir = normalize(E - R); A = R + dir * 0.10; way = length(E - A);
        t = clamp(age / T, 0.0, 1.0); run = t * (0.62 + 0.38 * t);
        H = mix(A, E, run); dH = length(p - H);
        after = max(age - T, 0.0);
        pulse = exp(-pow((t - 0.58) / 0.045, 2.0)) * 0.55 + exp(-pow((t - 0.80) / 0.035, 2.0)) * 0.8;   // it flares twice on the way
        F = S * ((0.13 * smoothstep(0.0, 0.25, t) + 0.20 * pulse) * exp(-after * 6.0)
               + smoothstep(0.86, 1.0, t) * (0.55 * exp(-after * 4.5) + 0.45 * exp(-after * 0.95)));
    }

    // ---- high thin cirrus, still lit from below the horizon
    {
        vec2 q = vec2((p.x - west) * 0.95 + p.y * 0.55, p.y * 6.2 - (p.x - west) * 1.15);
        q += 0.30 * vec2(vnoise(q * 1.3 + 3.0), vnoise(q * 1.1 + 9.0)) + vec2(u_time * 0.0011, 0.0) + u_seed;
        float f = fbm(q * vec2(1.5, 1.0));
        float c = smoothstep(0.46, 0.80, f) * smoothstep(0.22, 0.34, p.y) * smoothstep(0.98, 0.46, p.y);
        c *= 0.30 + 0.70 * smoothstep(-1.20, -0.15, p.x - west);
        vec3 lit = mix(vec3(1.0, 0.56, 0.40), vec3(0.50, 0.40, 0.54), smoothstep(0.24, 0.60, p.y));
        lit = lit * (0.55 + 0.75 * f);
        lit += TEAL * F * (0.9 * exp(-dH / 0.16) + 0.30 * exp(-dH / 0.55)) * (0.4 + 1.2 * f);   // the fireball lights them from inside
        col = mix(col, lit, c * 0.60);
    }

    // ---- stars and the Little Bear
    float night = smoothstep(0.34, 0.86, p.y + 0.10 * clamp((asp - p.x) / asp, 0.0, 1.0));
    night *= 1.0 - 0.75 * clamp(F * (exp(-dH / 0.22) + 0.25), 0.0, 1.0);          // the eye loses the faint stars near the light
    if (night > 0.003) {
        vec3 st = stars(p, 0.031, 0.40, 1.0 + u_seed, px) * 0.42 + stars(p * mat2(0.94, 0.34, -0.34, 0.94), 0.057, 0.42, 2.0 + u_seed, px) * 0.75
                + stars(p * mat2(0.77, -0.64, 0.64, 0.77), 0.118, 0.40, 3.0 + u_seed, px) * 1.15;
        // the winter Milky Way runs down from the upper left, below the Bear: star clouds, a dark rift, star dust
        float mw = dot(p - vec2(0.22 * asp, 0.62), vec2(0.50, 0.866));
        vec2 mq = vec2(dot(p, vec2(0.866, -0.50)), mw);
        float band = exp(-mw * mw / 0.017);
        float cl = 0.62 * vnoise(mq * vec2(4.5, 10.0) + 4.0 + u_seed) + 0.38 * vnoise(mq * vec2(12.0, 25.0) + 9.0);
        float rift = exp(-pow((mw + 0.022 * sin(mq.x * 4.3 + 1.0) - 0.012) / 0.020, 2.0)) * smoothstep(0.25, 0.70, vnoise(mq * vec2(5.5, 2.0) + 30.0));
        float dust = band * (0.20 + 1.25 * cl * cl) * (1.0 - 0.70 * rift);
        col += vec3(0.044, 0.050, 0.074) * dust * night;
        if (band > 0.12) st += stars(p * mat2(0.60, 0.80, -0.80, 0.60), 0.0125, 0.60, 4.0 + u_seed, px) * 0.34 * clamp(u_res.y / 900.0, 0.30, 1.0) * (band - 0.12) * (0.25 + 1.3 * cl) * (1.0 - 0.6 * rift);
        col += st * night * (1.35 + 0.8 * dust);
    }

    vec2 b0 = bc + bs * vec2(-0.487, 0.339), b1 = bc + bs * vec2(-0.273, 0.284), b2 = bc + bs * vec2(-0.042, 0.166),
         b3 = bc + bs * vec2(0.101, -0.073), b4 = bc + bs * vec2(0.135, -0.341), b5 = bc + bs * vec2(0.314, -0.340), b6 = bc + bs * vec2(0.252, -0.036);
    if (length(p - bc) < 0.24) {
        vec3 w = vec3(0.86, 0.92, 1.0); float h;
        col += star(p, b0, 1.00, vec3(1.0, 0.97, 0.90), px) + star(p, b1, 0.34, w, px) + star(p, b2, 0.40, w, px) + star(p, b3, 0.38, w, px)
             + star(p, b4, 0.95, vec3(1.0, 0.80, 0.58), px) + star(p, b5, 0.62, w, px) + star(p, b6, 0.28, w, px);
        float l = min(min(seg(p, b0, b1, h), seg(p, b1, b2, h)), min(seg(p, b2, b3, h), min(seg(p, b3, b4, h), min(seg(p, b4, b5, h), min(seg(p, b5, b6, h), seg(p, b6, b3, h))))));
        float show = 0.08 + 0.24 * pow(0.5 + 0.5 * sin(u_time * 0.07), 3.0) + (fire ? 0.85 * smoothstep(0.0, 0.5, u_fireball.x) * exp(-after * 0.30) : 0.0);
        col += vec3(0.60, 0.75, 1.0) * 0.040 * show * exp(-pow(l / max(0.0005, px * 0.55), 2.0));
    }

    // ---- small Ursids, one about every eleven seconds
    {
        float n = floor(u_time / 11.0), tt = u_time - n * 11.0 - 6.0 * h11(n + 3.0);
        float ang = mix(-2.75, 0.45, h11(n + 0.7)); vec2 d = vec2(cos(ang), sin(ang));
        float life = 0.75, k = clamp(tt / life, 0.0, 1.0);
        if (tt > 0.0 && tt < life + 0.25) {
            vec2 a = R + d * (0.09 + 0.24 * h11(n + 1.9)); float len = 0.10 + 0.13 * h11(n + 5.0);
            vec2 hd = a + d * len * k; float h; float s = seg(p, a + d * len * max(k - 0.55, 0.0), hd, h);
            col += mix(vec3(0.45, 0.70, 1.0), vec3(1.0), h) * exp(-pow(s / max(0.0009, px), 2.0)) * h * h * 0.75 * smoothstep(1.0, 0.72, tt / (life + 0.25));
        }
    }

    // ---- the fireball
    if (fire) {
        vec2 nrm = vec2(-dir.y, dir.x);
        float len = min(way * run, 0.66), h;
        float s = seg(p, H - dir * len, H, h);
        float live = exp(-after * 2.2), hot = (1.0 + 1.1 * pulse) * smoothstep(0.0, 0.10, t);
        if (s < 0.20) {
            float liv = 0.82 + 0.42 * vnoise(vec2(dot(p - A, dir) * 70.0, z * 9.0)) * (1.0 - 0.6 * h);     // the wake breathes along its length
            float wd = mix(0.00055, 0.0046, h * h);
            float core = exp(-pow(s / max(wd, px * 0.7), 2.0)) * pow(h, 1.2);
            float mant = exp(-s / mix(0.0016, 0.0105, h * sqrt(h))) * pow(h, 0.95);
            float veil = exp(-s / mix(0.006, 0.040, h)) * h * sqrt(h);
            vec3 tc = mix(vec3(0.36, 0.26, 1.0), BLUE, smoothstep(0.0, 0.40, h)); tc = mix(tc, vec3(0.08, 0.82, 0.96), smoothstep(0.55, 1.0, h));
            col += S * live * hot * liv * (ICE * core * 1.60 + tc * mant * 1.35 + mix(BLUE, TEAL, h) * veil * 0.30);
            // glowing crumbs that fall behind, warm against the blue
            for (int i = 0; i < 9; i++) {
                float fi = float(i), u = 0.05 + 0.050 * fi + 0.03 * h11(fi + z * 7.0), sd = h11(fi * 3.1 + z) - 0.5;
                vec2 c = H - dir * u * (0.35 + 0.65 * t) + nrm * sd * (0.006 + 0.05 * u) - vec2(0.0, 0.020 * after + 0.02 * u * u);
                float dc = length(p - c);
                col += mix(GOLD, vec3(1.0, 0.42, 0.20), fi / 9.0) * (exp(-pow(dc / max(0.0012, px), 2.0)) + 0.10 * exp(-dc / 0.004))
                     * 0.85 * live * S * step(u, len) * (0.35 + 0.65 * h11(fi + 9.0)) * smoothstep(0.30, 0.55, t);
            }
        }
        // the head: a white-hot drop in a teal mantle
        vec2 q = p - H; float al = dot(q, dir), pe = dot(q, nrm);
        float hd = length(vec2(al * (al < 0.0 ? 0.42 : 1.0), pe));
        col += S * live * hot * (vec3(1.0) * exp(-pow(hd / 0.0040, 2.0)) * 1.6 + ICE * exp(-hd / 0.0080) * 0.80 + TEAL * exp(-hd / 0.022) * 0.30);
        // the burst
        float fl = smoothstep(0.86, 1.0, t) * exp(-after * 2.4) * S + 0.30 * pulse * S * exp(-after * 6.0);
        if (fl > 0.002) {
            float rv = exp(-abs(q.x) / 0.00080) * exp(-abs(q.y) / 0.052), rh = exp(-abs(q.y) / 0.00070) * exp(-abs(q.x) / 0.034);
            vec2 q2 = vec2(q.x + q.y, q.x - q.y) * 0.7071; float rd = exp(-abs(q2.x) / 0.0006) * exp(-abs(q2.y) / 0.013) + exp(-abs(q2.y) / 0.0006) * exp(-abs(q2.x) / 0.013);
            float an = atan(q.y, q.x), ray = pow(vnoise(vec2(an * 7.0, z * 17.0 + 3.0)), 3.0) * exp(-dH / 0.060);     // uneven, like light through lashes
            col += fl * (ICE * (rv * 0.95 + rh * 0.70 + rd * 0.35 + ray * 0.55) + vec3(1.0) * exp(-pow(dH / 0.0075, 2.0)) * 1.8
                       + mix(TEAL, ICE, 0.40) * exp(-dH / 0.019) * 0.95 + TEAL * exp(-dH / 0.050) * 0.40);
        }
        // pieces fly on past the burst and die in ember colours
        if (after > 0.0 && after < 1.6) {
            for (int i = 0; i < 6; i++) {
                float fi = float(i), a = (h11(fi * 2.3 + z * 5.0) - 0.5) * 0.55, sp = 0.035 + 0.085 * h11(fi + 4.0 + z);
                vec2 d2 = dir * cos(a) + nrm * sin(a);
                float g1 = 1.0 - exp(-after * 3.0), g0 = 1.0 - exp(-max(after - 0.09, 0.0) * 3.0);
                vec2 c1 = E + d2 * sp * g1 - vec2(0.0, 0.035 * after * after), c0 = E + d2 * sp * g0 - vec2(0.0, 0.035 * after * after);
                float hh; float ds = seg(p, c0, c1, hh);
                col += mix(vec3(1.0, 0.36, 0.14), GOLD, exp(-after * 2.5)) * exp(-pow(ds / max(0.0011, px), 2.0)) * (0.3 + 0.7 * hh) * S * exp(-after * (2.2 + 2.0 * h11(fi + 7.0))) * 1.1;
            }
        }
        // its light in the air
        col += F * (TEAL * 0.52 * exp(-dH / 0.105) + mix(TEAL, BLUE, 0.35) * 0.24 * exp(-dH / 0.32) + vec3(0.006, 0.026, 0.034));
        // the glowing train that stays, drifts and twists in the high winds
        if (after > 0.0) {
            float along = dot(p - A, dir), grow = min(after * 0.30, 1.8);
            vec2 w = p + nrm * ((vnoise(vec2(along * 6.0 + z * 13.0, 1.0)) - 0.5) * 0.050 + (vnoise(vec2(along * 17.0, 5.0 + z * 3.0)) - 0.5) * 0.020 + 0.003 * sin(along * 83.0)) * grow;
            float hh; float tr = seg(w, A + dir * way * 0.22, E, hh); float wide = 0.0016 + 0.0021 * after;
            if (tr < wide * 7.0) {
                float clump = 0.45 + 1.1 * vnoise(vec2(along * 46.0 + z * 31.0, 2.0));
                float knots = 1.0 + 1.6 * exp(-pow((along / way - 0.48) / 0.03, 2.0)) + 2.2 * exp(-pow((along / way - 0.76) / 0.025, 2.0));
                vec3 tcol = mix(mix(BLUE, TEAL, 0.70), vec3(0.95, 0.50, 0.24), smoothstep(1.5, 7.0, after) * 0.8);
                col += tcol * (exp(-pow(tr / wide, 2.0)) + 0.30 * exp(-tr / (wide * 1.6))) * 0.62 * exp(-after * 0.40) * (0.15 + 0.85 * hh * hh) * smoothstep(0.0, 0.22, hh) * clump * knots * S * smoothstep(0.0, 0.25, after);
            }
        }
    }

    // ---- the garden, the palms, the clouds
    if (u_mask_size.x > 1.0 && p.y < PLATE_H) {
        vec2 q = vec2(p.x - west, p.y);
        float wind = smoothstep(0.20, 0.62, p.y);
        q.x += wind * (0.00125 * sin(u_time * 0.62 + p.y * 5.0) + 0.0006 * sin(u_time * 1.7 + p.x * 14.0));
        q.y += wind * 0.0007 * sin(u_time * 1.1 + p.x * 21.0);
        vec2 uv = vec2(1.0 + q.x / PLATE_W, q.y / PLATE_H);
        uv.x = 1.0 - abs(1.0 - abs(uv.x));                                            // very wide windows: the garden goes on
        vec4 g = textureLod(u_mask, uv, log2(max(u_mask_size.y / (PLATE_H * u_res.y), 1.0)));   // explicit level: no seam at the upper edge
        float a = g.a; vec3 c = g.rgb * 1.06;
        float lum = dot(c, vec3(0.299, 0.587, 0.114)) / max(a, 0.05);
        float bank = smoothstep(0.074, 0.100, p.y) * smoothstep(0.176, 0.160, p.y) * smoothstep(0.085, 0.20, lum);
        c += vec3(0.30, 0.125, 0.030) * bank * a * lum * smoothstep(-1.25, -0.25, q.x) * smoothstep(0.105, 0.160, p.y) * 1.6;   // the last light on the tops of the clouds
        if (F > 0.002 && a > 0.004) {
            float dc = length((p - H) * vec2(0.80, 1.15));
            vec2 L = normalize(H - p); vec2 o = vec2(L.x / PLATE_W, L.y / PLATE_H);
            float near = 0.80 * exp(-dH / 0.30) + 0.20 * exp(-dH / 0.90);
            // clouds: every fold has a side that looks to the burst; near it they glow from inside
            if (bank > 0.004) {
            vec4 gb = textureLod(u_mask, uv + o * 0.010, 4.0);
            float lb = mix(lum, dot(gb.rgb, vec3(0.299, 0.587, 0.114)) * 1.06 / max(gb.a, 0.3), smoothstep(0.55, 0.97, gb.a));
            float rel = clamp(0.60 + (lum - lb) * 10.0, 0.15, 1.6);
            c += mix(TEAL, ICE, 0.60 * exp(-dc / 0.060)) * F * bank * a * (0.05 + 3.0 * lum * rel) * (1.75 * exp(-dc / 0.075) + 0.55 * exp(-dc / 0.30));
            }
            // leaves and trunks: only the side of each crown that looks to the burst takes the light, and it dies into the crown
            if (bank < 0.996 && near > 0.02) {
            float aL1 = textureLod(u_mask, uv + o * 0.012, 4.5).a, aB1 = textureLod(u_mask, uv - o * 0.012, 4.5).a;
            float aL2 = textureLod(u_mask, uv + o * 0.040, 6.0).a, aB2 = textureLod(u_mask, uv - o * 0.040, 6.0).a;
            float facing = clamp(2.2 * (aB1 - aL1) + 1.7 * (aB2 - aL2), 0.0, 1.0);
            float fine = 1.0 - textureLod(u_mask, uv + o * 0.0030, 1.0).a;
            c += mix(TEAL, ICE, 0.25) * F * a * (1.0 - bank) * facing * near * (0.20 + 2.4 * lum + 0.30 * fine);
            }
            c += TEAL * F * a * (1.0 - bank) * (0.05 + 1.3 * lum) * near * 0.80 * (1.0 + 2.2 * smoothstep(0.085, 0.02, p.y));     // the lawn and the crowns take a little
        }
        col = col * (1.0 - a) + c;
        if (F > 0.002) col += TEAL * F * 0.12 * exp(-dH / 0.055) * a;                // bloom over the leaves
    }

    // ---- finish: a soft shoulder, a quiet frame, no banding
    float top = max(col.r, max(col.g, col.b)), soft = min(top, 0.80) + 0.20 * (1.0 - exp(-max(top - 0.80, 0.0) / 0.20));
    vec3 burnt = min(col, vec3(1.0));                                // very bright light goes to white, not to a colour
    col = mix(col * (soft / max(top, 1e-4)), burnt, smoothstep(1.05, 1.9, top));
    vec2 v = (gl_FragCoord.xy / u_res - 0.5) * vec2(1.0, 1.05);
    col *= 1.0 - 0.36 * smoothstep(0.30, 0.86, length(v));
    col += (h21(gl_FragCoord.xy + fract(u_time) * 61.0) - 0.5) / 255.0;
    fragColor = vec4(max(col, 0.0), 1.0);
}
