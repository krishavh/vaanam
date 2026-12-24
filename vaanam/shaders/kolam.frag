// Kolam: living kolams, drawn by light, always turning, always changing.
//
// Women in Tamil Nadu draw a kolam on the ground in front of the house at dawn: a grid of dots (pulli)
// and lines that loop around them. Here light draws them. The large one is a wheel of three parts that
// turn against each other and tilt a little, like the rings of a gyroscope:
//   the heart      a line kolam or a flower; a new design every 17 seconds
//   the braid      two lines that wind around a ring of dots
//   the petals     a lotus rim
// Two small kolams float beside it and a very large faint one turns far behind. Where two lines cross,
// one goes over and the other under, in turn, all along the line. The designs come from rules, not from
// a list:
//   square loops   sikku kolam on a square grid. Between two dots the line crosses or turns back;
//                  which one is chosen by a rule with the symmetry of the square.
//   six-sided      the same on a grid of triangles, with the symmetry of the hexagon
//   lotus          rings of petals (poo kolam)
//   knot           one endless line that winds several times around the middle
//   rings          circles that go through each other
//   star           straight lines, eight, ten or twelve points
//   lines          parallel strokes around a square and its turned twin (padi kolam)
//
// u_time   the course of the designs     u_seed    another start each time     u_energy  brighter
// u_spin   turned by your work: it grows while you type and while output runs
// u_c1..3  theme colours                 u_side    width of the side panel: the large one moves aside
// Lengths are in picture heights.
//
// VAANAM_THEME (the window on Omarchy): the powders and the light are the colours of the desktop theme, and the
// ground is black. The last pass lays this light on the ground of the theme; on light paper it takes it away.
#ifdef VAANAM_THEME
uniform vec3 u_powder[6];                                 // yellow, red, magenta, cyan, green, blue of the theme
uniform vec3 u_ink;                                       // its text colour
#define CREAM(c) u_ink
#else
#define CREAM(c) c
#endif

const float PI = 3.14159265, TAU = 6.2831853;
const float SPAN = 17.0;                                  // seconds for one design
const float WIDE = 0.0125;                                // half the width of a line, radius of the design = 1
float g_near;                                             // distance to the nearest line, for the glow
float g_gap;                                              // how near the upper line cuts the lower one, in grid units
float g_over;                                             // 1 = this line is on top here, 0 = it dips under another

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

// Two lines cross in the middle of a side (direction s); their normals are s + o and s - o. The first one
// is on top. Along every line this gives over, under, over, under.
float cross_(vec2 f, float s, float o, float r) {
    float a = abs(dot(f, vec2(cos(s + o), sin(s + o))) - r), b = abs(dot(f, vec2(cos(s - o), sin(s - o))) - r);
    g_near = min(a, b);
    if (a <= b || a < g_gap * 0.62) { g_over = 1.0; return a; }
    g_over = smoothstep(g_gap * 0.86, g_gap * 1.04, a); return b;
}

