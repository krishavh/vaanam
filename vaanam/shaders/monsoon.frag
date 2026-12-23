// Monsoon: a rainy night seen through window glass.
// u_time: seconds; u_res: render size; u_energy: activity 0..1;
// u_c1,u_c2,u_c3: theme colors; u_bg: deep background; u_cursor: text cursor;
// u_seed: per-start random offset.

float hash21(vec2 p) {
    p = fract(p * vec2(123.34, 456.21));
    p += dot(p, p + 45.32);
    return fract(p.x * p.y);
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
    for (int i = 0; i < 3; i++) {
        s += a * vnoise(p);
        p = rot * p * 2.03 + 11.7;
        a *= 0.5;
    }
    return s;
}

vec3 city(vec2 uv, float blur) {
    float aspect = u_res.x / u_res.y;
    vec2 p = vec2((uv.x - 0.5) * aspect, uv.y);
    float t = u_time;
    float energy = clamp(u_energy, 0.0, 1.0);
    float b = clamp(blur, 0.0, 1.0);
    float gain = 1.0 + 0.25 * energy;

    // 1. Sky: dark top, warm city glow around y = 0.34, cold blue at top
    vec3 col = u_bg * mix(0.35, 1.2, smoothstep(0.36, 1.0, uv.y));
    float hg = exp(-pow((uv.y - 0.34) / 0.18, 2.0));
    float right = smoothstep(0.2, 1.0, uv.x);
    float glowAmt = mix(0.05, 0.13, right);
    col += mix(u_c1, u_c3, 0.35) * glowAmt * hg * gain;
    float mist = exp(-pow((uv.y - 0.375) / 0.075, 2.0)) * smoothstep(0.5, 1.0, uv.x);
    col += mix(u_c1, u_c3, 0.5) * mist * 0.05 * gain;
    float topBlue = smoothstep(0.55, 1.0, uv.y);
    col += vec3(0.02, 0.03, 0.05) * topBlue * gain;

    // 2. Three building layers as soft silhouettes (no hard window squares)
    float bmask = 0.0;
    for (int L = 0; L < 3; L++) {
        float fl = float(L);
        float cols = 14.0 + fl * 9.0;
        float cx = floor(uv.x * cols + fl * 3.7 + u_seed * 5.0);
        float hcol = hash21(vec2(cx, fl * 7.1 + u_seed * 3.0));
        float top = 0.30 + 0.28 * hcol + fl * 0.04;
        float edge = mix(0.004, 0.05, b);
        float mask = smoothstep(top + edge, top - edge, uv.y);
        col = mix(col, u_bg * 0.6, mask * 0.8);
        bmask = max(bmask, mask);
    }

    // 2b. Rows of very small round lights as house fronts, y in 0.20..0.52, mostly right 60%
    if (uv.y > 0.20 && uv.y < 0.52 && bmask > 0.25) {
        vec2 lcell = vec2(0.016, 0.016);
        vec2 lci = floor(uv / lcell);
        float colH = hash21(vec2(lci.x, 7.3 + u_seed * 3.0));
        float rightBias = smoothstep(0.4, 0.9, uv.x);
        float prob = mix(0.15, 0.55, rightBias);
        if (colH < prob) {
            float rowH = hash21(vec2(lci.x, lci.y) + u_seed * 5.0);
            if (rowH < 0.6) {
                vec2 center = (lci + 0.5) * lcell;
                float r = mix(0.004, 0.007, hash21(lci + u_seed * 9.0)) * 1.3;
                float d = length(uv - center) / r;
                float light = smoothstep(1.0, 0.0, d);
                vec3 lcol = mix(u_c1, u_c2, hash21(lci + 3.1));
                float bright = mix(0.35, 1.0, hash21(lci + 5.7 + u_seed * 2.0));
                col += lcol * light * 0.4 * bright * gain * bmask;
            }
        }
    }

    // 3. Bokeh discs in two layers
    vec3 bokeh = vec3(0.0);
    for (int L = 0; L < 2; L++) {
        float fl = float(L);
        vec2 grid = (L == 0) ? vec2(9.0, 5.0) : vec2(15.0, 8.0);
        vec2 cell = 1.0 / grid;
        vec2 gci = floor(uv * grid);
        for (int j = -1; j <= 1; j++) {
            for (int i = -1; i <= 1; i++) {
                vec2 cid = gci + vec2(float(i), float(j));
                vec2 cuv = (cid + 0.5) * cell;
                float h1 = hash21(cid + vec2(fl * 17.3, 3.1) + u_seed * 11.0);
                float h2 = hash21(cid + vec2(5.7, fl * 9.1) + u_seed * 7.0);
                float h3 = hash21(cid + vec2(2.3, 8.9) + u_seed * 5.0);
                float h4 = hash21(cid + vec2(9.1, 1.7) + u_seed * 3.0);
                float prob = 0.55 * (1.0 - 0.6 * smoothstep(0.62, 1.0, cuv.y));
                float textArea = step(cuv.x, 0.60) * step(0.30, cuv.y);
                float rightArea = step(0.60, cuv.x);
                float lowArea = step(cuv.y, 0.30);
                if (cuv.y > 0.62) prob *= 0.15;
                if (textArea > 0.5) prob *= 0.40;
                if (rightArea > 0.5 || lowArea > 0.5) prob *= 1.6;
                if (h1 < prob) {
                    vec2 jitter = (vec2(h2, h3) - 0.5) * 0.7;
                    vec2 center = (cid + 0.5 + jitter) * cell;
                    vec2 cp = vec2((center.x - 0.5) * aspect, center.y);
                    float r = mix(0.006, 0.034, b) * mix(0.6, 1.5, h4);
                    float d = length(p - cp);
                    float disc = 1.0 - smoothstep(r * 0.85, r, d);
                    float rim = exp(-pow((d - r * 0.92) / (r * 0.12), 2.0)) * 0.35;
                    float shape = disc + rim * disc;
                    float bright = mix(0.25, 0.95, h2 * h2);
                    vec3 bc;
                    if (h3 < 0.50) bc = u_c1;
                    else if (h3 < 0.72) bc = u_c2;
                    else if (h3 < 0.90) bc = u_c3;
                    else bc = vec3(1.0, 0.95, 0.88);
                    float bscale = 1.0;
                    if (textArea > 0.5) bscale = 0.30;
                    if (rightArea > 0.5 || lowArea > 0.5) bscale = 1.0;
                    vec3 add = bc * shape * bright * gain * bscale;
                    if (textArea > 0.5) {
                        float lum = dot(add, vec3(0.33));
                        if (lum > 0.22) add *= 0.22 / lum;
                    }
                    bokeh += add;
                }
            }
        }
    }
    col += bokeh;

    // 4. Wet street: vertical streaks of the same lights, soft start under y = 0.24
    float streetMask = smoothstep(0.24, 0.08, uv.y);
    if (streetMask > 0.001) {
        vec3 refl = vec3(0.0);
        for (int L = 0; L < 2; L++) {
            float fl = float(L);
            float cols = (L == 0) ? 9.0 : 15.0;
            float colBase = floor(uv.x * cols);
            for (int k = -1; k <= 1; k++) {
                float cx = colBase + float(k);
                float hcol = hash21(vec2(cx, fl * 17.3 + u_seed * 11.0));
                float hcol2 = hash21(vec2(cx + 3.1, fl * 2.7 + u_seed * 3.0));
                float hcol3 = hash21(vec2(cx + 8.7, fl * 4.1 + u_seed * 1.0));
                if (hcol < 0.55) {
                    float x = (cx + 0.5) / cols;
                    float sigma = mix(0.012, 0.03, hcol2);
                    float gx = exp(-pow((uv.x - x) / sigma, 2.0));
                    float fade = exp(-(0.20 - uv.y) * 6.0);
                    float ripple = 0.6 + 0.4 * vnoise(vec2(uv.x * 30.0, uv.y * 60.0 - t * 0.4));
                    float slowRipple = 0.5 + 0.5 * sin(uv.y * 40.0 + t * 0.6 + uv.x * 12.0);
                    ripple *= mix(0.85, 1.15, slowRipple);
                    vec3 bc;
                    if (hcol3 < 0.50) bc = u_c1;
                    else if (hcol3 < 0.72) bc = u_c2;
                    else if (hcol3 < 0.90) bc = u_c3;
                    else bc = vec3(1.0, 0.95, 0.88);
                    refl += bc * gx * fade * ripple * 0.35;
                }
            }
        }
        col += refl * streetMask * gain;
    }

    return col;
}

