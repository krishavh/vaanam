// Horizon: retro sunset over an endless glowing grid.
// Dark sky, slitted sun, silhouette ridges, perspective neon floor.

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
    for (int i = 0; i < 4; i++) {
        s += a * vnoise(p);
        p = rot * p * 2.03 + 11.7;
        a *= 0.5;
    }
    return s;
}

void main() {
    vec2 uv = gl_FragCoord.xy / u_res;
    float aspect = u_res.x / u_res.y;
    vec2 p = vec2((uv.x - 0.5) * aspect, uv.y);
    float t = u_time;
    float hz = 0.40;

    float energy = clamp(u_energy, 0.0, 1.0);
    float speed = 1.0;
    float bright = 1.0 + energy * 0.08;

    vec3 col = u_bg;

    if (p.y >= hz) {
        // ---- SKY ----
        float sy = (p.y - hz) / (1.0 - hz);
        vec3 sky = mix(u_c1 * 0.55 + u_c2 * 0.10, u_bg, pow(sy, 0.55));

        // Stars in the upper half, fading in with height.
        vec2 sp = p * 78.0 + u_seed * 17.0;
        vec2 si = floor(sp);
        vec2 sf = fract(sp);
        vec2 sr = hash22(si);
        float sdist = length(sf - sr);
        float star = smoothstep(0.075, 0.0, sdist);
        float tw = 0.55 + 0.45 * sin(t * 0.7 + hash21(si + 3.1) * 6.2831);
        float sfade = smoothstep(0.28, 0.85, sy);
        sky += vec3(0.85, 0.92, 1.0) * star * tw * sfade * 0.55;

        // Three thin dark cloud bands, warped and drifting.
        float cloud = 0.0;
        float cloudEdge = 0.0;
        for (int i = 0; i < 3; i++) {
            float fi = float(i);
            float cy = 0.50 + fi * 0.15;
            float warp = (fbm(vec2(p.x * 2.2 + t * 0.015 * speed + fi * 7.3,
                                   cy * 3.0 + u_seed * 5.0)) - 0.5) * 0.07;
            float d = sy - (cy + warp);
            float band = smoothstep(0.030, 0.0, abs(d)) * (0.55 + 0.45 * fbm(vec2(p.x * 3.0 - t * 0.01, fi * 11.0)));
            cloud = max(cloud, band);
            float le = smoothstep(0.0, 0.02, -d) * smoothstep(0.075, 0.02, -d);
            cloudEdge = max(cloudEdge, le * band);
        }
        sky *= 1.0 - 0.50 * cloud;
        sky += u_c2 * cloudEdge * 0.10;

        // ---- SUN ----
        vec2 c = vec2(0.0, hz + 0.13);
        float r = 0.23;
        float sd = length(p - c) - r;
        float disc = smoothstep(0.004, -0.004, sd);
        vec3 sunCol = mix(u_c1, u_c2, smoothstep(c.y - r, c.y + r, p.y)) * 1.15;

        // Horizontal slits in the lower 60 percent of the disc.
        float k = (c.y + 0.15 * r - p.y) / (1.15 * r);
        float stripe = fract(k * 7.0 - t * 0.03 * speed);
        float cutMask = (1.0 - smoothstep(k * 0.75 - 0.02, k * 0.75 + 0.02, stripe))
                      * smoothstep(0.0, 0.02, k);
        float sunMask = disc * (1.0 - cutMask);

        vec3 glow = exp(-max(sd, 0.0) * 9.0) * 0.45 * mix(u_c1, u_c2, 0.4)
                  + exp(-max(sd, 0.0) * 2.5) * 0.18 * u_c1;
        sky += glow;
        sky = mix(sky, sunCol, sunMask);

        // ---- MOUNTAINS ----
        float midFade = smoothstep(0.08, 0.5, abs(p.x));
        float mhFar = (0.055 + 0.10 * fbm(vec2(p.x * 3.1 + u_seed * 5.0, 1.7))) * midFade;
        float mhNear = (0.035 + 0.075 * fbm(vec2(p.x * 5.3 + u_seed * 9.0 + 3.0, 4.3))) * midFade;

        float yFar = hz + mhFar;
        float yNear = hz + mhNear;

        vec3 farCol = u_bg * 1.6 + u_c1 * 0.06;
        vec3 nearCol = u_bg * 0.8;

        float farMask = smoothstep(0.003, -0.003, p.y - yFar);
        float nearMask = smoothstep(0.003, -0.003, p.y - yNear);

        // Thin rim light along each ridge.
        float farRim = exp(-abs(p.y - yFar) * 140.0) * 0.55;
        float nearRim = exp(-abs(p.y - yNear) * 180.0) * 0.45;

        sky = mix(sky, farCol, farMask);
        sky += u_c1 * farRim * farMask;
        sky = mix(sky, nearCol, nearMask);
        sky += u_c1 * nearRim * nearMask;

        col = sky;
    } else {
        // ---- GROUND ----
        float dz = hz - p.y;
        float z = 0.22 / max(dz, 1e-3);
        vec2 g = vec2(p.x * z * 5.2, z * 2.4 + t * 0.6 * speed);

        vec2 d2 = abs(fract(g - 0.5) - 0.5);
        vec2 fw = fwidth(g);
        vec2 ln = smoothstep(fw * 1.5 + 0.028, vec2(0.0), d2);
        float line = max(ln.x, ln.y);
        vec2 gl = exp(-d2 * 7.0);

        float fade = smoothstep(0.0, 0.10, dz);
        float moire = 1.0 - smoothstep(0.35, 0.75, max(fw.x, fw.y));
        float lineGain = 0.85 * (1.0 + energy * 0.10);

        vec3 ground = u_bg * 0.6;
        ground += u_c3 * (line * lineGain * moire + max(gl.x, gl.y) * 0.12) * fade;

        // Sun reflection column, broken by ripples.
        float ripple = 0.6 + 0.4 * sin(z * 6.0 - t * 2.0 * speed);
        float refl = exp(-p.x * p.x * 30.0) * exp(-dz * 5.0) * 0.30 * ripple;
        ground += mix(u_c1, u_c2, 0.5) * refl;

        // Haze line right at the horizon.
        ground += u_c1 * 0.5 * exp(-dz * 60.0);

        col = ground;
    }

    // Subtle wide cursor glow.
    vec2 cuv = vec2(u_cursor.x, u_cursor.y);
    float cd = length((p - vec2((cuv.x - 0.5) * aspect, cuv.y)) * vec2(1.0, 1.4));
    col += mix(u_c1, u_c2, 0.5) * exp(-cd * 5.0) * 0.10;

    col *= bright;

    // Gentle filmic curve.
    col = 1.0 - exp(-col * 1.4);

    fragColor = vec4(col, 1.0);
}