// ---- a kolam that somebody made -----------------------------------------------------------------
// Now and then the heart is not made by a rule: it is the kolam of today, or your own one (its code is in the
// config). u_ownk = (4 or 6 sides, 0 = none; size; shape; every how many designs), u_own = the shut sides:
// 3 bits for each dot, 10 dots in a number, dots a, b = -7..7 row by row.
bool g_own;
bool ownshut(vec2 ab, int side) {
    int n = int(u_ownk.x), h = n / 2;
    if (side >= h) {                                       // the same side, seen from the other dot
        side -= h; ab -= n == 4 ? (side == 0 ? vec2(1.0, 0.0) : vec2(0.0, 1.0)) : (side == 0 ? vec2(1.0, 0.0) : side == 1 ? vec2(0.0, 1.0) : vec2(-1.0, 1.0));
    }
    int t = (int(ab.y) + 7) * 15 + int(ab.x) + 7, i = t / 10;
    return ((u_own[i / 4][i % 4] >> uint((t % 10) * 3 + side)) & 1u) == 1u;
}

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
    if (g_own) shut = !in4(c + n, R, shape) || ownshut(c, n.x > 0.5 ? 0 : n.y > 0.5 ? 1 : n.x < -0.5 ? 2 : 3);
    if (shut) { g_over = 1.0; return g_near = abs(length(q) - 0.35355339); }        // the line turns back
    // crossing: two lines meet at 90 degrees in the middle of the side
    float s = q.x > q.y ? (f.x > 0.0 ? 0.0 : PI) : (f.y > 0.0 ? PI * 0.5 : -PI * 0.5);
    return cross_(f, s, PI / 4.0, 0.35355339);
}
vec4 loops4(vec2 p, float seed) {
    float R = 3.0 + floor(3.0 * h11(seed + 1.0)), shape = h11(seed + 2.0), share = 0.09 + 0.20 * h11(seed + 3.0);
    if (g_own) { R = u_ownk.y; shape = u_ownk.z; }
    float k = shape < 0.40 ? R + 0.62 : (R - 0.45) * 1.30;               // dots from the middle to the rim
    if (h11(seed + 4.0) > 0.5 && !g_own) p *= rot(PI / 4.0);
    vec2 g = p * k, c0 = floor(g + 0.5); float d = 9.0, o = 9.0, w = 1.0, up = 1.0, near = 9.0; g_gap = WIDE * 2.5 * k;
    for (int i = 0; i < 6; i++) {
        vec2 c = c0 + (i == 5 ? sign(g - c0) : i == 0 ? vec2(0.0) : i == 1 ? vec2(1.0, 0.0) : i == 2 ? vec2(-1.0, 0.0) : i == 3 ? vec2(0.0, 1.0) : vec2(0.0, -1.0));
        if (!in4(c, R, shape)) continue;
        vec2 f = g - c, e = clamp(f, -0.5, 0.5);
        float x = length(f - e), y = side4(e, c, R, shape, seed, share) + x; w = min(w, x); o = min(o, length(f));
        near = min(near, g_near + x);
        if (y < d) { d = y; up = g_over; }
    }
    g_over = up; g_near = near / k;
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
        if (g_own) { float y = floor(c.y / 0.8660254 + 0.5); shut = ownshut(vec2(floor(c.x - 0.5 * y + 0.5), y), int(floor(mod(s + TAU, TAU) / (PI / 3.0) + 0.5)) % 6); }
    }
    if (shut) { g_over = 1.0; return g_near = abs(l - 0.4330127); }
    return cross_(f, s, PI / 6.0, 0.4330127);
}
vec4 loops6(vec2 p, float seed) {
    float R = 2.0 + floor(2.99 * h11(seed + 1.0)), share = 0.06 + 0.19 * h11(seed + 3.0); if (g_own) R = u_ownk.y;
    float k = R + 0.60;
    vec2 g = p * k, c0 = hexc(g); float d = 9.0, o = 9.0, w = 1.0, up = 1.0, near = 9.0; g_gap = WIDE * 2.5 * k;
    for (int i = 0; i < 7; i++) {
        vec2 c = c0; if (i > 0) { float a = float(i) * PI / 3.0; c += vec2(cos(a), sin(a)); }
        if (ring6(c) > R + 0.1) continue;
        vec2 f = g - c, e = f; float out_ = 0.0;
        if (i > 0) { float m = ring6(f) * 2.0; if (m > 1.0) { e = f / m; out_ = length(f - e); } }
        float y = side6(e, c, R, seed, share) + out_; w = min(w, out_); o = min(o, length(f));
        near = min(near, g_near + out_);
        if (y < d) { d = y; up = g_over; }
    }
    g_over = up; g_near = near / k;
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
    float l = max(length(p), 1e-4), a = atan(p.y, p.x), d = 9.0, d2 = 9.0, up = 1.0, A = 0.60, B = 0.355 + 0.02 * sin(t * 0.31);
    for (int i = 0; i < 5; i++) {
        if (float(i) >= Q) break;
        float th = (a + TAU * float(i)) * P / Q, r = A + B * cos(th), dr = -B * sin(th) * P / Q;
        float x = abs(l - r) / sqrt(1.0 + dr * dr / max(l * l, 0.02));
        float ph = mod(th + PI, TAU) - PI, row = floor(abs(ph) * Q / PI + 0.5), u = (ph > 0.0) == (mod(row, 2.0) < 0.5) ? 1.0 : 0.0;
        if (x < d) { d2 = d; d = x; up = u; } else if (x < d2) d2 = x;
    }
    g_near = d;
    if (up < 0.5) { if (d2 < WIDE * 1.5) { d = d2; up = 1.0; } else up = smoothstep(WIDE * 2.1, WIDE * 2.6, d2); }
    g_over = up;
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

// ---- rings through each other --------------------------------------------------------------------------
// a and b are the distances to the two nearest lines; first = the line of a is on top where they cross.
float twine(float a, float b, bool first) {
    g_near = a;
    if (first || b > WIDE * 2.6) { g_over = 1.0; return a; }
    if (b < WIDE * 1.5) { g_over = 1.0; return b; }
    g_over = smoothstep(WIDE * 2.1, WIDE * 2.6, b); return a;
}
vec4 rings(vec2 p, float seed, float t) {
    float N = 7.0 + floor(5.99 * h11(seed + 1.0)), l = length(p), at = 0.53, r = 0.455 + 0.012 * sin(t * 0.27);
    if (l < 0.235) { p *= rot(t * -0.05); at = 0.118; r = 0.100; N = 6.0; }                        // a small flower of rings in the middle
    float s = floor(atan(p.y, p.x) / TAU * N + 0.5), a = 9.0, b = 9.0, ia = 0.0, ib = 0.0, o = 9.0;
    for (int i = -3; i <= 3; i++) {
        float j = s + float(i), h = j * TAU / N; vec2 q = p - at * vec2(cos(h), sin(h));
        float d = abs(length(q) - r); o = min(o, length(q));
        if (d < a) { b = a; ib = ia; a = d; ia = float(i); } else if (d < b) { b = d; ib = float(i); }
    }
    bool outside = l > at * cos(abs(ia - ib) * PI / N);
    float d = twine(a, b, (ia < ib) == outside);
    return vec4(d, min(o, l), clamp(l, 0.0, 1.0), 0.0);
}

// ---- a star of straight lines ---------------------------------------------------------------------------
vec4 star(vec2 p, float seed) {
    float k = h11(seed + 1.0), N = k < 0.4 ? 8.0 : k < 0.7 ? 10.0 : 12.0, m = k < 0.7 ? 3.0 : 4.0, h = 0.96 * cos(m * PI / N), len = 0.96 * sin(m * PI / N);
    float a = 9.0, b = 9.0, ia = 0.0, ib = 0.0, l = length(p);
    for (int i = 0; i < 12; i++) {
        if (float(i) >= N) break;
        float g = float(i) * TAU / N; vec2 n = vec2(cos(g), sin(g));
        float d = length(vec2(dot(p, n) - h, max(abs(dot(p, vec2(-n.y, n.x))) - len, 0.0)));
        if (d < a) { b = a; ib = ia; a = d; ia = float(i); } else if (d < b) { b = d; ib = float(i); }
    }
    float e = mod(ib - ia, N); bool up = e < N * 0.5 ? mod(e, 2.0) < 0.5 : mod(N - e, 2.0) > 0.5;
    float d = twine(a, b, up), th = atan(p.y, p.x), x = mod(th + (mod(m, 2.0) > 0.5 ? TAU / N : PI / N), TAU / N) - PI / N;
    float o = min(l, length(vec2(l * cos(x) - h * 0.62, l * sin(x))));
    float f = petal(p * rot(PI / N), N, 0.08, h * 0.80, 0.9 / N); if (f < d) { d = f; g_over = 1.0; g_near = f; }
    return vec4(d, o, clamp(l, 0.0, 1.0), 0.0);
}

vec4 design(vec2 p, float n, float t) {
    g_over = 1.0; g_near = -1.0; g_own = u_ownk.x > 3.5 && mod(n, u_ownk.w) < 0.5;
    if (g_own) return u_ownk.x < 5.0 ? loops4(p, 1.0) : loops6(p, 2.0);
    float f = floor(mod(n, 10.0) + 0.5);                   // the loops are the heart: five of ten
    if (f < 0.5 || f == 3.0 || f == 6.0 || f > 9.5) return loops4(p, n * 3.7 + 1.0);
    if (f == 1.0 || f == 8.0) return loops6(p, n * 5.3 + 2.0);
    if (f == 2.0) return lotus(p, n * 2.9 + 3.0, t);
    if (f == 4.0) return knot(p, n * 4.1 + 4.0, t);
    if (f == 5.0) return rings(p, n * 3.3 + 6.0, t);
    if (f == 7.0) return star(p, n * 2.3 + 7.0);
    return lines(p, n * 6.1 + 5.0);
}
vec3 tint(float n) {                                       // the powders: turmeric, kumkum, lotus, peacock, leaf, dusk
    float k = mod(n, 6.0);
#ifdef VAANAM_THEME
    return u_powder[int(k)];
#endif
    if (k < 0.5) return vec3(1.00, 0.68, 0.24);
    if (k < 1.5) return vec3(1.00, 0.33, 0.20);
    if (k < 2.5) return vec3(1.00, 0.38, 0.60);
    if (k < 3.5) return vec3(0.16, 0.80, 0.78);
    if (k < 4.5) return vec3(0.52, 0.86, 0.32);
    return vec3(0.54, 0.46, 1.00);
}

vec3 powder(float n, float z, float a, float t) {          // two powders that run into each other along the figure
    float m = smoothstep(0.15, 0.95, z + 0.16 * sin(a * 3.0 + t * 0.35 + n));
    return mix(tint(n), tint(n + 1.0), m);
}

// Light and powder of one figure. s = design, c = colour, on = how much of it is written, e = size of a pixel.
vec3 stroke(vec4 s, float over, vec3 c, float on, float wave, float edge, float e) {
    vec3 ink = mix(CREAM(vec3(1.0, 0.95, 0.87)), c, 0.20);
    float line = (1.0 - smoothstep(WIDE - e, WIDE + e, s.x)) * over, h = 1.0 - min(s.x / WIDE, 1.0);
    float grain = 0.84 + 0.16 * h21(floor(gl_FragCoord.xy * 0.75));
    vec3 body = mix(c * 0.92, ink, smoothstep(0.05, 0.75, h)) * (0.62 + 0.46 * h) * grain;
    float g = g_near < 0.0 ? s.x : g_near, glow = exp(-g * 24.0) * 0.34 + exp(-g * 8.0) * 0.100;
    return (body * line * (0.88 + 0.75 * wave) + c * glow * (0.80 + 1.20 * wave) * edge) * on;
}

// Look at a disc that floats: q = place on the picture (radius of the wheel = 1), tilt = how it leans,
// h = height above the ground. Gives the place on the disc.
vec2 disc(vec2 q, vec2 tilt, float h) {
    vec3 n = normalize(vec3(tilt, 1.0)), o = vec3(0.0, 0.0, 3.4), d = vec3(q, -3.4);
    vec3 P = o + d * ((h * n.z - dot(o, n)) / dot(d, n)); P.z -= h;
    vec3 u = normalize(vec3(1.0, 0.0, 0.0) - n * n.x);
    return vec2(dot(P, u), dot(P, cross(n, u)));
}

// Time in one design: x = number, y = seconds, z = written 0..1, w = blown away 0..1
vec4 course(float clock, float span) {
    float n = floor(clock / span), t = clock - n * span;
    return vec4(n, t, clamp(t / 5.2, 0.0, 1.0), clamp((t - (span - 3.4)) / 3.2, 0.0, 1.0));
}
vec2 drift(vec2 q, float n, float gone) {                  // the wind takes the powder
    if (gone <= 0.0) return q;
    vec2 w = q * 3.2 + n; return q + gone * gone * 0.16 * (vec2(vnoise(w), vnoise(w + 19.0)) - vec2(0.62, 0.42));
}
float left(vec2 q, float n, float gone) {
    if (gone <= 0.0) return 1.0;
    return smoothstep(gone * 1.25 - 0.18, gone * 1.25 + 0.02, 0.62 * h21(floor(q * 190.0)) + 0.38 * vnoise(q * 7.0 + n) + 0.10);
}

// One kolam: middle, radius, its own clock and brightness.
vec3 kolam(vec2 q, float clock, float turn, float light, float e) {
    float reach = length(q);
    if (reach > 1.75) return vec3(0.0);
    vec4 k = course(clock, SPAN); float n = k.x, t = k.y, write = k.z, gone = k.w;
    q *= rot(turn) / (1.0 + 0.012 * sin(clock * 0.45) + 0.05 * gone * gone);
    q = drift(q, n, gone);
    vec4 s = design(q, n, clock); float over = g_over, a = atan(q.y, q.x);
    vec3 c = powder(n, s.z, a, clock);
    // the pen: from the middle outward, opening like a flower
    float place = s.z * 0.90 + 0.10 * (0.5 + 0.5 * cos(a * 8.0 + s.z * 5.0)), pen = write * 1.12;
    float on = smoothstep(0.0, 0.030, pen - place) * left(q, n, gone), tip = exp(-pow((place - pen) / 0.022, 2.0)) * step(write, 0.999);
    float wave = exp(-pow((s.z - fract((clock - 5.0) / 6.5) * 1.5 + 0.15) / 0.13, 2.0)) * smoothstep(5.0, 6.5, t);
    float edge = smoothstep(1.36, 1.00, reach) * pow(1.0 - smoothstep(0.02, 0.72, s.w), 1.6);
    vec3 col = stroke(s, over, c, on, wave, edge, e);
    float line = 1.0 - smoothstep(WIDE - e, WIDE + e, s.x);
    col += (CREAM(vec3(1.0, 0.95, 0.86)) * line * 1.2 + c * exp(-s.x * 16.0) * 1.3) * tip * edge;
    // the dots are there first, then the line comes
    float dots = smoothstep(0.0, 0.10, write * 1.7 - s.z * 0.55) * (1.0 - gone), dr = 0.0175;
    col += (mix(CREAM(vec3(1.0, 0.95, 0.86)), c, 0.35) * (1.0 - smoothstep(dr - e, dr + e, s.y)) * 0.90 + c * exp(-s.y * 24.0) * 0.18 * edge) * dots;
    col += c * 0.050 * exp(-reach * reach * 2.4) * smoothstep(0.0, 0.5, write) * (1.0 - gone);
    return col * light;
}

// The braid: two lines that wind around a ring of dots.
vec3 braid(vec2 q, float clock, float light, float e) {
    float l = length(q); if (l < 0.55 || l > 1.02) return vec3(0.0);
    vec4 k = course(clock, 29.0); float n = k.x, write = k.z, gone = k.w;
    q = drift(q, n, gone); l = length(q);
    float N = 20.0 + 4.0 * floor(3.99 * h11(n + 5.0)), a = atan(q.y, q.x), A = 0.785, B = 0.046;
    float th = a * N * 0.5, c0 = cos(th), sl = B * N * 0.5 * sin(th) / l, f = 1.0 / sqrt(1.0 + sl * sl);
    float x = abs(l - A - B * c0) * f, y = abs(l - A + B * c0) * f;
    bool first = mod(floor(th / PI), 2.0) < 0.5; float up = first ? x : y, lo = first ? y : x;
    float over = 1.0, near = min(up, lo), x1 = up;
    if (lo < up && up > WIDE * 1.5) { x1 = lo; over = smoothstep(WIDE * 2.0, WIDE * 2.5, up); }
    float b = mod(a, TAU / N) - PI / N;                      // dots stand in the eyes
    b = mod(a + PI / N, TAU / N) - PI / N;
    vec4 s = vec4(x1, length(vec2(l * cos(b) - A, l * sin(b))), 0.8, 0.0);
    float rim = min(abs(l - 0.700), abs(l - 0.870)); if (rim < near) { s.x = rim + WIDE * 0.45; near = s.x; over = 1.0; }
    g_near = near;
    vec3 c = powder(n * 2.0 + 2.0, 0.5 + 0.5 * sin(a * 2.0), a, clock);
    float go = fract(a / TAU + 0.25), pen = write * 1.06, on = smoothstep(0.0, 0.02, pen - go) * left(q, n, gone);
    float tip = exp(-pow((go - pen) / 0.010, 2.0)) * step(write, 0.999), wave = pow(0.5 + 0.5 * cos(a * 2.0 - clock * 0.8), 14.0);
    float edge = smoothstep(0.58, 0.68, l) * smoothstep(1.00, 0.90, l);
    vec3 col = stroke(s, over, c, on, wave, edge, e) + c * exp(-s.x * 18.0) * 1.5 * tip;
    col += mix(CREAM(vec3(1.0, 0.95, 0.86)), c, 0.35) * (1.0 - smoothstep(0.012 - e, 0.012 + e, s.y)) * 0.85 * on;
    return col * light;
}

// The petals of the rim, each with a dot at its tip.
vec3 rim(vec2 q, float clock, float light, float e) {
    float l = length(q); if (l < 0.80 || l > 1.30) return vec3(0.0);
    vec4 k = course(clock, 37.0); float n = k.x, write = k.z, gone = k.w;
    q = drift(q, n, gone); l = length(q);
    float N = 24.0 + 4.0 * floor(3.99 * h11(n + 9.0)), a = atan(q.y, q.x), open = 1.0 - pow(1.0 - write, 3.0), w = 2.7 / N;
    float d = petal(q, N, 0.885, 0.885 + 0.150 * open + 0.001, w * 0.46);
    d = min(d, petal(q * rot(PI / N), N, 0.885, 0.885 + 0.215 * open + 0.001, w * 0.42));
    float b = mod(a, TAU / N) - PI / N;
    g_near = -1.0; vec4 s = vec4(d + WIDE * 0.35, length(vec2(l * cos(b) - 0.885 - 0.245 * open, l * sin(b))), 1.0, 0.0);
    vec3 c = powder(n * 2.0 + 4.0, 0.5 + 0.5 * cos(a * 3.0), a, clock);
    float on = smoothstep(0.0, 0.15, write) * left(q, n, gone), wave = pow(0.5 + 0.5 * cos(a + clock * 0.6), 18.0);
    float edge = smoothstep(0.80, 0.88, l) * smoothstep(1.28, 1.10, l);
    vec3 col = stroke(s, 1.0, c, on, wave, edge, e);
    col += (mix(CREAM(vec3(1.0, 0.95, 0.86)), c, 0.3) * (1.0 - smoothstep(0.010 - e, 0.010 + e, s.y)) * 0.9 + c * exp(-s.y * 40.0) * 0.25 * edge) * on;
    return col * light;
}

// Braid and petals of the wheel; with the heart they are at three heights, each leans and turns in its own way.
vec3 wheel(vec2 q, vec2 w, float T, float spin, float light, float e) {
    if (length(q) > 1.6) return vec3(0.0);
    vec3 col = rim(disc(q, w * 1.25, -0.10) * rot(-spin * 0.55), T * 0.97 + 61.0, 0.62 * light, e);
    col += braid(disc(q, -w * 0.8, 0.00) * rot(spin * 0.80), T * 1.03 + 37.0, 0.86 * light, e);
    return col;
}

void main() {
    float asp = u_res.x / u_res.y, px = 1.0 / u_res.y;
    vec2 p = gl_FragCoord.xy * px;
    float right = asp - u_side, T = u_time + 400.0 * fract(u_seed * 0.137);

    // the ground: swept earth before sunrise, a little light from an oil lamp at the side
    float n1 = vnoise(p * 3.1 + 7.0), n2 = vnoise(p * 41.0), n3 = h21(gl_FragCoord.xy);
    vec3 col = mix(vec3(0.020, 0.012, 0.026), vec3(0.046, 0.020, 0.032), n1) * (0.86 + 0.18 * n2 + 0.10 * n3);
    float lamp = length((p - vec2(right + 0.02, -0.06)) * vec2(0.8, 1.0));
    col += vec3(0.20, 0.080, 0.022) * exp(-lamp * 2.6) * (0.92 + 0.05 * sin(u_time * 3.1) + 0.03 * sin(u_time * 7.7));
#ifdef VAANAM_THEME
    col = vec3(0.0);                                       // the ground of the theme stays flat and exact
#endif

    float L = 1.0 + 0.22 * u_energy, big = min(0.455, 0.30 * right + 0.05), spin = T * 0.105 + u_spin;
    vec2 mid = vec2(right - big - 0.060, 0.50) + vec2(0.010 * sin(T * 0.11), 0.008 * sin(T * 0.17));

    // far behind: one very large kolam, out of focus
    vec2 far = (p - mid) * rot(T * 0.018) / 1.35; g_own = false; vec4 fs = loops6(far, floor(T / 90.0) + 3.0);
    float fade = smoothstep(0.0, 0.08, fract(T / 90.0)) * smoothstep(1.0, 0.92, fract(T / 90.0));
    col += mix(u_c2, tint(floor(T / 90.0)), 0.5) * (1.0 - smoothstep(0.0, 0.030, fs.x)) * (1.0 - smoothstep(0.0, 0.5, fs.w)) * 0.085 * fade;

    float R = big / 1.10; vec2 lean = 0.26 * vec2(sin(T * 0.21), cos(T * 0.17));
    col += wheel((p - mid) / R, lean, T, spin, L, px / R);
    // The heart and the small ones: other designs, their own time, quieter; they float slowly. They never touch
    // each other, so only the nearest one is drawn at a pixel (the program stays short and starts fast).
    float room = right - 2.0 * big - 0.05, lq = smoothstep(0.10, 0.34, room), sx = asp - 0.5 * u_side;
    vec4 k = vec4(0.40 * room + 0.012 * sin(T * 0.09), 0.215 + 0.014 * sin(T * 0.13), 0.150, 0.40 * lq * L), c = k;    // x, y, radius, light
    vec3 z = vec3(T * 0.86 + 71.0, -T * 0.13, 0.0);                                                              // clock, angle, how it leans
    c = vec4(0.46 * room + 0.014 * sin(T * 0.08 + 2.0), 0.775 + 0.012 * sin(T * 0.12 + 1.0), 0.125, 0.26 * lq * L);
    if (length(p - c.xy) * k.z < length(p - k.xy) * c.z) { k = c; z = vec3(T * 0.93 + 143.0, T * 0.15, 2.0); }
    if (u_side > 0.05) {
        c = vec4(sx, 0.25 + 0.012 * sin(T * 0.10), 0.150, 0.55);
        if (length(p - c.xy) * k.z < length(p - k.xy) * c.z) { k = c; z = vec3(T * 0.90 + 215.0, T * 0.12, 4.0); }
        c = vec4(sx, 0.76 + 0.012 * sin(T * 0.12), 0.130, 0.45);
        if (length(p - c.xy) * k.z < length(p - k.xy) * c.z) { k = c; z = vec3(T * 0.97 + 290.0, -T * 0.12, 6.0); }
    }
    vec2 q = disc((p - k.xy) / k.z, 0.34 * vec2(cos(T * 0.23 + z.z), sin(T * 0.19 + z.z)), 0.0);
    if (length(p - mid) * k.z < length(p - k.xy) * R * 0.66) { q = disc((p - mid) / R, lean, 0.10) / 0.660; z = vec3(T, -spin, 0.0); k = vec4(mid, R * 0.660, L); }
    col += kolam(q, z.x, z.y, k.w, px / k.z);

    // powder in the air, caught by the light
    for (int i = 0; i < 14; i++) {
        float f = float(i); vec2 r = h22(vec2(f, 3.0)); float z = 0.4 + 0.6 * h11(f + 8.0);
        vec2 c = vec2(fract(r.x + u_time * 0.0040 * z + 0.02 * sin(u_time * 0.12 + f)) * asp, fract(r.y + u_time * 0.0062 * z));
        col += CREAM(vec3(1.0, 0.80, 0.58)) * exp(-pow(length(p - c) / (0.0016 + 0.0022 * z), 2.0)) * 0.16 * z * (0.6 + 0.4 * sin(u_time * 0.7 + f * 2.1));
    }

    float top = max(col.r, max(col.g, col.b)), soft = min(top, 0.72) + 0.28 * (1.0 - exp(-max(top - 0.72, 0.0) / 0.28));
    col = mix(col * (soft / max(top, 1e-4)), min(col, vec3(1.0)), smoothstep(1.1, 2.0, top));
    vec2 v = gl_FragCoord.xy / u_res - 0.5; col *= 1.0 - 0.30 * smoothstep(0.32, 0.86, length(v));
    col += (n3 - 0.5) / 255.0;
    fragColor = vec4(max(col, 0.0), 1.0);
}
