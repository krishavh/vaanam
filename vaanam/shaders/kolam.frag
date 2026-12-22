// Kolam: living kolams, drawn by light, always changing.
//
// Women in Tamil Nadu draw a kolam on the ground in front of the house at dawn: a grid of dots (pulli)
// and lines that loop around them. Here light draws them: one large kolam and a few small ones. Each
// is written stroke by stroke, turns and breathes for a while, is blown away as powder, and the next
// design begins. No two hours look the same: the designs come from rules, not from a list.
//
//   square loops   sikku kolam on a square grid. Between two dots the line crosses or turns back;
//                  which one is chosen by a rule with the symmetry of the square.
//   six-sided      the same on a grid of triangles, with the symmetry of the hexagon
//   lotus          rings of petals (poo kolam)
//   knot           one endless line that winds several times around the middle
//   lines          parallel strokes around a square and its turned twin (padi kolam)
//
// u_time   the course of the designs     u_seed    another start each time     u_energy  brighter
// u_c1..3  theme colours                 u_side    width of the side panel: the large one moves aside
// Lengths are in picture heights.

const float PI = 3.14159265, TAU = 6.2831853;
const float SPAN = 17.0;                                  // seconds for one design

float h11(float n) { return fract(sin(n * 91.3458) * 47453.5453); }
float h21(vec2 p) { vec3 q = fract(vec3(p.xyx) * 0.1031); q += dot(q, q.yzx + 33.33); return fract((q.x + q.y) * q.z); }
vec2 h22(vec2 p) { vec3 q = fract(vec3(p.xyx) * vec3(0.1031, 0.1030, 0.0973)); q += dot(q, q.yzx + 33.33); return fract((q.xx + q.yz) * q.zy); }
float vnoise(vec2 p) {
    vec2 i = floor(p), f = fract(p); f = f * f * (3.0 - 2.0 * f);
    return mix(mix(h21(i), h21(i + vec2(1.0, 0.0)), f.x), mix(h21(i + vec2(0.0, 1.0)), h21(i + vec2(1.0, 1.0)), f.x), f.y);
}
mat2 rot(float a) { float c = cos(a), s = sin(a); return mat2(c, -s, s, c); }

// What a design says about a point: x = distance to the line, y = distance to the nearest dot,
// both with the radius of the design as unit; z = place in the figure 0 (middle) .. 1 (rim);
// w = how far outside of the grid (0 inside .. 1 one tile away), so that the glow ends softly.

// ---- loops on a square grid -------------------------------------------------------------------
bool in4(vec2 c, float R, float shape) {
    c = abs(c);
    if (shape < 0.40) return c.x + c.y <= R + 0.1;                      // diamond
    if (shape < 0.70) return max(c.x, c.y) <= R - 0.9;                  // square
    return c.x + c.y <= R + 1.1 && max(c.x, c.y) <= R - 0.9;            // eight-sided
}
float side4(vec2 f, vec2 c, float R, float shape, float seed, float share) {
    vec2 q = abs(f), n = q.x > q.y ? vec2(sign(f.x), 0.0) : vec2(0.0, sign(f.y));
    bool shut = !in4(c + n, R, shape);
    if (!shut) { vec2 m = abs(c + 0.5 * n); m = vec2(min(m.x, m.y), max(m.x, m.y)); shut = h21(floor(m * 2.0 + 0.5) + seed * 17.0) < share; }
    // crossing: two strands meet at 90 degrees in the middle of the side; else the strand turns back
    return shut ? abs(length(q) - 0.35355339) : abs(q.x + q.y - 0.5) * 0.70710678;
}
vec4 loops4(vec2 p, float seed) {
    float R = 3.0 + floor(3.0 * h11(seed + 1.0)), shape = h11(seed + 2.0), share = 0.09 + 0.20 * h11(seed + 3.0);
    float k = shape < 0.40 ? R + 0.62 : (R - 0.45) * 1.30;               // dots from the middle to the rim
    if (h11(seed + 4.0) > 0.5) p *= rot(PI / 4.0);
    vec2 g = p * k, c0 = floor(g + 0.5); float d = 9.0, o = 9.0, w = 1.0;
    for (int i = 0; i < 5; i++) {
        vec2 c = c0 + (i == 0 ? vec2(0.0) : i == 1 ? vec2(1.0, 0.0) : i == 2 ? vec2(-1.0, 0.0) : i == 3 ? vec2(0.0, 1.0) : vec2(0.0, -1.0));
        if (!in4(c, R, shape)) continue;
        vec2 f = g - c, e = clamp(f, -0.5, 0.5);
        float x = length(f - e); w = min(w, x); d = min(d, side4(e, c, R, shape, seed, share) + x); o = min(o, length(f));
    }
    return vec4(d / k, o / k, clamp(length(p), 0.0, 1.0), w);
}

