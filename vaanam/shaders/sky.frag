// Sky: one landscape that follows the local time of day.
// Hand-picked gradients, layered clouds, stars, moon, ridges and village lights.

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

float fbm3(vec2 p) {
    float s = 0.0;
    float a = 0.5;
    mat2 rot = mat2(0.80, 0.60, -0.60, 0.80);
    for (int i = 0; i < 3; i++) {
        s += a * vnoise(p);
        p = rot * p * 2.03 + 11.7;
        a *= 0.5;
    }
    return s / 0.875;
}

float fbm4(vec2 p) {
    float s = 0.0;
    float a = 0.5;
    mat2 rot = mat2(0.80, 0.60, -0.60, 0.80);
    for (int i = 0; i < 4; i++) {
        s += a * vnoise(p);
        p = rot * p * 2.03 + 11.7;
        a *= 0.5;
    }
    return s / 0.9375;
}

float fbm5(vec2 p) {
    float s = 0.0;
    float a = 0.5;
    mat2 rot = mat2(0.80, 0.60, -0.60, 0.80);
    for (int i = 0; i < 5; i++) {
        s += a * vnoise(p);
        p = rot * p * 2.03 + 11.7;
        a *= 0.5;
    }
    return s / 0.96875;
}

float fbm1d(float x, float seed, int oct) {
    float s = 0.0;
    float a = 0.5;
    float f = 1.0;
    for (int i = 0; i < 5; i++) {
        if (i >= oct) break;
        s += a * vnoise(vec2(x * f, seed + float(i) * 3.7));
        f *= 2.07;
        a *= 0.5;
    }
    return s;
}

float ridged1d(float x, float seed) {
    float n = 1.0 - abs(2.0 * fbm1d(x, seed, 5) - 1.0);
    return pow(clamp(n, 0.0, 1.0), 1.4);
}

// One layer of conifers: a triangle per cell, widest at the base, with a
// saw of the height for the branch tiers. Soft edge over one pixel.
float coniferLayer(vec2 p, float cellW, float seed, float density,
                   float hMin, float hMax, float px) {
    float cx = p.x / cellW;
    float ci = floor(cx);
    float cf = fract(cx) - 0.5;
    float on = step(density, hash21(vec2(ci, 3.7) + seed));
    float h = mix(hMin, hMax, hash21(vec2(ci, 9.1) + seed));
    float halfBase = 0.225 * h;
    float dx = abs(cf) * cellW;
    float u = clamp(dx / halfBase, 0.0, 1.0);
    float tri = 1.0 - u;
    float tier = fract(tri * 3.0);
    float saw = 1.0 - 0.30 * tier;
    float hh = h * tri * saw;
    float edge = smoothstep(0.0, px, halfBase - dx);
    return on * hh * edge;
}

vec3 grad5(vec3 c0, vec3 c1, vec3 c2, vec3 c3, vec3 c4, float y) {
    if (y <= 0.14) return c0;
    if (y < 0.30) return mix(c0, c1, smoothstep(0.14, 0.30, y));
    if (y < 0.48) return mix(c1, c2, smoothstep(0.30, 0.48, y));
    if (y < 0.72) return mix(c2, c3, smoothstep(0.48, 0.72, y));
    if (y < 1.0) return mix(c3, c4, smoothstep(0.72, 1.0, y));
    return c4;
}

vec3 skyPalette(float sunH, float y) {
    vec3 night = grad5(
        vec3(0.075, 0.105, 0.190), vec3(0.034, 0.052, 0.118),
        vec3(0.018, 0.030, 0.080), vec3(0.010, 0.017, 0.052),
        vec3(0.005, 0.009, 0.030), y);
    vec3 twil = grad5(
        vec3(0.780, 0.330, 0.200), vec3(0.430, 0.215, 0.330),
        vec3(0.170, 0.150, 0.340), vec3(0.055, 0.075, 0.225),
        vec3(0.018, 0.030, 0.105), y);
    vec3 sunset = grad5(
        vec3(1.000, 0.560, 0.250), vec3(0.880, 0.360, 0.320),
        vec3(0.500, 0.240, 0.420), vec3(0.185, 0.160, 0.380),
        vec3(0.055, 0.075, 0.220), y);
    vec3 golden = grad5(
        vec3(0.960, 0.700, 0.420), vec3(0.680, 0.520, 0.480),
        vec3(0.330, 0.390, 0.540), vec3(0.130, 0.230, 0.450),
        vec3(0.050, 0.115, 0.300), y);
    vec3 day = grad5(
        vec3(0.440, 0.600, 0.720), vec3(0.230, 0.430, 0.640),
        vec3(0.110, 0.290, 0.540), vec3(0.055, 0.185, 0.430),
        vec3(0.028, 0.105, 0.300), y);
    vec3 c = night;
    c = mix(c, twil, clamp((sunH + 0.32) / 0.18, 0.0, 1.0));
    c = mix(c, sunset, clamp((sunH + 0.14) / 0.16, 0.0, 1.0));
    c = mix(c, golden, clamp((sunH - 0.02) / 0.18, 0.0, 1.0));
    c = mix(c, day, clamp((sunH - 0.20) / 0.25, 0.0, 1.0));
    return c;
}

