// Singularity: a black hole bending light around it.
// u_time: seconds; u_res: render size; u_energy: 0..1 activity;
// u_c1,u_c2,u_c3: theme colors; u_bg: deep background;
// u_cursor: text cursor (normalized, bottom-left); u_seed: random offset.
// The hole sits right of centre; a thin tilted accretion disc and an Einstein ring.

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

vec3 hash33(vec3 p) {
    p = fract(p * vec3(0.1031, 0.1030, 0.0973));
    p += dot(p, p.yxz + 33.33);
    return fract((p.xxy + p.yzz) * p.zyx);
}

float vnoise3(vec3 p) {
    vec3 i = floor(p);
    vec3 f = fract(p);
    vec3 u = f * f * (3.0 - 2.0 * f);
    float a = hash33(i).x;
    float b = hash33(i + vec3(1.0, 0.0, 0.0)).x;
    float c = hash33(i + vec3(0.0, 1.0, 0.0)).x;
    float d = hash33(i + vec3(1.0, 1.0, 0.0)).x;
    float e = hash33(i + vec3(0.0, 0.0, 1.0)).x;
    float f1 = hash33(i + vec3(1.0, 0.0, 1.0)).x;
    float g = hash33(i + vec3(0.0, 1.0, 1.0)).x;
    float h = hash33(i + vec3(1.0, 1.0, 1.0)).x;
    float x1 = mix(mix(a, b, u.x), mix(c, d, u.x), u.y);
    float x2 = mix(mix(e, f1, u.x), mix(g, h, u.x), u.y);
    return mix(x1, x2, u.z);
}

float fbm3(vec3 p) {
    float s = 0.0;
    float a = 0.5;
    for (int i = 0; i < 2; i++) {
        s += a * vnoise3(p);
        p = p * 2.03 + vec3(11.7, 5.3, 7.1);
        a *= 0.5;
    }
    return s;
}

const mat3 STAR_R1 = mat3(0.80, 0.60, 0.00, -0.60, 0.80, 0.00, 0.00, 0.00, 1.00);
const mat3 STAR_R2 = mat3(1.00, 0.00, 0.00, 0.00, 0.80, 0.60, 0.00, -0.60, 0.80);
const mat3 STAR_R3 = mat3(0.80, 0.00, 0.60, 0.00, 1.00, 0.00, -0.60, 0.00, 0.80);

vec3 star_layer(vec3 d, float scale, mat3 rot, vec3 off, float density, float sizePx) {
    vec3 q = rot * d * scale + off + u_seed * 13.0;
    vec3 cell = floor(q);
    vec3 f = fract(q);
    vec3 rnd = hash33(cell);
    if (rnd.x > density) return vec3(0.0);
    vec3 starPos = vec3(0.1) + rnd.yzx * 0.8;
    float dist = length(f - starPos);
    float rad = sizePx * scale / u_res.y;
    float star = 1.0 - smoothstep(0.0, rad, dist);
    float glow = 0.0;
    if (rnd.z > 0.9833) {
        glow = exp(-dist * 8.0) * 0.22;
    }
    float tw = 0.6 + 0.4 * sin(u_time * 6.2831 / (4.0 + rnd.y * 5.0) + rnd.x * 6.2831);
    vec3 tint = mix(vec3(0.8, 0.9, 1.0), vec3(1.0, 0.9, 0.7), rnd.z);
    return tint * (star + glow) * tw;
}

vec3 star_sky(vec3 d, float fade) {
    vec3 col = vec3(0.0);
    col += star_layer(d, 16.0, STAR_R1, vec3(0.0, 0.0, 0.0), 0.18, 1.2);
    col += star_layer(d, 22.0, STAR_R2, vec3(3.1, 7.7, 1.3), 0.18, 1.3);
    col += star_layer(d, 29.0, STAR_R3, vec3(5.3, 2.9, 9.1), 0.18, 1.5);
    col *= fade;
    vec3 bandNormal = normalize(vec3(0.3, 0.8, 0.5));
    float band = exp(-abs(dot(d, bandNormal)) * 4.0);
    float dust = fbm3(d * 4.0 + u_seed * 7.0);
    float rightMask = smoothstep(-0.15, 0.35, d.x);
    col += u_c2 * band * dust * 0.06 * fade * rightMask;
    return col;
}

