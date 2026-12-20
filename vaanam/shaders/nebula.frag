// Nebula: deep space gas clouds with domain-warped fbm, filaments, dust lanes and layered stars.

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

float vnoise(vec2 p) {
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
    float norm = 0.0;
    for (int i = 0; i < 5; i++) {
        v += a * vnoise(p);
        norm += a;
        p = ROT * p * 2.02 + vec2(11.7, 5.3);
        a *= 0.5;
    }
    return v / norm;
}

float star_layer(vec2 p, float scale, float density, float bright, float drift) {
    vec2 g = p * scale + vec2(drift, 0.0);
    vec2 id = floor(g);
    vec2 f = fract(g) - 0.5;
    float h = hash21(id + vec2(u_seed * 17.3));
    float present = step(1.0 - density, h);
    vec2 off = (hash22(id + vec2(5.1)) - 0.5) * 0.6;
    float d = length(f - off);
    float core = 1.0 - smoothstep(0.0, 0.06, d);
    float tw = 0.65 + 0.35 * sin(u_time * (0.4 + h * 1.2) + h * 6.2831);
    return core * tw * bright * (0.25 + 0.75 * h) * present;
}

float bright_star(vec2 p, float scale, float density) {
    vec2 g = p * scale;
    vec2 id = floor(g);
    vec2 f = fract(g) - 0.5;
    float h = hash21(id + vec2(u_seed * 7.1 + 3.3));
    float present = step(1.0 - density, h);
    vec2 off = (hash22(id + vec2(2.7)) - 0.5) * 0.5;
    float d = length(f - off);
    float core = exp(-d * d * 700.0);
    float halo = exp(-d * 18.0) * 0.3;
    float tw = 0.6 + 0.4 * sin(u_time * (0.3 + h * 0.9) + h * 6.2831);
    return (core + halo) * tw * present * (0.4 + 0.6 * h);
}

void main() {
    vec2 uv = gl_FragCoord.xy / u_res;
    float aspect = u_res.x / u_res.y;
    vec2 p = (gl_FragCoord.xy - 0.5 * u_res) / u_res.y;

    float t = u_time;

    // Very slow rotation and drift of the whole field.
    float ang = t * 0.004;
    float ca = cos(ang);
    float sa = sin(ang);
    mat2 R = mat2(ca, -sa, sa, ca);
    vec2 q = R * p * 1.5 + vec2(u_seed * 13.7, u_seed * 7.3);
    q += vec2(t * 0.006, t * 0.004);

    // Two-level domain warp.
    vec2 w1 = vec2(
        fbm(q + vec2(0.0, t * 0.020)),
        fbm(q + vec2(5.2, 1.3 - t * 0.015))
    );
    vec2 w2 = vec2(
        fbm(q + 3.0 * w1 + vec2(1.7, 9.2)),
        fbm(q + 3.0 * w1 + vec2(8.3, 2.8))
    );
    float n = fbm(q + 2.6 * w2);

    // Wide diagonal band from lower-left to upper-right, plus a weaker second lobe.
    float bd = dot(p, normalize(vec2(-0.5, 0.86)));
    float band = exp(-bd * bd * 3.1);
    float bd2 = dot(p, normalize(vec2(0.72, 0.69)));
    band = max(band, 0.45 * exp(-bd2 * bd2 * 3.2));

    // Density and hot cores.
    float dens = smoothstep(0.40, 0.90, n * (0.40 + 0.85 * band));
    float core = smoothstep(0.52, 0.92, n * (0.3 + 1.0 * band));

    // Bright thin filaments.
    float rid = 1.0 - abs(2.0 * fbm(q * 2.1 + 2.0 * w2 + 7.0) - 1.0);
    rid = pow(rid, 5.0);

    // Dark dust lanes.
    float dust = smoothstep(0.48, 0.78, fbm(q * 0.9 + 1.6 * w1 + 21.0));

    // Color build-up.
    vec3 col = u_bg;
    float hue = smoothstep(0.36, 0.64, fbm(q * 0.55 + 60.0));   // slow drift between the two gas colors
    vec3 gas = mix(u_c2 * 1.15, mix(u_c2, u_c1, 0.55), hue);
    col += gas * dens * 0.50;
    col += u_c1 * dens * dens * (0.35 + 0.9 * length(w2 - 0.5)) * mix(0.45, 0.85, hue);
    col += mix(u_c1, u_c3, 0.85) * pow(core, 2.5) * 1.0;
    col += (u_c1 * 0.6 + u_c2 * 0.4) * rid * dens * 0.55;
    col *= 1.0 - 0.80 * dust * (0.35 + 0.65 * band);

    // Faint large-scale color wash so empty space is not flat.
    col += u_c2 * 0.03 * fbm(p * 0.7 + 40.0);

    // Stars, dimmed by gas and dust.
    float starVis = (1.0 - 0.85 * dens) * (1.0 - 0.70 * dust);
    float stars = 0.0;
    stars += star_layer(p, 30.0, 0.06, 0.95, t * 0.14);
    stars += star_layer(p, 62.0, 0.08, 0.55, t * 0.05);
    stars += star_layer(p, 118.0, 0.10, 0.30, 0.0);
    stars = min(stars, 1.1);
    vec3 starCol = (u_c3 * 0.55 + u_c2 * 0.45) * 1.25;
    col += starCol * stars * starVis;

    // Rare bright stars with a soft halo.
    float bs = bright_star(p, 5.0, 0.04);
    col += (u_c3 * 0.7 + u_c2 * 0.3) * bs * starVis * 0.9;

    // Subtle cursor glow.
    vec2 cuv = uv - u_cursor;
    cuv.x *= aspect;
    float cd = length(cuv);
    col += u_c1 * exp(-cd * 4.5) * 0.06 * (0.5 + 0.17 * u_energy);

    // Energy raises brightness a little.
    col *= 1.0 + 0.08 * u_energy;

    // Tone curve.
    col = 1.0 - exp(-col * 1.5);

    // Fine dither against banding.
    col += (hash21(gl_FragCoord.xy + vec2(u_seed * 31.7)) - 0.5) * 0.003;
    col = clamp(col, 0.0, 0.95);

    fragColor = vec4(col, 1.0);
}