vec3 cloudShadow(float sunH) {
    vec3 c = vec3(0.012, 0.018, 0.040);
    c = mix(c, vec3(0.100, 0.080, 0.180), clamp((sunH + 0.32) / 0.18, 0.0, 1.0));
    c = mix(c, vec3(0.300, 0.150, 0.280), clamp((sunH + 0.14) / 0.16, 0.0, 1.0));
    c = mix(c, vec3(0.420, 0.360, 0.440), clamp((sunH - 0.02) / 0.18, 0.0, 1.0));
    c = mix(c, vec3(0.340, 0.420, 0.540), clamp((sunH - 0.20) / 0.25, 0.0, 1.0));
    return c;
}

vec3 cloudLight(float sunH) {
    vec3 c = vec3(0.050, 0.065, 0.110);
    c = mix(c, vec3(0.620, 0.240, 0.300), clamp((sunH + 0.32) / 0.18, 0.0, 1.0));
    c = mix(c, vec3(1.000, 0.480, 0.280), clamp((sunH + 0.14) / 0.16, 0.0, 1.0));
    c = mix(c, vec3(1.000, 0.800, 0.560), clamp((sunH - 0.02) / 0.18, 0.0, 1.0));
    c = mix(c, vec3(0.860, 0.900, 0.940), clamp((sunH - 0.20) / 0.25, 0.0, 1.0));
    return c;
}