// ---- loops on a grid of triangles ---------------------------------------------------------------
vec2 hexc(vec2 p) {                                       // centre of the six-sided tile (inner radius 0.5)
    vec2 r = vec2(1.0, 1.7320508), h = r * 0.5, a = mod(p, r) - h, b = mod(p - h, r) - h;
    return p - (dot(a, a) < dot(b, b) ? a : b);
}
float ring6(vec2 c) { c = abs(c); return max(c.x + c.y * 0.57735027, c.y * 1.15470054); }
float side6(vec2 f, vec2 c, float R, float seed, float share) {
    float a = atan(f.y, f.x), s = floor(a / (PI / 3.0) + 0.5) * (PI / 3.0), b = a - s, l = length(f);
    vec2 n = vec2(cos(s), sin(s));
    bool shut = ring6(c + n) > R + 0.1;
    if (!shut) {
        vec2 m = c + 0.5 * n; float w = abs(mod(atan(m.y, m.x) + TAU, PI / 3.0) - PI / 6.0);
        shut = h21(floor(length(m) * vec2(cos(w), sin(w)) * 8.0 + 0.5) + seed * 23.0) < share;
    }
    return shut ? abs(l - 0.4330127) : abs(l * cos(abs(b) - PI / 6.0) - 0.4330127);
}
vec4 loops6(vec2 p, float seed) {
    float R = 2.0 + floor(2.99 * h11(seed + 1.0)), share = 0.06 + 0.19 * h11(seed + 3.0), k = R + 0.60;
    vec2 g = p * k, c0 = hexc(g); float d = 9.0, o = 9.0, w = 1.0;
    for (int i = 0; i < 7; i++) {
        vec2 c = c0; if (i > 0) { float a = float(i) * PI / 3.0; c += vec2(cos(a), sin(a)); }
        if (ring6(c) > R + 0.1) continue;
        vec2 f = g - c, e = f; float out_ = 0.0;
        if (i > 0) { float m = ring6(f) * 2.0; if (m > 1.0) { e = f / m; out_ = length(f - e); } }
        w = min(w, out_); d = min(d, side6(e, c, R, seed, share) + out_); o = min(o, length(f));
    }
    return vec4(d / k, o / k, clamp(length(p), 0.0, 1.0), w);
}

// ---- lotus ----------------------------------------------------------------------------------------
float petal(vec2 p, float n, float r0, float r1, float w) {    // outline of the nearest of n petals
    float a = mod(atan(p.y, p.x) + PI / n, TAU / n) - PI / n, l = length(p);
    vec2 q = vec2(l * cos(a) - 0.5 * (r0 + r1), abs(l * sin(a))); float h = 0.5 * (r1 - r0);
    float R = (h * h + w * w) / (2.0 * w);
    float d = abs(length(vec2(q.x, q.y + R - w)) - R);
    return abs(q.x) > h ? length(vec2(abs(q.x) - h, q.y)) : d;
}
vec4 lotus(vec2 p, float seed, float t) {
    float n = 6.0 + 2.0 * floor(3.99 * h11(seed + 1.0)), l = length(p), d = 9.0, o = 9.0, tw = 0.10 * sin(t * 0.23);
    float w = 1.9 / n;
    d = min(d, petal(p * rot(tw), n, 0.10, 0.46, w * 0.24));
    d = min(d, petal(p * rot(PI / n - tw), n, 0.30, 0.74, w * 0.40));
    d = min(d, petal(p * rot(tw * 0.7), n, 0.52, 0.98, w * 0.50));
    if (h11(seed + 5.0) > 0.35) d = min(d, petal(p * rot(tw * 0.7), n, 0.60, 0.90, w * 0.26));
    d = min(d, min(abs(l - 0.10), abs(l - (h11(seed + 6.0) > 0.5 ? 0.50 : 0.30))));
    for (int i = 0; i < 3; i++) {
        float fi = float(i), r = i == 0 ? 0.205 : i == 1 ? 0.60 : 0.955, off = i == 2 ? PI / n : i == 1 ? PI / n : 0.0;
        float a = mod(atan(p.y, p.x) + off + tw * (1.0 - fi) + PI / n, TAU / n) - PI / n;
        o = min(o, length(vec2(l * cos(a) - r, l * sin(a))));
    }
    return vec4(d, min(o, l), clamp(l, 0.0, 1.0), 0.0);
}