float disc_noise(float r, float ang, float flow) {
    vec2 q = vec2(log(max(r, 0.1)) * 26.0, ang * 1.2 + flow);
    float s = 0.0;
    float a = 0.5;
    for (int i = 0; i < 3; i++) {
        vec2 iq = floor(q);
        vec2 fq = fract(q);
        vec2 uq = fq * fq * (3.0 - 2.0 * fq);
        float v00 = hash21(iq);
        float v10 = hash21(iq + vec2(1.0, 0.0));
        float v01 = hash21(iq + vec2(0.0, 1.0));
        float v11 = hash21(iq + vec2(1.0, 1.0));
        float vx1 = mix(v00, v10, uq.x);
        float vx2 = mix(v01, v11, uq.x);
        s += a * mix(vx1, vx2, uq.y);
        q = q * 2.07 + vec2(13.7, 5.3);
        a *= 0.5;
    }
    return s;
}

vec4 disc_emission(vec3 x_cross, float r, vec3 n, vec3 u, vec3 v, float energy) {
    float cosA = dot(x_cross, u) / max(r, 1e-4);
    float sinA = dot(x_cross, v) / max(r, 1e-4);
    float theta = atan(sinA, cosA);
    float omega = 0.15708 * pow(max(r / 4.5, 0.1), -1.5);
    float speed = 1.0 + energy * 0.6;
    float flow = -omega * u_time * speed;
    float nA = disc_noise(r, theta, flow);
    float nB = disc_noise(r, theta, flow + 2.3);
    float ph = u_time / 40.0;
    float a = fract(ph);
    float b = fract(ph + 0.5);
    float wa = 1.0 - abs(a * 2.0 - 1.0);
    float wb = 1.0 - abs(b * 2.0 - 1.0);
    float wsum = max(wa + wb, 1e-4);
    float nMix = (nA * wa + nB * wb) / wsum;
    float streak = mix(0.55, 1.3, clamp(nMix, 0.0, 1.0));
    float r_in = 2.6;
    float r_out = 9.5;
    float t = clamp((r - r_in) / (r_out - r_in), 0.0, 1.0);
    float fadeOut = 1.0 - smoothstep(0.35, 1.0, t);
    float edgeIn = smoothstep(r_in - 0.125, r_in + 0.125, r);
    float edgeOut = 1.0 - smoothstep(r_out - 0.25, r_out + 0.25, r);
    float softedge = edgeIn * edgeOut * fadeOut;
    float bright = 1.6 * pow(r_in / max(r, 0.1), 2.4) * softedge;
    float bcol = bright * streak;
    vec3 col = mix(u_c2, u_c1, smoothstep(0.08, 0.45, bcol));
    col = mix(col, u_c3, smoothstep(0.55, 1.25, bcol));
    vec3 emission = col * bcol;
    vec3 view_dir = normalize(vec3(0.0, 0.0, 26.0) - x_cross);
    vec3 v_dir = normalize(cross(n, x_cross));
    float dop = dot(v_dir, view_dir);
    float factor = clamp(1.175 + 0.725 * dop, 0.45, 1.9);
    emission *= factor;
    emission = mix(emission, emission * vec3(0.8, 0.9, 1.2), max(dop, 0.0) * 0.5);
    float opacity = 0.95 * softedge;
    return vec4(emission, opacity);
}

