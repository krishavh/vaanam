// The kolam wheel of the web page: the same designs as the app (kolam.frag comes before this text),
// but a free camera: the page tells where the wheel is, how it leans and how far its parts stand apart.
uniform vec4 u_at;      // middle x, y (picture heights from the centre), radius, brightness
uniform mat3 u_rot;     // how the axis leans
uniform vec4 u_turn;    // angle of heart, braid, petals, far kolam
uniform vec4 u_show;    // how much of heart, braid, petals, far kolam
uniform vec4 u_clock;   // clock of heart, braid, petals; w = wind (0 calm .. 1 all blown away)
uniform vec4 u_dive;    // a second wheel inside the first: radius, brightness, clock, distance between the parts of the first
uniform vec2 u_mouse;   // pointer, 0..1

// Where the line of sight meets a floating disc. h = its height on the axis, in radii.
vec3 meet(vec2 q, vec2 lean, float h) {
    float a = lean.x, b = lean.y;
    mat3 L = mat3(cos(b), 0.0, -sin(b), 0.0, 1.0, 0.0, sin(b), 0.0, cos(b)) * mat3(1.0, 0.0, 0.0, 0.0, cos(a), sin(a), 0.0, -sin(a), cos(a));
    mat3 M = u_rot * L; vec3 n = M[2], C = u_rot[2] * h, o = vec3(0.0, 0.0, 3.6), d = vec3(q, -3.6);
    float k = dot(d, n); if (abs(k) < 0.02) return vec3(9.0, 9.0, 0.0);
    float t = dot(C - o, n) / k; if (t < 0.05) return vec3(9.0, 9.0, 0.0);
    vec3 P = o + d * t - C;
    return vec3(dot(P, M[0]), dot(P, M[1]), smoothstep(0.05, 0.30, t) * clamp(1.0 / (t * t), 0.35, 1.9));
}
float grainless(vec2 uv, float e) { return clamp(0.55 * length(fwidth(uv)), e * 0.6, 0.05); }

vec3 big(vec2 q, vec3 clock, float gap, float light, float px, float T) {
    vec2 w = 0.13 * vec2(sin(T * 0.21), cos(T * 0.17)); vec3 col = vec3(0.0), m; float e, W = u_clock.w;
    float calm = 1.0 - W;
    m = meet(q, w * 1.3, -0.10 - gap); e = grainless(m.xy, px);
    if (m.z > 0.0 && u_show.z > 0.004) col += rim(drift(m.xy * rot(u_turn.z), 3.0, W), clock.z, u_show.z * 0.66 * light * m.z, e) * left(m.xy, 3.0, W);
    m = meet(q, -w, 0.0); e = grainless(m.xy, px);
    if (m.z > 0.0 && u_show.y > 0.004) col += braid(drift(m.xy * rot(u_turn.y), 5.0, W), clock.y, u_show.y * 0.88 * light * m.z, e) * left(m.xy, 5.0, W);
    m = meet(q, w, 0.10 + gap); e = grainless(m.xy, px);
    if (m.z > 0.0 && u_show.x > 0.004) col += kolam(drift(m.xy, 7.0, W) / 0.660, clock.x, u_turn.x, u_show.x * light * m.z, e / 0.660) * left(m.xy, 7.0, W);
    return col;
}

void main() {
    float asp = u_res.x / u_res.y, px = 1.0 / u_res.y;
    vec2 s = gl_FragCoord.xy * px, p = s - vec2(asp * 0.5, 0.5);

    // night: indigo above, plum below, a few stars, a lamp somewhere low
    float n1 = vnoise(p * 2.3 + 7.0), n3 = h21(gl_FragCoord.xy);
    vec3 col = mix(vec3(0.036, 0.013, 0.030), vec3(0.008, 0.012, 0.034), smoothstep(-0.55, 0.45, p.y)) * (0.75 + 0.5 * n1);
    for (int i = 0; i < 2; i++) {
        float f = 26.0 + 22.0 * float(i); vec2 g = (p + vec2(u_time * 0.0006 * float(i + 1), 0.0)) * f, c = floor(g), r = h22(c + 40.0 * float(i));
        float k = step(0.86, h21(c + 3.7)), d = length(g - c - 0.2 - 0.6 * r) / f;
        col += vec3(0.80, 0.86, 1.00) * k * exp(-pow(d / (0.0011 + 0.0007 * r.x), 2.0)) * (0.20 + 0.34 * r.y) * (0.75 + 0.25 * sin(u_time * (0.6 + r.x) + r.y * 40.0));
    }

    // far behind, out of focus
    if (u_show.w > 0.004) {
        vec2 far = (p - u_at.xy * 0.55) * rot(u_turn.w) / 1.05; float k = floor(u_time / 90.0); g_own = false; vec4 fs = loops6(far, k + 3.0);
        col += mix(vec3(0.62, 0.24, 0.50), tint(floor(u_clock.x / SPAN) + 1.0), 0.45) * (1.0 - smoothstep(0.0, 0.034, fs.x)) * (1.0 - smoothstep(0.0, 0.5, fs.w)) * 0.10 * u_show.w * (1.0 - u_clock.w);
    }

    float R = max(u_at.z, 0.001); vec2 q = (p - u_at.xy) / R;
    if (u_at.w > 0.004) {
        col += tint(floor(u_clock.x / SPAN)) * exp(-dot(q, q) * 1.5) * 0.075 * u_at.w * (1.0 - u_clock.w);
        col += big(q, u_clock.xyz, u_dive.w, u_at.w, px / R, u_time);
    }
    if (u_dive.y > 0.004) { float r = max(u_dive.x, 0.001); col += big((p - u_at.xy) / r, u_clock.xyz + vec3(u_dive.z, 29.0, 37.0), 0.0, u_dive.y, px / r, u_time + 9.0); }

    // powder in the air; it feels the pointer a little
    vec2 mo = (u_mouse - 0.5) * 0.02;
    for (int i = 0; i < 18; i++) {
        float f = float(i); vec2 r = h22(vec2(f, 3.0)); float z = 0.4 + 0.6 * h11(f + 8.0);
        vec2 c = vec2(fract(r.x + u_time * 0.0060 * z + 0.02 * sin(u_time * 0.12 + f) + mo.x * z) * asp, fract(r.y + u_time * 0.0090 * z + mo.y * z));
        col += mix(vec3(1.0, 0.80, 0.58), tint(floor(f * 0.5)), 0.45) * exp(-pow(length(s - c) / (0.0016 + 0.0026 * z), 2.0)) * 0.20 * z * (0.6 + 0.4 * sin(u_time * 0.7 + f * 2.1));
    }

    float top = max(col.r, max(col.g, col.b)), soft = min(top, 0.72) + 0.28 * (1.0 - exp(-max(top - 0.72, 0.0) / 0.28));
    col = mix(col * (soft / max(top, 1e-4)), min(col, vec3(1.0)), smoothstep(1.1, 2.0, top));
    vec2 v = gl_FragCoord.xy / u_res - 0.5; col *= 1.0 - 0.26 * smoothstep(0.34, 0.86, length(v));
    col += (n3 - 0.5) / 255.0;
    fragColor = vec4(max(col, 0.0), 1.0);
}