// ---- one endless knot -------------------------------------------------------------------------------
vec4 knot(vec2 p, float seed, float t) {
    float s = floor(5.99 * h11(seed + 1.0)), P = 8.0, Q = 3.0;            // P loops, Q times around
    if (s > 4.5) { P = 16.0; Q = 5.0; } else if (s > 3.5) { P = 13.0; Q = 5.0; } else if (s > 2.5) { P = 13.0; Q = 4.0; } else if (s > 1.5) { P = 11.0; Q = 4.0; } else if (s > 0.5) { P = 10.0; Q = 3.0; }
    float l = max(length(p), 1e-4), a = atan(p.y, p.x), d = 9.0, A = 0.60, B = 0.355 + 0.02 * sin(t * 0.31);
    for (int i = 0; i < 5; i++) {
        if (float(i) >= Q) break;
        float th = (a + TAU * float(i)) * P / Q, r = A + B * cos(th), dr = -B * sin(th) * P / Q;
        d = min(d, abs(l - r) / sqrt(1.0 + dr * dr / max(l * l, 0.02)));
    }
    float b = mod(a + PI / P, TAU / P) - PI / P, c = mod(a, TAU / P) - PI / P;
    float o = min(length(vec2(l * cos(b) - 0.80, l * sin(b))), min(length(vec2(l * cos(c) - 0.42, l * sin(c))), l));
    return vec4(d, o, clamp(l, 0.0, 1.0), 0.0);
}

// ---- parallel strokes -------------------------------------------------------------------------------
float box(vec2 p, float r, float k) { vec2 q = abs(p) - r + k; return length(max(q, 0.0)) + min(max(q.x, q.y), 0.0) - k; }
vec4 lines(vec2 p, float seed) {
    float e = 0.040, r = 0.60 + 0.04 * h11(seed + 1.0), rows = 3.0;
    vec2 q = p * rot(PI / 4.0); float a = box(p, r, 0.03), b = box(q, r, 0.03), d = 9.0;
    for (int i = 0; i < 3; i++) { float s = float(i) * e; d = min(d, abs(a + s)); d = min(d, abs(b + s)); }
    float l = length(p), n = 8.0, th = atan(p.y, p.x), x = mod(th + PI / n, TAU / n) - PI / n;
    d = min(d, petal(p * rot(PI / 8.0), n, 0.06, 0.46, 0.085));
    d = min(d, petal(p, n, 0.16, 0.40, 0.040));
    d = min(d, abs(length(vec2(l * cos(x) - 0.915, l * sin(x))) - 0.050));       // a loop at each point
    float y = mod(th + PI / n + PI / n, TAU / n) - PI / n;
    float o = min(min(length(vec2(l * cos(x) - 0.915, l * sin(x))), length(vec2(l * cos(y) - 0.76, l * sin(y)))), l);
    return vec4(d, o, clamp(l, 0.0, 1.0), 0.0);
}

