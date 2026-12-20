// Abyss: deep ocean seen from below. God rays, caustics, marine snow, depth fog.
// GLSL body only: header, uniforms and fragColor are prepended by shaderbg.py.

float hash21(vec2 p) {
    p = fract(p * vec2(123.34, 456.21));
    p += dot(p, p + 45.32);
    return fract(p.x * p.y);
}

float noise(vec2 p) {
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
    float v = 0.0;
    float a = 0.5;
    mat2 rot = mat2(0.8, 0.6, -0.6, 0.8);
    for (int i = 0; i < 5; i++) {
        v += a * noise(p);
        p = rot * p * 2.0;
        a *= 0.5;
    }
    return v;
}

// One depth layer of marine snow. Returns additive color contribution.
vec3 snowLayer(vec2 p, float scale, float speed, float t, float seed,
               float sizeMul, float brightMul, float blur) {
    vec2 q = p * scale;
    q.y += t * speed;
    vec2 cell = floor(q);
    vec2 f = fract(q);
    float h = hash21(cell + seed);
    float h2 = hash21(cell + seed + 17.3);
    vec2 dp = vec2(h, h2) * 0.7 + 0.15;
    dp.x += sin(t * 0.3 + h * 6.2831) * 0.12;
    float dist = length(f - dp);
    float r = 0.05 * sizeMul * (0.5 + h * 0.5);
    float edge = r * (1.0 + blur);
    float dotv = smoothstep(edge, r * (1.0 - blur * 0.5), dist);
    float bio = step(0.90, h2);
    vec3 col = mix(u_c2 * 0.8 + u_c1 * 0.2, u_c3, bio);
    float b = dotv * brightMul * (0.5 + 0.5 * h);
    if (bio > 0.5) {
        float pulse = 0.6 + 0.4 * sin(t * 0.7 + h * 6.2831);
        float halo = smoothstep(r * 5.0, 0.0, dist) * pulse;
        b = dotv * brightMul * 2.6 + halo * 0.32 * (1.0 + 0.25 * u_energy);
    }
    b *= step(0.50, hash21(cell + seed + 5.5));   // only half of the cells hold a particle
    return col * b;
}

void main() {
    vec2 uv = gl_FragCoord.xy / u_res;
    float aspect = u_res.x / u_res.y;
    vec2 p = vec2((uv.x - 0.5) * aspect, uv.y);
    float t = u_time + u_seed * 10.0;
    float energy = u_energy;
    float speed = 1.0;
    float bright = 1.0 + energy * 0.08;

    // Water gradient: deep base to lighter upper water.
    vec3 col = mix(u_bg, u_c2 * 0.55 + u_c1 * 0.08, pow(uv.y, 1.6));
    // Bright pool of surface light at top center.
    col += (u_c1 * 0.5 + vec3(0.1)) *
           exp(-length((p - vec2(0.0, 1.06)) * vec2(0.75, 1.5)) * 2.3) * 1.25;

    // Caustics near the surface (upper 40%).
    vec2 cp = mod(p * 6.2831853 * 0.85, 6.2831853) - 250.0;   // tileable caustic domain (needs the large offset)
    vec2 i2 = cp;
    float cc = 1.0;
    for (int n = 0; n < 4; n++) {
        float tt = t * 0.5 * (1.0 - 3.5 / float(n + 1));
        i2 = cp + vec2(cos(tt - i2.x) + sin(tt + i2.y),
                       sin(tt - i2.y) + cos(tt + i2.x));
        cc += 1.0 / length(vec2(cp.x / (sin(i2.x + tt) / 0.005),
                                cp.y / (cos(i2.y + tt) / 0.005)));
    }
    cc = 1.17 - pow(cc / 4.0, 1.4);
    float caust = pow(abs(cc), 8.0);
    float caustMask = smoothstep(0.38, 1.0, uv.y);
    caust = min(caust, 1.5);
    col += u_c1 * caust * 0.22 * caustMask;

    // God rays from a slowly swaying origin above the frame.
    vec2 o = vec2(0.15 * sin(t * 0.03), 1.35);
    vec2 d = p - o;
    float ang = atan(d.x, -d.y);
    float r1 = noise(vec2(ang * 9.0 + t * 0.05, 1.0 + u_seed));
    float r2 = noise(vec2(ang * 23.0 - t * 0.08, 5.0 + u_seed));
    float rays = pow(r1 * 0.65 + r2 * 0.35, 2.2);
    float falloff = exp(-length(d) * 1.35) * smoothstep(1.1, 0.2, abs(ang));
    // Caustics modulate the rays by +-20%.
    float rayMod = 1.0 + (caust * caustMask - 0.5) * 0.4;
    col += (u_c1 * 0.85 + vec3(0.06)) * rays * falloff * 3.0 * rayMod;

    // Marine snow: three depth layers.
    vec3 snow = vec3(0.0);
    snow += snowLayer(p, 14.0, 0.12 * speed, t, 1.0, 1.6, 0.8, 1.0);
    snow += snowLayer(p, 24.0, 0.22 * speed, t, 2.0, 1.0, 1.0, 0.7);
    snow += snowLayer(p, 40.0, 0.35 * speed, t, 3.0, 0.6, 1.2, 0.5);
    col += snow * bright;

    // Depth fog: far bottom corners fade to u_bg.
    float fog = smoothstep(0.0, 0.55, length(vec2((uv.x - 0.5) * 1.4, uv.y - 0.0)));
    col = mix(col, u_bg, fog * 0.55);

    // Two large soft dark silhouettes rising from the bottom corners.
    float sway = sin(t * 0.05) * 0.02;
    vec2 sp1 = vec2(p.x + 0.55 + sway, p.y * 1.2);
    float s1 = fbm(sp1 * 2.2 + vec2(0.0, t * 0.01));
    float sil1 = smoothstep(0.45, 0.62, s1) * smoothstep(0.55, 0.0, uv.y) *
                 smoothstep(0.0, 0.35, 0.5 - uv.x);
    vec2 sp2 = vec2(p.x - 0.55 - sway, p.y * 1.2);
    float s2 = fbm(sp2 * 2.2 + vec2(3.7, t * 0.01));
    float sil2 = smoothstep(0.45, 0.62, s2) * smoothstep(0.55, 0.0, uv.y) *
                 smoothstep(0.0, 0.35, uv.x - 0.5);
    float sil = clamp(sil1 + sil2, 0.0, 1.0);
    col = mix(col, u_bg * 0.6, sil * 0.85);

    // Subtle cursor glow.
    vec2 cuv = u_cursor;
    float cglow = exp(-length((uv - cuv) * vec2(aspect, 1.0)) * 3.5);
    col += u_c1 * cglow * 0.12;

    // Gentle filmic curve.
    col = 1.0 - exp(-col * 1.5);
    fragColor = vec4(col, 1.0);
}