float drops(vec2 uv, out vec2 lensOff, out float trail, out float slideMask, out float rim, out float spot, out float stillLight) {
    float aspect = u_res.x / u_res.y;
    vec2 p = vec2(uv.x * aspect, uv.y);
    float t = u_time;
    float h = 0.0;
    float tr = 0.0;
    float sm = 0.0;
    float rm = 1.0;
    float sp = 0.0;
    float sl = 0.0;
    vec2 lo = vec2(0.0);

    float textArea = smoothstep(0.85, 0.6, uv.x) * smoothstep(0.1, 0.35, uv.y);
    float density = mix(1.0, 0.35, textArea);

    // Sliding drops: 16 columns, 1 row, radius 0.016..0.030 (vertical), 1:1.35 tall
    vec2 cell = vec2(aspect / 16.0, 1.0);
    vec2 ci = floor(p / cell);
    for (int j = -1; j <= 1; j++) {
        for (int i = -1; i <= 1; i++) {
            vec2 cid = ci + vec2(float(i), float(j));
            float h1 = hash21(cid + vec2(13.7, u_seed * 9.0));
            if (h1 < density) {
                float h2 = hash21(cid + vec2(3.1, 7.3) + u_seed * 5.0);
                float h3 = hash21(cid + vec2(8.9, 2.7) + u_seed * 3.0);
                float h4 = hash21(cid + vec2(1.3, 9.1) + u_seed * 7.0);
                float period = mix(6.0, 14.0, h2);
                float cyc = fract(t / period + h3);
                float s = cyc + 0.12 * sin(cyc * 6.2831);
                s = clamp(s, 0.0, 1.0);
                float y = 1.0 - s;
                float wob = 0.15 * sin(t * 0.5 + h3 * 6.2831 + 2.1);
                vec2 center = vec2((cid.x + 0.5 + wob) * cell.x, y);
                float r = mix(0.016, 0.030, h4);
                vec2 d = (p - center) / r;
                vec2 de = vec2(d.x * 1.35, d.y);
                float dist = length(de);
                float edge = 1.5 / (u_res.y * r);
                float cov = smoothstep(1.0, 1.0 - edge, dist);
                if (cov > h) {
                    h = cov;
                    float dd = dot(d, d);
                    lo = vec2(-d.x / aspect, -d.y) * 0.16 * (0.35 + 0.65 * dd);
                    rm = mix(1.0, 0.82, smoothstep(0.82, 0.90, dist));
                    vec2 spd = d - vec2(-0.35, 0.35);
                    sp = smoothstep(0.25, 0.0, length(spd)) * 0.35;
                    sm = 1.0;
                }
                // trail: 0.10..0.30 length, 5..9 beads radius 0.003..0.006, plus stripe
                float trailLen = mix(0.10, 0.30, h2);
                float above = p.y - center.y;
                if (above > 0.0 && above < trailLen) {
                    float stripe = exp(-pow((p.x - center.x) / (r * 0.25), 2.0));
                    float fade = exp(-above / (trailLen * 0.5));
                    tr = max(tr, stripe * fade * 0.25);
                    float nbeads = floor(mix(5.0, 9.0, h3));
                    float spacing = trailLen / nbeads;
                    for (int k = 0; k < 9; k++) {
                        if (float(k) < nbeads) {
                            float by = center.y + (float(k) + 0.5) * spacing;
                            float bx = center.x + 0.02 * sin(float(k) * 2.1 + h3 * 6.2831);
                            float br = mix(0.003, 0.006, h4);
                            float bd = length(p - vec2(bx, by)) / br;
                            float bead = smoothstep(1.0, 0.0, bd);
                            tr = max(tr, bead * 0.6);
                        }
                    }
                }
            }
        }
    }

    // Still droplets: ~160, radius 0.004..0.010
    vec2 scell = vec2(0.105, 0.105);
    vec2 sci = floor(p / scell);
    for (int j = -1; j <= 1; j++) {
        for (int i = -1; i <= 1; i++) {
            vec2 cid = sci + vec2(float(i), float(j));
            float h1 = hash21(cid + u_seed * 13.0);
            if (h1 < density) {
                float h2 = hash21(cid + vec2(3.7, 1.3) + u_seed * 7.0);
                float h3 = hash21(cid + vec2(8.1, 4.9) + u_seed * 5.0);
                float h4 = hash21(cid + vec2(2.3, 9.7) + u_seed * 3.0);
                float cyc = fract(t / mix(20.0, 40.0, h2) + h3);
                float life = smoothstep(0.0, 0.15, cyc) * (1.0 - smoothstep(0.85, 1.0, cyc));
                vec2 jitter = (vec2(h2, h3) - 0.5) * 0.7;
                vec2 center = (cid + 0.5 + jitter) * scell;
                float r = mix(0.004, 0.010, h4) * life;
                vec2 d = (p - center) / max(r, 1e-4);
                float dist = length(d);
                float edge = 1.5 / (u_res.y * max(r, 1e-4));
                float cov = smoothstep(1.0, 1.0 - edge, dist);
                if (cov > h) {
                    h = cov;
                    float dd = dot(d, d);
                    lo = vec2(-d.x / aspect, -d.y) * 0.16 * (0.35 + 0.65 * dd);
                    rm = mix(1.0, 0.82, smoothstep(0.82, 0.90, dist));
                    sp = 0.0;
                    sm = 0.0;
                    vec2 lp = (p - (center + vec2(0.0, -0.35 * r))) / max(r * 0.55, 1e-4);
                    sl = max(sl, smoothstep(1.0, 0.0, length(lp)) * 0.20 * cov);
                }
            }
        }
    }

    lensOff = lo;
    trail = tr;
    slideMask = sm;
    rim = rm;
    spot = sp;
    stillLight = sl;
    return h;
}