vec4 design(vec2 p, float n, float t) {
    float f = mod(n, 8.0);                                 // the loops are the heart: five of eight
    if (f < 0.5 || (f > 2.5 && f < 3.5) || (f > 5.5 && f < 6.5)) return loops4(p, n * 3.7 + 1.0);
    if ((f > 0.5 && f < 1.5) || (f > 4.5 && f < 5.5)) return loops6(p, n * 5.3 + 2.0);
    if (f > 1.5 && f < 2.5) return lotus(p, n * 2.9 + 3.0, t);
    if (f > 3.5 && f < 4.5) return knot(p, n * 4.1 + 4.0, t);
    return lines(p, n * 6.1 + 5.0);
}
vec3 tint(float n) {                                       // the powders: turmeric, kumkum, lotus, peacock, leaf, dusk
    float k = mod(n, 6.0);
    if (k < 0.5) return vec3(1.00, 0.68, 0.24);
    if (k < 1.5) return vec3(1.00, 0.33, 0.20);
    if (k < 2.5) return vec3(1.00, 0.38, 0.60);
    if (k < 3.5) return vec3(0.16, 0.80, 0.78);
    if (k < 4.5) return vec3(0.52, 0.86, 0.32);
    return vec3(0.54, 0.46, 1.00);
}

// One kolam: middle, radius, its own clock and brightness.
vec3 kolam(vec2 p, vec2 at, float R, float clock, float turn, float light, float px) {
    vec2 q = p - at; float reach = length(q) / R;
    if (reach > 1.75) return vec3(0.0);
    float n = floor(clock / SPAN), t = clock - n * SPAN;
    float write = clamp(t / 5.2, 0.0, 1.0), gone = clamp((t - (SPAN - 3.4)) / 3.2, 0.0, 1.0);
    q *= rot(turn) / (R * (1.0 + 0.012 * sin(clock * 0.45) + 0.05 * gone * gone));
    // blown away: the powder drifts and breaks up
    if (gone > 0.0) { vec2 w = q * 3.2 + n; q += gone * gone * 0.16 * (vec2(vnoise(w), vnoise(w + 19.0)) - vec2(0.62, 0.42)); }
    vec4 s = design(q, n, clock); float e = px / R;
    vec3 c = tint(n), ink = mix(vec3(1.0, 0.95, 0.86), c, 0.12);
    // the pen: from the middle outward, opening like a flower
    float a = atan(q.y, q.x), place = s.z * 0.90 + 0.10 * (0.5 + 0.5 * cos(a * 8.0 + s.z * 5.0));
    float pen = write * 1.12, on = smoothstep(0.0, 0.030, pen - place), tip = exp(-pow((place - pen) / 0.022, 2.0)) * step(write, 0.999);
    float keep = on;
    if (gone > 0.0) keep *= smoothstep(gone * 1.25 - 0.18, gone * 1.25 + 0.02, 0.62 * h21(floor(q * 190.0)) + 0.38 * vnoise(q * 7.0 + n) + 0.10);
    // a wave of light that runs through the finished figure
    float wave = exp(-pow((s.z - fract((clock - 5.0) / 6.5) * 1.5 + 0.15) / 0.13, 2.0)) * smoothstep(5.0, 6.5, t);
    float wd = 0.0112, line = 1.0 - smoothstep(wd - e, wd + e, s.x);
    float grain = 0.80 + 0.20 * h21(floor(gl_FragCoord.xy * 0.75));                    // rice powder
    float body = line * grain * (0.72 + 0.28 * (1.0 - s.x / wd));
    float glow = exp(-s.x * 21.0) * 0.36 + exp(-s.x * 7.0) * 0.105;
    float edge = smoothstep(1.36, 1.00, reach) * pow(1.0 - smoothstep(0.02, 0.72, s.w), 1.6);
    vec3 col = (ink * body * (0.86 + 0.62 * wave) + c * glow * (0.85 + 1.1 * wave) * edge) * keep;
    col += (ink * line * 1.2 + c * exp(-s.x * 16.0) * 1.3) * tip * edge;
    // the dots are there first, then the line comes
    float dots = smoothstep(0.0, 0.10, write * 1.7 - s.z * 0.55) * (1.0 - gone);
    float dr = 0.0165; col += (mix(ink, c, 0.45) * (1.0 - smoothstep(dr - e, dr + e, s.y)) * 0.85 + c * exp(-s.y * 24.0) * 0.16 * edge) * dots;
    // light on the ground
    col += c * 0.050 * exp(-reach * reach * 2.4) * smoothstep(0.0, 0.5, write) * (1.0 - gone);
    return col * light;
}