void main() {
    vec2 uv = gl_FragCoord.xy / u_res;
    float aspect = u_res.x / u_res.y;
    vec2 p = vec2(uv.x * aspect, uv.y);
    float t = u_daytime;
    float ang = (t - 0.25) * 6.2831853;
    float sunH = sin(ang);

    // ---- sky gradient ----
    vec3 sky = skyPalette(sunH, uv.y);

    // side light: warm near the sun's x, cool and dark on the far left
    float sunSide = exp(-pow((uv.x - 0.68) / 0.38, 2.0));
    float horizonW = exp(-max(uv.y - 0.14, 0.0) * 3.5);
    float duskW = exp(-pow((sunH - 0.02) / 0.22, 2.0));
    float warm = 0.25 * sunSide * horizonW * duskW;
    sky *= 1.0 + warm;
    sky += vec3(0.10, 0.04, 0.01) * warm;
    float leftW = smoothstep(0.50, 0.0, uv.x);
    sky *= 1.0 - 0.35 * leftW;
    sky = mix(sky, sky * vec3(0.85, 0.95, 1.10), leftW);

    // ---- sun ----
    float sunY = 0.14 + 0.62 * sunH;
    vec2 sunP = vec2(0.68 * aspect, sunY);
    float sunR = mix(0.030, 0.018, clamp(sunH / 0.45, 0.0, 1.0));
    vec3 sunCol = mix(vec3(1.0, 0.55, 0.25), vec3(1.0, 0.85, 0.60),
                      clamp(sunH / 0.45, 0.0, 1.0));
    float ds = length(p - sunP);
    float sunVis = smoothstep(-0.08, 0.0, sunH);
    float nearHor = clamp(1.0 - sunH / 0.5, 0.0, 1.0);
    float sunCore = smoothstep(sunR, sunR * 0.72, ds);
    float sunGlow1 = exp(-ds * 14.0) * 0.55;
    float sunGlow2 = exp(-ds * 3.5) * 0.28;
    sky += sunCol * (sunCore * 1.0
                     + (sunGlow1 + sunGlow2) * (0.4 + 0.6 * nearHor)) * sunVis;

    // ---- night: stars, milky way, moon ----
    float nightF = 1.0 - smoothstep(-0.30, -0.10, sunH);
    float moonFade = 1.0 - smoothstep(-0.28, -0.12, sunH);
    float moonLit = 0.0;
    vec3 moonAdd = vec3(0.0);

    if (nightF > 0.001) {
        // stars: three layers, jittered, power-law brightness
        float starSum = 0.0;
        float starGlow = 0.0;
        for (int i = 0; i < 3; i++) {
            float N = (i == 0) ? 26.0 : ((i == 1) ? 52.0 : 88.0);
            float thresh = (i == 0) ? 0.70 : ((i == 1) ? 0.82 : 0.895);
            float k = (i == 0) ? 900.0 : ((i == 1) ? 1600.0 : 2600.0);
            float w = (i == 0) ? 0.55 : ((i == 1) ? 0.85 : 1.25);
            vec2 sp = p * N;
            vec2 cell = floor(sp);
            vec2 f = fract(sp) - 0.5;
            float h = hash21(cell + float(i) * 17.3 + u_seed);
            float on = step(thresh, h);
            vec2 jit = vec2(hash21(cell + 7.1 + float(i) + u_seed),
                            hash21(cell + 13.7 + float(i) + u_seed)) - 0.5;
            vec2 d = f - jit * 0.85;
            float tw = 0.85 + 0.15 * sin(u_time * (0.8 + h * 2.4) * (1.0 + 0.6 * u_energy)
                                          + h * 40.0);
            float b = exp(-dot(d, d) * k) * tw;
            starSum += b * on * w;
            if (i == 2) {
                starGlow += exp(-dot(d, d) * 180.0) * on * 0.35;
            }
        }
        float starFade = smoothstep(0.20, 0.55, uv.y) * nightF;
        vec3 starCol = vec3(0.85, 0.92, 1.0);
        sky += starCol * (starSum * 1.0 + starGlow) * starFade;

        // milky way: soft band lower-left to upper-right
        float bandCoord = uv.y - 0.50 - 0.55 * (uv.x - 0.5);
        float band = exp(-pow(bandCoord / 0.14, 2.0));
        float mwN = fbm4(p * 2.6 + vec2(11.0, 3.0) + u_seed);
        float lane = fbm3(p * 5.2 + vec2(4.0, 9.0) + u_seed * 1.7);
        float dust = smoothstep(0.42, 0.68, lane);
        vec3 mwCol = mix(vec3(0.28, 0.34, 0.72), vec3(0.62, 0.50, 0.52),
                         smoothstep(0.35, 0.75, mwN));
        float mwFade = nightF * (1.0 - 0.6 * moonLit);
        sky += mwCol * mwN * band * dust * 0.16 * mwFade;
        // tiny star dust inside the band
        float dustStars = 0.0;
        {
            vec2 dp = p * 150.0;
            vec2 dc = floor(dp);
            vec2 df = fract(dp) - 0.5;
            float dh = hash21(dc + 31.7 + u_seed);
            float don = step(0.90, dh);
            vec2 dj = vec2(hash21(dc + 5.3 + u_seed),
                           hash21(dc + 9.9 + u_seed)) - 0.5;
            vec2 dd = df - dj * 0.8;
            dustStars = exp(-dot(dd, dd) * 900.0) * don;
        }
        sky += vec3(0.80, 0.86, 1.0) * dustStars * band * 0.55 * nightF;

        // moon
        vec2 moonP = vec2(0.66 * aspect, 0.76);
        vec2 md = p - moonP;
        float dm = length(md);
        float mr = 0.034;
        if (dm < mr * 1.02) {
            vec2 mn = md / mr;
            float r2 = dot(mn, mn);
            float nz = sqrt(max(1.0 - r2, 0.0));
            vec3 n = vec3(mn.x, mn.y, nz);
            float a = u_moonage * 6.2831853;
            vec3 L = vec3(sin(a), 0.0, -cos(a));
            float shade = smoothstep(-0.18, 0.38, dot(n, L));
            float surf = fbm3(mn * 2.4 + vec2(5.0, 2.0) + u_seed);
            float maria = smoothstep(0.72, 0.95, surf);
            float crat = 0.0;
            for (int i = 0; i < 4; i++) {
                vec2 cc = vec2(hash21(vec2(float(i) * 3.1, 1.7)),
                               hash21(vec2(float(i) * 5.3, 2.9))) - 0.5;
                cc *= 1.1;
                float cr = 0.10 + 0.06 * hash21(vec2(float(i) * 7.7, 4.1));
                float cd = length(mn - cc);
                crat += smoothstep(cr, cr * 0.4, cd) * 0.12;
            }
            vec3 moonCol = vec3(0.95, 0.94, 0.88) * (1.0 - 0.44 * maria - crat);
            vec3 darkSide = vec3(0.035, 0.045, 0.085);
            vec3 mc = mix(darkSide, moonCol, shade);
            float disc = smoothstep(mr, mr * 0.94, dm);
            moonAdd = mc * disc * moonFade;
            moonLit = shade * disc * moonFade;
        }
        float halo = exp(-dm * 9.0) * 0.20 * moonLit;
        sky += vec3(0.55, 0.62, 0.85) * halo;
        sky += moonAdd;
    }

    // ---- clouds ----
    vec3 cShadow = cloudShadow(sunH);
    vec3 cLight = cloudLight(sunH);
    float cloudCover = 0.0;
    float cloudAlpha = 0.0;
    vec3 cloudCol = vec3(0.0);

    // layer a: altocumulus / torn stratus, full height
    if (uv.y > 0.33) {
        vec2 q = vec2((uv.x - 0.5) * aspect, 1.0) / (uv.y - 0.02 + 0.10);
        vec2 drift = vec2(u_time / 540.0, 0.0);
        vec2 w1 = vec2(fbm3(q * 0.9 + vec2(3.1, 0.0) + u_seed),
                       fbm3(q * 0.9 + vec2(7.7, 0.0) + u_seed * 1.3));
        vec2 qq = q * 1.35 + drift + 0.55 * w1;
        float density = fbm5(qq + u_seed * 0.7);
        float cover = smoothstep(0.50, 0.74, density);

        // light sample moved 0.12 toward the sun in q space
        vec2 sunQ = vec2((0.68 - 0.5) * aspect, 1.0) / max(sunY + 0.08, 0.05);
        vec2 dirQ = normalize(sunQ - q + vec2(1e-4, 1e-4));
        vec2 q2 = qq + dirQ * 0.12;
        float density2 = fbm4(q2 + u_seed * 0.7);
        float lit = clamp((density - density2) * 3.2 + 0.45, 0.0, 1.0);

        float nearSun = exp(-length(p - sunP) * 2.2);
        float edge = cover * (1.0 - cover) * 4.0;
        vec3 cc = mix(cShadow, cLight, lit);
        cc += cLight * 0.35 * edge * nearSun;
        // night moon light on clouds
        if (nightF > 0.001) {
            float moonGlow = exp(-length(p - vec2(0.66 * aspect, 0.76)) * 3.0);
            cc += vec3(0.10, 0.12, 0.18) * moonGlow * nightF * 0.9;
        }
        float lowFade = smoothstep(0.33, 0.41, uv.y);
        float alpha = cover * lowFade;
        cloudCover = cover;
        cloudAlpha = alpha;
        cloudCol = cc;
    }

    // layer b: low bank at the horizon, blended over 0.08 at its top
    if (uv.y > 0.13 && uv.y < 0.42) {
        float bankMask = smoothstep(0.14, 0.16, uv.y) * smoothstep(0.42, 0.34, uv.y);
        vec2 bq = vec2(uv.x * 3.2 * aspect, uv.y * 21.0)
                + vec2(u_time / 540.0, 0.0) + u_seed;
        float bd = fbm3(bq);
        float bcover = smoothstep(0.52, 0.72, bd) * bankMask;
        float blit = clamp((bd - 0.55) * 5.5 + 0.45, 0.0, 1.0);
        vec3 bcol = mix(cShadow, cLight, blit) * 0.85;
        float bcore = smoothstep(0.60, 0.85, bd);
        bcol *= 1.0 - 0.18 * bcore * (1.0 - blit);
        float nearSunB = exp(-abs(uv.x - 0.68) * 3.0);
        bcol += cLight * 0.25 * nearSunB * (1.0 - blit) * 0.85;
        float balpha = bcover;
        if (balpha > cloudAlpha) {
            cloudAlpha = balpha;
            cloudCol = bcol;
            cloudCover = max(cloudCover, bcover);
        }
    }

    if (cloudAlpha > 0.001) {
        sky = mix(sky, cloudCol, cloudAlpha);
    }

    // ---- land: four ridges ----
    float horizonCol = skyPalette(sunH, 0.14).r;
    vec3 hCol = skyPalette(sunH, 0.14);
    float landMask = 0.0;
    vec3 landCol = vec3(0.0);

    if (uv.y < 0.23) {
        float r0 = 0.155 + 0.050 * ridged1d(p.x * 1.15 + u_seed * 3.0, 1.0);
        float r1 = 0.125 + 0.040 * ridged1d(p.x * 2.10 + u_seed * 5.0, 7.0);
        float r2 = 0.090 + 0.035 * ridged1d(p.x * 3.40 + u_seed * 7.0, 13.0);
        float r3 = 0.055 + 0.030 * ridged1d(p.x * 5.20 + u_seed * 9.0, 19.0);

        // conifers on the front ridge: three overlapping layers of cells
        float px = 1.0 / u_res.y;
        float conifer = 0.0;
        conifer = max(conifer, coniferLayer(p, 0.032, u_seed * 1.7 + 2.0,
                                            0.30, 0.014, 0.024, px));
        conifer = max(conifer, coniferLayer(p, 0.021, u_seed * 2.3 + 5.0,
                                            0.40, 0.010, 0.019, px));
        conifer = max(conifer, coniferLayer(p, 0.014, u_seed * 3.1 + 9.0,
                                            0.50, 0.008, 0.014, px));
        float r3c = r3 + conifer;

        vec3 farCol = mix(vec3(0.012, 0.014, 0.024), hCol * 0.42, 0.85);
        vec3 midCol = mix(vec3(0.012, 0.014, 0.024), hCol * 0.30, 0.55);
        vec3 nearCol = vec3(0.012, 0.014, 0.024);

        float m0 = smoothstep(0.002, -0.002, uv.y - r0);
        float m1 = smoothstep(0.002, -0.002, uv.y - r1);
        float m2 = smoothstep(0.002, -0.002, uv.y - r2);
        float m3 = smoothstep(0.002, -0.002, uv.y - r3c);

        landCol = farCol;
        landMask = m0;
        if (m1 > 0.0) { landCol = mix(landCol, midCol, m1); landMask = max(landMask, m1); }
        if (m2 > 0.0) { landCol = mix(landCol, mix(midCol, nearCol, 0.5), m2); landMask = max(landMask, m2); }
        if (m3 > 0.0) { landCol = mix(landCol, nearCol, m3); landMask = max(landMask, m3); }

        // mist between ridges
        float mist = exp(-max(uv.y - 0.10, 0.0) * 22.0) * 0.25;
        landCol = mix(landCol, hCol * 0.25, mist * (1.0 - m3 * 0.5));

        // village lights on the two middle ridges, right half, from sunH < -0.05
        float villageFade = smoothstep(-0.05, -0.15, sunH);
        if (villageFade > 0.001 && uv.x > 0.50) {
            float vsum = 0.0;
            for (int i = 0; i < 14; i++) {
                float fi = float(i);
                float vx = 0.52 + 0.44 * hash21(vec2(fi * 3.7, 1.3) + u_seed);
                float vy = mix(0.085, 0.150, hash21(vec2(fi * 5.1, 2.7) + u_seed));
                vec2 vp = vec2(vx * aspect, vy);
                float vd = length(p - vp);
                float rpx = 1.2 / u_res.y;
                float core = smoothstep(rpx * 1.6, rpx * 0.4, vd);
                float glow = exp(-vd * 90.0) * 0.35;
                vsum += core + glow;
            }
            landCol += vec3(1.0, 0.72, 0.38) * vsum * villageFade * 0.9;
        }
    }

    if (landMask > 0.001) {
        sky = mix(sky, landCol, landMask);
    }

    // ---- exposure and tone ----
    sky *= 0.80;

    // hue-preserving soft clip: scale all channels together so the sun keeps
    // its colour and no channel is clipped ahead of the others
    float sunCoreMask = smoothstep(sunR * 1.1, sunR * 0.8, ds) * sunVis;
    float lim = mix(0.95, 1.0, sunCoreMask);
    float mx = max(sky.r, max(sky.g, sky.b));
    if (mx > lim) {
        sky *= lim / mx;
    }

    // dither
    float dither = (hash21(gl_FragCoord.xy + u_seed) - 0.5) / 255.0;
    sky += dither;

    fragColor = vec4(clamp(sky, 0.0, 1.0), 1.0);
}