void main() {
    vec2 uv = gl_FragCoord.xy / u_res;

    vec2 lensOff;
    float trail, slideMask, rim, spot, stillLight;
    float h = drops(uv, lensOff, trail, slideMask, rim, spot, stillLight);

    float blur = mix(0.95, 0.35, h);
    vec3 local = city(uv, 0.9);
    vec3 lens = city(uv + lensOff, blur);
    vec3 haze = u_bg * 2.0 + vec3(dot(local, vec3(0.33))) * 0.25;
    vec3 floorCol = local * 0.55 + haze;
    lens = max(lens, floorCol);
    if (slideMask > 0.5) {
        vec3 lens2 = city(uv + lensOff * 1.7, blur);
        lens = max(lens, lens2);
    }
    vec3 col = lens;

    // drops are 1.35x brighter than the city, outer 18% darker
    col *= mix(1.0, 1.35, h);
    col *= mix(1.0, rim, h);
    col += vec3(1.0, 0.98, 0.95) * spot * slideMask;
    col += vec3(1.0, 0.98, 0.95) * stillLight;

    // trail beads and stripe as additive light
    vec3 trailCol = mix(u_c1, vec3(0.9, 0.95, 1.0), 0.6) * trail * 0.7;
    col += trailCol;

    float dry = 1.0 - clamp(h + trail, 0.0, 1.0);
    vec3 fogCol = vec3(dot(col, vec3(0.33))) * 0.6 + u_bg * 2.0;
    col = mix(col, fogCol, 0.16 * dry);

    float textMask = smoothstep(0.85, 0.6, uv.x) * smoothstep(0.1, 0.35, uv.y);
    col *= mix(1.0, 0.42, textMask);

    col += (hash21(gl_FragCoord.xy + u_seed) - 0.5) / 255.0;

    col = 1.0 - exp(-col * 1.4);
    fragColor = vec4(col, 1.0);
}
