// Void: minimal drifting light pools, haze bands, slow stars, rare shooting star.

float hash12(vec2 p) {
    vec3 p3 = fract(vec3(p.xyx) * 0.1031);
    p3 += dot(p3, p3.yzx + 33.33);
    return fract((p3.x + p3.y) * p3.z);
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
    float a = hash12(i);
    float b = hash12(i + vec2(1.0, 0.0));
    float c = hash12(i + vec2(0.0, 1.0));
    float d = hash12(i + vec2(1.0, 1.0));
    return mix(mix(a, b, u.x), mix(c, d, u.x), u.y);
}

const mat2 ROT = mat2(0.8, 0.6, -0.6, 0.8);

float fbm(vec2 p) {
    float s = 0.0;
    float a = 0.5;
    for (int i = 0; i < 4; i++) {
        s += a * vnoise(p);
        p = ROT * p * 2.02 + 17.3;
        a *= 0.5;
    }
    return s;
}

// One layer of cell-hashed round stars, drifting very slowly.
float star_layer(vec2 p, float scale, float drift, float seedoff) {
    vec2 q = p * scale + vec2(u_time * drift, u_time * drift * 0.6) * scale + seedoff;
    vec2 cell = floor(q);
    vec2 f = fract(q);
    vec2 rnd = hash22(cell);
    vec2 pos = 0.2 + 0.6 * rnd;
    float d = length(f - pos);
    float h1 = hash12(cell + 1.7);
    float present = step(0.70, h1);
    float h2 = hash12(cell + 5.3);
    float bright = mix(0.15, 0.80, h2 * h2);
    float tw = 0.70 + 0.30 * sin(u_time * (0.5 + h2 * 1.2) + h1 * 60.0);
    float core = exp(-d * d * 420.0);
    float halo = exp(-d * d * 45.0) * step(0.96, hash12(cell + 9.1)) * 0.35;
    return present * bright * tw * (core + halo);
}

// Rare shooting star: one every 25 s, active for 1.2 s.
float shooting(vec2 p) {
    float k = floor(u_time / 25.0);
    float ph = fract(u_time / 25.0) * 25.0;
    if (ph > 1.2) return 0.0;
    vec2 h = hash22(vec2(k, 3.7));
    vec2 h2 = hash22(vec2(k, 9.1));
    vec2 start = vec2(mix(-0.7, 0.7, h.x), mix(0.15, 0.45, h.y));
    float dirx = (h2.x < 0.5) ? 1.0 : -1.0;
    vec2 dir = normalize(vec2(dirx * 0.9, -0.6));
    vec2 head = start + dir * (0.9 * ph);
    vec2 tail = head - dir * 0.25;
    vec2 pa = p - tail;
    vec2 ba = head - tail;
    float hh = clamp(dot(pa, ba) / dot(ba, ba), 0.0, 1.0);
    float d = length(pa - ba * hh);
    float line = exp(-d * d / (0.0015 * 0.0015 * 3.0));
    float tailfade = hh * hh;
    float life = smoothstep(0.0, 0.15, ph) * smoothstep(1.2, 0.85, ph);
    return line * tailfade * life;
}

void main() {
    vec2 uv = gl_FragCoord.xy / u_res;
    float aspect = u_res.x / u_res.y;
    vec2 p = vec2((uv.x - 0.5) * aspect, uv.y - 0.5);

    float e = clamp(u_energy, 0.0, 1.0);
    float tt = u_time;

    vec3 col = u_bg;

    // Two wide drifting light pools.
    vec2 a = 0.45 * vec2(sin(tt * 0.021), cos(tt * 0.017));
    col += u_c2 * 0.22 * exp(-dot(p - a, p - a) * 2.2);
    vec2 b = 0.55 * vec2(cos(tt * 0.013 + 2.0), sin(tt * 0.019 + 1.0));
    col += u_c1 * 0.14 * exp(-dot(p - b, p - b) * 1.6);

    // Haze bands.
    float hz = fbm(vec2(p.x * 0.8 + tt * 0.006, p.y * 5.0 + u_seed));
    col += u_c2 * 0.06 * smoothstep(0.4, 0.8, hz);

    // Stars: two slow layers.
    float s1 = star_layer(p, 12.0, 0.002, u_seed * 3.1);
    float s2 = star_layer(p, 22.0, 0.004, u_seed * 7.3 + 11.0);
    col += u_c3 * (s1 + s2 * 0.7);

    // Shooting star.
    col += u_c3 * shooting(p) * 0.9;

    // Subtle glow near the text cursor.
    vec2 cp = vec2((u_cursor.x - 0.5) * aspect, u_cursor.y - 0.5);
    col += u_c2 * 0.10 * exp(-dot(p - cp, p - cp) * 6.0);

    // Energy raises brightness a little.
    col *= 1.0 + 0.08 * e;

    col = 1.0 - exp(-col * 1.6);
    fragColor = vec4(col, 1.0);
}
