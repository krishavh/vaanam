// Aurora: polar night sky with layered curtains, vertical rays, stars, and a calm lake.

float hash21(vec2 p) {
    vec3 p3 = fract(vec3(p.xyx) * 0.1031);
    p3 += dot(p3, p3.yzx + 33.33);
    return fract((p3.x + p3.y) * p3.z);
}

vec2 hash22(vec2 p) {
    vec3 p3 = fract(vec3(p.xyx) * vec3(0.1031, 0.1030, 0.0973));
    p3 += dot(p3, p3.yzx + 33.33);
    return fract((p3.xx + p3.yz) * p3.zy);
}

float noise(vec2 p) {
    vec2 i = floor(p);
    vec2 f = fract(p);
    vec2 u = f * f * f * (f * (f * 6.0 - 15.0) + 10.0);
    float a = hash21(i);
    float b = hash21(i + vec2(1.0, 0.0));
    float c = hash21(i + vec2(0.0, 1.0));
    float d = hash21(i + vec2(1.0, 1.0));
    return mix(mix(a, b, u.x), mix(c, d, u.x), u.y);
}

const mat2 ROT = mat2(0.8, 0.6, -0.6, 0.8);

float fbm(vec2 p) {
    float v = 0.0;
    float a = 0.5;
    for (int i = 0; i < 4; i++) {
        v += a * noise(p);
        p = ROT * p * 2.03 + vec2(11.7, 5.3);
        a *= 0.5;
    }
    return v / 0.9375;
}

// One aurora curtain: wavy lower edge, vertical rays, exponential fade upward.
vec4 curtain(vec2 p, float t, float seed, float baseY, float scale, float height) {
    float wx = p.x * scale + seed * 17.0;
    wx += 0.35 * fbm(vec2(wx * 0.6, t * 0.04 + seed));

    float y0 = baseY
        + 0.07 * sin(wx * 1.1 + t * 0.07 + seed * 3.0)
        + 0.05 * (noise(vec2(wx * 2.3, t * 0.05)) - 0.5)
        + 0.02 * sin(wx * 5.0 - t * 0.11);

    float d = p.y - y0;

    // Very stretched vertical rays.
    float rays = noise(vec2(wx * 22.0, p.y * 0.8 - t * 0.05));
    rays = 0.5 * rays + 0.5 * noise(vec2(wx * 55.0 + 3.1, p.y * 1.7 + t * 0.09));
    rays = pow(rays, 1.8);

    // Slow large-scale brightness envelope along x.
    float env = smoothstep(0.25, 0.75, noise(vec2(wx * 1.4, t * 0.03 + seed * 5.0)));

    // Per-ray height.
    float h = height * (0.45 + 0.9 * noise(vec2(wx * 9.0, seed)));

    float body = smoothstep(0.0, 0.012, d) * exp(-max(d, 0.0) / h);
    float glow = (d < 0.0 ? exp(d * 42.0) : exp(-d * 14.0)) * 0.26;

    float I = (body * (0.25 + 1.15 * rays) + glow) * env;

    vec3 c = mix(u_c1, u_c2, smoothstep(0.0, 0.55, d / h));
    c = mix(c, u_c3, smoothstep(0.6, 1.8, d / h));
    c += vec3(0.25, 0.3, 0.25) * exp(-max(d, 0.0) * 40.0);

    return vec4(c * I, I);
}

float star_layer(vec2 p, float scale, float density, float bright, float t) {
    vec2 g = p * scale;
    vec2 id = floor(g);
    vec2 f = fract(g) - 0.5;
    float h = hash21(id + vec2(u_seed * 17.3));
    float present = step(1.0 - density, h);
    vec2 off = (hash22(id + vec2(5.1)) - 0.5) * 0.6;
    float d = length(f - off);
    float core = 1.0 - smoothstep(0.0, 0.07, d);
    float tw = 0.65 + 0.35 * sin(t * (0.4 + h * 1.2) + h * 6.2831);
    float b = bright * (0.25 + 0.75 * h);
    if (h > 0.975) b *= 3.0;
    return core * tw * b * present;
}