void main() {
    float asp = u_res.x / u_res.y, px = 1.0 / u_res.y;
    vec2 p = gl_FragCoord.xy * px;
    float right = asp - u_side, T = u_time + 400.0 * fract(u_seed * 0.137);

    // the ground: swept earth before sunrise, a little light from an oil lamp at the side
    float n1 = vnoise(p * 3.1 + 7.0), n2 = vnoise(p * 41.0), n3 = h21(gl_FragCoord.xy);
    vec3 col = mix(vec3(0.026, 0.013, 0.020), vec3(0.050, 0.022, 0.024), n1) * (0.86 + 0.18 * n2 + 0.10 * n3);
    float lamp = length((p - vec2(right + 0.02, -0.06)) * vec2(0.8, 1.0));
    col += vec3(0.20, 0.080, 0.022) * exp(-lamp * 2.6) * (0.92 + 0.05 * sin(u_time * 3.1) + 0.03 * sin(u_time * 7.7));

    float L = 1.0 + 0.22 * u_energy, big = min(0.445, 0.30 * right + 0.05);
    vec2 mid = vec2(right - big - 0.045, 0.50) + vec2(0.010 * sin(T * 0.11), 0.008 * sin(T * 0.17));
    col += kolam(p, mid, big, T, T * 0.030, 1.00 * L, px);
    // the small ones: other designs, their own time, quieter; they float slowly
    float room = right - 2.0 * big - 0.05;
    float lq = smoothstep(0.10, 0.34, room);
    col += kolam(p, vec2(0.40 * room + 0.012 * sin(T * 0.09), 0.215 + 0.014 * sin(T * 0.13)), 0.150, T * 0.86 + 71.0, -T * 0.045, 0.40 * lq * L, px);
    col += kolam(p, vec2(0.46 * room + 0.014 * sin(T * 0.08 + 2.0), 0.775 + 0.012 * sin(T * 0.12 + 1.0)), 0.125, T * 0.93 + 143.0, T * 0.050, 0.26 * lq * L, px);
    if (u_side > 0.05) {
        col += kolam(p, vec2(asp - 0.5 * u_side, 0.25 + 0.012 * sin(T * 0.10)), 0.150, T * 0.90 + 215.0, T * 0.040, 0.55, px);
        col += kolam(p, vec2(asp - 0.5 * u_side, 0.76 + 0.012 * sin(T * 0.12)), 0.130, T * 0.97 + 290.0, -T * 0.040, 0.45, px);
    }

    // powder in the air, caught by the light
    for (int i = 0; i < 14; i++) {
        float f = float(i); vec2 r = h22(vec2(f, 3.0)); float z = 0.4 + 0.6 * h11(f + 8.0);
        vec2 c = vec2(fract(r.x + u_time * 0.0040 * z + 0.02 * sin(u_time * 0.12 + f)) * asp, fract(r.y + u_time * 0.0062 * z));
        col += vec3(1.0, 0.80, 0.58) * exp(-pow(length(p - c) / (0.0016 + 0.0022 * z), 2.0)) * 0.16 * z * (0.6 + 0.4 * sin(u_time * 0.7 + f * 2.1));
    }

    float top = max(col.r, max(col.g, col.b)), soft = min(top, 0.72) + 0.28 * (1.0 - exp(-max(top - 0.72, 0.0) / 0.28));
    col = mix(col * (soft / max(top, 1e-4)), min(col, vec3(1.0)), smoothstep(1.1, 2.0, top));
    vec2 v = gl_FragCoord.xy / u_res - 0.5; col *= 1.0 - 0.30 * smoothstep(0.32, 0.86, length(v));
    col += (n3 - 0.5) / 255.0;
    fragColor = vec4(max(col, 0.0), 1.0);
}