void main() {
    vec2 uv = gl_FragCoord.xy / u_res;
    float aspect = u_res.x / u_res.y;
    vec2 p = vec2((uv.x - 0.5) * aspect, uv.y - 0.5);
    float t = u_time;
    float energy = clamp(u_energy, 0.0, 1.0);

    // hole drift
    float driftT = t * 6.2831 / 90.0;
    vec2 drift = vec2(sin(driftT) * 0.012, sin(driftT * 1.5 + 1.0) * 0.012);
    vec2 c = vec2(0.40, 0.06) + drift;

    float D = 26.0;
    vec3 cam = vec3(0.0, 0.0, D);
    vec3 n = normalize(vec3(-0.4316, 0.8851, 0.1736));
    vec3 u = normalize(vec3(n.y, -n.x, 0.0));
    vec3 v = normalize(cross(n, u));

    vec2 delta = p - c;
    float d_screen = length(delta);
    float R_shadow = 2.598 / D;
    float pixel = 1.0 / u_res.y;

    vec3 col = vec3(0.0);

    float starFade = smoothstep(R_shadow * 1.2, R_shadow * 4.5, d_screen);

    if (d_screen > 0.55) {
        // cheap analytic bend
        vec3 dir = normalize(vec3(delta.x, delta.y, -1.0));
        float b = D * d_screen;
        float alpha = 2.0 / max(b, 0.1);
        vec3 perp = normalize(vec3(dir.x, dir.y, 0.0));
        vec3 bent = normalize(dir - alpha * perp);
        col = star_sky(bent, starFade);
    } else {
        // geodesic march
        vec3 x = cam;
        vec3 dir = normalize(vec3(delta.x, delta.y, -1.0));
        vec3 vdir = dir;
        vec3 cr = cross(x, vdir);
        float h2 = dot(cr, cr);
        float d_plane_prev = dot(x, n);
        vec3 acc = vec3(0.0);
        float trans = 1.0;
        bool hit_horizon = false;
        bool escaped = false;

        for (int i = 0; i < 44; i++) {
            float r = length(x);
            if (r < 1.0) { hit_horizon = true; break; }
            if (r > 45.0) { escaped = true; break; }
            float dt = 0.12 * r;
            if (r > 4.0) dt = 0.2 * r;
            if (r > 8.0) dt = 0.3 * r;
            dt = clamp(dt, 0.02, 4.0);
            vec3 accel = -1.5 * h2 * x / pow(max(r, 0.001), 5.0);
            vdir += accel * dt;
            vec3 x_new = x + vdir * dt;
            float d_plane = dot(x_new, n);
            if (d_plane * d_plane_prev < 0.0) {
                float denom = d_plane_prev - d_plane;
                if (abs(denom) > 1e-5) {
                    float tc = d_plane_prev / denom;
                    vec3 x_cross = mix(x, x_new, tc);
                    float r_cross = length(x_cross);
                    if (r_cross > 2.6 - 0.125 && r_cross < 9.5 + 0.25) {
                        vec4 em = disc_emission(x_cross, r_cross, n, u, v, energy);
                        acc += trans * em.rgb * em.a;
                        trans *= (1.0 - em.a);
                    }
                }
            }
            d_plane_prev = d_plane;
            x = x_new;
        }
        if (!hit_horizon) escaped = true;
        col = acc;
        if (escaped) {
            vec3 final_dir = normalize(vdir);
            col += trans * star_sky(final_dir, starFade);
        }
        // blend with analytic over the last 0.08
        if (d_screen > 0.47) {
            float blend = smoothstep(0.47, 0.55, d_screen);
            vec3 dir2 = normalize(vec3(delta.x, delta.y, -1.0));
            float b = D * d_screen;
            float alpha = 2.0 / max(b, 0.1);
            vec3 perp = normalize(vec3(dir2.x, dir2.y, 0.0));
            vec3 bent = normalize(dir2 - alpha * perp);
            vec3 analytic = star_sky(bent, starFade);
            col = mix(col, analytic, blend);
        }
    }

    // photon ring: one thin bright line of u_c3 melting into the glow
    float ring = exp(-abs(d_screen - R_shadow - 0.6 * pixel) * 1400.0);
    ring *= smoothstep(R_shadow - 0.75 * pixel, R_shadow + 0.75 * pixel, d_screen);
    col += mix(u_c3, vec3(1.0), 0.5) * ring * 1.0;

    // wide soft bloom around the whole disc, zero inside the shadow
    float bloom = exp(-max(0.0, d_screen - R_shadow) / 0.35) * 0.10;
    bloom *= smoothstep(R_shadow - 0.75 * pixel, R_shadow + 0.75 * pixel, d_screen);
    col += u_c1 * bloom;

    // anamorphic horizontal streak through the hole
    float streakH = exp(-abs(delta.y) * 18.0) * exp(-abs(delta.x) * 1.1) * 0.05;
    col += mix(u_c1, u_c3, 0.5) * streakH;

    // cursor glow
    vec2 cuv = vec2(u_cursor.x, u_cursor.y);
    float cd = length((p - vec2((cuv.x - 0.5) * aspect, cuv.y - 0.5)) * vec2(1.0, 1.4));
    col += mix(u_c1, u_c2, 0.5) * exp(-cd * 5.0) * 0.08;

    // filmic curve
    col = 1.0 - exp(-col * 1.15);
    col = min(col, vec3(0.97));
    fragColor = vec4(col, 1.0);
}