void main() {
    vec2 uv = gl_FragCoord.xy / u_res;
    float aspect = u_res.x / u_res.y;
    vec2 p = vec2(uv.x * aspect, uv.y);

    float t = u_time;

    // Sky gradient: darkest at the top, slightly lighter near the horizon.
    vec3 skyTop = u_bg * 0.55;
    vec3 skyBottom = u_bg * 2.2 + u_c2 * 0.05;
    vec3 col = mix(skyBottom, skyTop, smoothstep(0.0, 1.0, uv.y));

    // Four curtains, back to front.
    vec4 a1 = curtain(p, t * 0.80, 0.0, 0.36, 1.9, 0.20);
    vec4 a2 = curtain(p, t * 0.90, 3.7, 0.44, 1.4, 0.28);
    vec4 a3 = curtain(p, t * 1.00, 7.1, 0.54, 1.0, 0.36);
    vec4 a4 = curtain(p, t * 1.10, 11.3, 0.66, 0.7, 0.42);

    vec3 aurora = a1.rgb * 0.45 + a2.rgb * 0.65 + a3.rgb * 0.90 + a4.rgb * 0.60;
    float I_total = a1.a * 0.45 + a2.a * 0.65 + a3.a * 0.90 + a4.a * 0.60;

    aurora *= (1.0 + 0.08 * u_energy);
    I_total *= (1.0 + 0.08 * u_energy);

    // Stars, hidden where the aurora is bright.
    float starVis = 1.0 - clamp(I_total * 1.5, 0.0, 1.0);
    float stars = 0.0;
    stars += star_layer(p, 60.0, 0.05, 0.85, t);
    stars += star_layer(p, 110.0, 0.07, 0.45, t);
    stars += star_layer(p, 180.0, 0.09, 0.25, t);
    stars = min(stars, 1.0);
    vec3 starCol = (u_c3 * 0.75 + u_c2 * 0.25) * 1.15;
    col += starCol * stars * starVis * smoothstep(0.12, 0.22, uv.y);

    // Aurora over the sky.
    col += aurora;

    // Horizon and mountain ridge.
    float horizon = 0.17;
    float ridge = horizon
        + 0.05 * fbm(vec2(p.x * 1.8 + u_seed, 3.0))
        + 0.02 * noise(vec2(p.x * 7.0, 9.0));

    // Mountains: near black with a thin rim light of the aurora color.
    float m = 1.0 - smoothstep(ridge - 0.004, ridge + 0.004, uv.y);
    vec3 mcol = u_bg * 0.5;
    col = mix(col, mcol, m);

    vec2 rp = vec2(p.x, ridge + 0.02);
    vec4 ra = curtain(rp, t * 1.00, 7.1, 0.54, 1.0, 0.36);
    float rim = exp(-abs(uv.y - ridge) * 180.0) * 0.25;
    col += ra.rgb * rim * 2.0;

    // Lake below the horizon: mirrored aurora, rippled.
    if (uv.y < horizon) {
        float depth = horizon - uv.y;
        float my = horizon + depth * 4.6;
        vec2 q = vec2(p.x + 0.012 * sin(p.y * 180.0 + t * 0.8) * depth * 6.0, my);

        // Only the two brightest curtains for the reflection.
        vec4 w1 = curtain(q, t * 1.00, 7.1, 0.54, 1.0, 0.36);
        vec4 w2 = curtain(q, t * 0.90, 3.7, 0.44, 1.4, 0.28);
        vec3 wcol = (w1.rgb * 0.90 + w2.rgb * 0.65) * 0.62;

        float rip = noise(vec2(p.x * 8.0, p.y * 220.0 + t * 0.4));
        wcol *= 0.85 + 0.30 * rip;

        float fade = 0.35 + 0.65 * smoothstep(0.0, horizon, uv.y);
        wcol *= fade;

        vec3 water = wcol + u_bg * 0.30;
        col = mix(col, water, 1.0 - smoothstep(horizon - 0.004, horizon, uv.y));
    }

    // Wide soft haze around the horizon, brighter with aurora.
    float haze = exp(-abs(uv.y - horizon) * 8.0) * 0.06;
    col += u_c1 * haze * (0.5 + 0.5 * I_total);

    // Subtle cursor glow.
    vec2 cuv = uv - u_cursor;
    cuv.x *= aspect;
    float cd = length(cuv);
    col += u_c1 * exp(-cd * 5.0) * 0.06 * (0.5 + 0.17 * u_energy);

    // Tone.
    col = 1.0 - exp(-col * 1.6);
    col = pow(max(col, vec3(0.0)), vec3(0.95));
    col = clamp(col, 0.0, 0.95);

    fragColor = vec4(col, 1.0);
}
