// Sky: the real sky for the local time of day.
// Deep blue day, red dawn, orange sunset, moon and stars at night.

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
    for (int i = 0; i < 5; i++) {
        s += a * vnoise(p);
        p = rot * p * 2.03 + 11.7;
        a *= 0.5;
    }
    return s;
}

float fbm1(float x, float seed) {
    float s = 0.0;
    float a = 0.5;
    float f = 1.0;
    for (int i = 0; i < 4; i++) {
        s += a * vnoise(vec2(x * f, seed + float(i) * 3.7));
        f *= 2.07;
        a *= 0.5;
    }
    return s;
}

float ridged1D(float x, float seed) {
    float n = 1.0 - abs(2.0 * fbm1(x, seed) - 1.0);
    return pow(clamp(n, 0.0, 1.0), 1.5);
}

vec3 skyGradient(float y, float day, float dusk) {
    vec3 nightBot = vec3(0.045, 0.075, 0.170);
    vec3 nightTop = vec3(0.010, 0.016, 0.060);
    vec3 dayHor = vec3(0.260, 0.420, 0.560);
    vec3 dayMid = vec3(0.070, 0.200, 0.440);
    vec3 dayZen = vec3(0.020, 0.075, 0.260);
    vec3 duskBot = vec3(0.640, 0.270, 0.130);
    vec3 duskTop = vec3(0.075, 0.050, 0.170);
    float g = clamp(y, 0.0, 1.0);
    vec3 night = mix(nightBot, nightTop, pow(g, 0.75));
    vec3 dayc;
    if (g < 0.45) {
        dayc = mix(dayHor, dayMid, g / 0.45);
    } else {
        dayc = mix(dayMid, dayZen, (g - 0.45) / 0.55);
    }
    vec3 duskc = mix(duskBot, duskTop, pow(g, 0.6));
    vec3 s = mix(night, dayc, day);
    s = mix(s, duskc, dusk * 0.85);
    return s;
}

void main() {
    vec2 uv = gl_FragCoord.xy / u_res;
    float aspect = u_res.x / u_res.y;
    vec2 p = vec2(uv.x * aspect, uv.y);
    float t = u_daytime;
    float ang = (t - 0.25) * 6.2831853;
    float sunH = sin(ang);
    float day = smoothstep(-0.10, 0.30, sunH);
    float dusk = exp(-(sunH * sunH) / 0.045);
    float nightF = 1.0 - smoothstep(-0.30, 0.02, sunH);

    // ---- sky gradient ----
    vec3 sky = skyGradient(uv.y, day, dusk);

    // ---- sun ----
    float sx = mix(0.10, 0.90, clamp((t - 0.25) * 2.0, 0.0, 1.0));
    vec2 sunP = vec2(sx * aspect, 0.33 + 0.50 * sunH);
    vec3 sunCol = mix(vec3(1.0, 0.42, 0.16), vec3(1.0, 0.92, 0.72), smoothstep(0.0, 0.5, sunH));
    float ds = length(p - sunP);
    float sunUp = smoothstep(-0.25, 0.02, sunH);
    float sunCore = smoothstep(0.045, 0.040, ds);
    float sunHot = smoothstep(0.040, 0.0, ds);
    float sunInner = exp(-ds * 12.0) * 0.70;
    float sunWide = exp(-ds * 2.5) * 0.30;
    float sunBloom = exp(-ds * 1.1) * 0.40 * dusk;
    float sunStreak = exp(-abs(uv.y - sunP.y) * 30.0)
                    * exp(-abs(p.x - sunP.x) * 2.0) * 0.45 * dusk;
    sky += sunCol * (sunCore * 1.1 + sunInner + sunWide + sunBloom + sunStreak) * sunUp;
    sky += mix(sunCol, vec3(1.0, 0.98, 0.92), 0.7) * sunHot * 0.55 * sunUp;

    // ---- moon ----
    float tm = fract(t + 0.5);
    float mx = mix(0.10, 0.90, clamp((tm - 0.25) * 2.0, 0.0, 1.0));
    vec2 moonP = vec2(mx * aspect, 0.16 + 0.60 * sin((tm - 0.25) * 6.2831853));
    float dm = length(p - moonP);
    float moonUp = 1.0 - day;
    float disc = smoothstep(0.034, 0.030, dm)
               * (1.0 - 0.75 * smoothstep(0.036, 0.020,
                                          length(p - moonP - vec2(0.014, 0.006))));
    float moonHalo = exp(-dm * 6.0) * 0.35 + exp(-dm * 2.0) * 0.12;
    sky += u_c3 * (disc * 0.90 + moonHalo) * moonUp;

    // ---- stars ----
    float starFade = smoothstep(0.20, 0.50, uv.y) * moonUp * nightF;
    float stars = 0.0;
    float starGlow = 0.0;
    for (int i = 0; i < 3; i++) {
        float N = (i == 0) ? 14.0 : ((i == 1) ? 38.0 : 74.0);
        float thresh = (i == 0) ? 0.9667 : ((i == 1) ? 0.95 : 0.90);
        float k = (i == 0) ? 300.0 : ((i == 1) ? 700.0 : 1400.0);
        float w = (i == 0) ? 1.4 : ((i == 1) ? 0.9 : 0.6);
        vec2 sp = p * N;
        vec2 cell = floor(sp);
        vec2 f = fract(sp) - 0.5;
        float h = hash21(cell + float(i) * 17.3);
        float on = step(thresh, h);
        vec2 jit = vec2(hash21(cell + 7.1 + float(i)),
                        hash21(cell + 13.7 + float(i))) - 0.5;
        vec2 d = f - jit * 0.8;
        float tw = 0.75 + 0.25 * sin(u_time * (1.0 + h * 3.0) + h * 40.0);
        float b = exp(-dot(d, d) * k) * tw;
        stars += b * on * w;
        if (i == 0) {
            starGlow += exp(-dot(d, d) * 82.0) * on * 0.30;
        }
    }
    stars *= starFade;
    starGlow *= starFade;
    sky += vec3(0.85, 0.92, 1.0) * (stars * 0.9 + starGlow);

    // ---- milky way ----
    float mw = fbm(p * 2.5 + 11.0 + u_seed);
    float bandCoord = uv.y - 0.55 - 0.30 * (uv.x - 0.5);
    float band = exp(-pow(bandCoord / 0.12, 2.0));
    float dust = smoothstep(0.35, 0.65, fbm(p * 6.0 + u_seed));
    vec3 mwCol = mix(vec3(0.30, 0.36, 0.72), vec3(0.60, 0.48, 0.50),
                     smoothstep(0.35, 0.75, mw));
    sky += mwCol * mw * band * dust * 0.16 * moonUp * nightF;

    // ---- clouds ----
    float drift = 1.0;
    vec2 cp = p * vec2(0.9, 2.6);
    cp += 0.25 * vec2(fbm(cp * 0.7 + 3.1 + u_seed),
                      fbm(cp * 0.7 + 7.7 + u_seed));
    float cA = fbm(cp + vec2(u_time * 0.006 * drift, 0.0) + u_seed);
    float cB = fbm(cp * 1.6 + vec2(u_time * 0.011 * drift, 5.3) + u_seed * 1.7);
    float dens = cA * 0.65 + cB * 0.35;
    float c = smoothstep(0.48, 0.72, dens);
    float bandMask = smoothstep(0.22, 0.30, uv.y) * smoothstep(0.75, 0.68, uv.y);
    c *= bandMask;

    float cShadow = fbm(cp + vec2(u_time * 0.006 * drift, -0.30) + u_seed);
    float shadowDens = cShadow * 0.65 + cB * 0.35;
    float lit = clamp((dens - shadowDens) * 4.0 + 0.6, 0.0, 1.0);

    vec3 cloudNight = vec3(0.07, 0.09, 0.16)
                    + u_c3 * exp(-dm * 3.0) * 0.30 * moonUp;
    vec3 cloudDay = mix(vec3(0.20, 0.26, 0.36), vec3(0.85, 0.88, 0.92), lit);
    vec3 duskGlow = mix(sunCol, vec3(1.0, 0.55, 0.45), 0.5);
    vec3 cloudDusk = mix(vec3(0.22, 0.18, 0.30), duskGlow,
                         clamp(dusk * exp(-abs(p.x - sunP.x) * 1.0)
                               * (1.0 - lit * 0.7), 0.0, 1.0));
    vec3 cloudCol = mix(cloudNight, cloudDay, day);
    cloudCol = mix(cloudCol, cloudDusk, dusk * 0.85);
    sky = mix(sky, cloudCol, c * 0.65);

    // ---- mountains ----
    float rf = 0.24 + 0.12 * ridged1D(p.x * 1.1 + u_seed * 3.0, 1.0);
    float rm = 0.16 + 0.10 * ridged1D(p.x * 2.3 + u_seed * 5.0, 7.0);
    float rn = 0.09 + 0.08 * ridged1D(p.x * 4.2 + u_seed * 7.0, 13.0);

    vec3 horizonSky = skyGradient(0.18, day, dusk);
    vec3 farCol = mix(vec3(0.012, 0.016, 0.035), horizonSky, 0.55);
    vec3 midCol = mix(vec3(0.008, 0.011, 0.026), horizonSky, 0.30);
    vec3 nearCol = vec3(0.006, 0.008, 0.018);

    float farMask = smoothstep(0.003, -0.003, uv.y - rf);
    float midMask = smoothstep(0.003, -0.003, uv.y - rm);
    float nearMask = smoothstep(0.003, -0.003, uv.y - rn);

    sky = mix(sky, farCol, farMask);
    sky = mix(sky, midCol, midMask);
    sky = mix(sky, nearCol, nearMask);

    // thin warm rim light on ridge tops near the sun at dusk
    float sunProx = exp(-abs(p.x - sunP.x) * 1.2);
    float rimFar = smoothstep(0.006, 0.0, rf - uv.y) * dusk * sunProx * 0.35;
    float rimMid = smoothstep(0.006, 0.0, rm - uv.y) * dusk * sunProx * 0.25;
    sky += sunCol * rimFar * farMask;
    sky += sunCol * rimMid * midMask;

    // ---- horizon haze just above the ridges ----
    float haze = exp(-(uv.y - 0.20) * 14.0) * 0.18 * (1.0 - farMask);
    sky += mix(vec3(0.045, 0.075, 0.170), vec3(0.640, 0.270, 0.130), dusk) * haze;

    // ---- lake in the lowest 9 percent ----
    float shore = 0.09;
    if (uv.y < shore + 0.004) {
        float mirrorY = shore + (shore - uv.y);
        vec3 lakeCol = skyGradient(mirrorY, day, dusk) * 0.45;
        // mirror the mountains too
        float mrf = 0.24 + 0.12 * ridged1D(p.x * 1.1 + u_seed * 3.0, 1.0);
        float mrm = 0.16 + 0.10 * ridged1D(p.x *2.3 + u_seed * 5.0, 7.0);
        float mrn = 0.09 + 0.08 * ridged1D(p.x * 4.2 + u_seed * 7.0, 13.0);
        vec3 mHorizon = skyGradient(0.18, day, dusk);
        vec3 mFar = mix(vec3(0.012, 0.016, 0.035), mHorizon, 0.55);
        vec3 mMid = mix(vec3(0.008, 0.011, 0.026), mHorizon, 0.30);
        vec3 mNear = vec3(0.006, 0.008, 0.018);
        float mFarMask = smoothstep(0.003, -0.003, mirrorY - mrf);
        float mMidMask = smoothstep(0.003, -0.003, mirrorY - mrm);
        float mNearMask = smoothstep(0.003, -0.003, mirrorY - mrn);
        vec3 mCol = lakeCol;
        mCol = mix(mCol, mFar * 0.6, mFarMask * 0.8);
        mCol = mix(mCol, mMid * 0.6, mMidMask * 0.8);
        mCol = mix(mCol, mNear * 0.6, mNearMask * 0.8);
        lakeCol = mCol;
        float ripple = sin(uv.y * 180.0 + u_time * 1.5
                           + sin(uv.x * 40.0 + u_time * 0.7) * 2.0) * 0.015;
        lakeCol += ripple * mix(vec3(0.045, 0.075, 0.170),
                                vec3(0.640, 0.270, 0.130), dusk);
        // soft bright reflection column under the sun or the moon,
        // only when that body sits above the far ridge line
        float colMask = 0.0;
        vec3 colCol = vec3(0.0);
        float colUp = 0.0;
        if (sunH > 0.0 && sunP.y > mrf) {
            colMask = exp(-pow((p.x - sunP.x) / 0.05, 2.0));
            colCol = sunCol;
            colUp = sunUp;
        } else if (moonP.y > mrf && nightF > 0.0) {
            colMask = exp(-pow((p.x - moonP.x) / 0.05, 2.0));
            colCol = u_c3;
            colUp = moonUp * nightF;
        }
        float flicker = 0.6 + 0.4 * sin(uv.y * 120.0 + u_time * 3.0
                                        + sin(uv.x * 30.0 + u_time) * 2.0);
        lakeCol += colCol * colMask * flicker * 0.35 * colUp;
        float lakeMask = smoothstep(shore + 0.004, shore - 0.002, uv.y);
        sky = mix(sky, lakeCol, lakeMask);
    }

    // ---- energy ----
    sky *= 1.0 + 0.08 * u_energy;

    fragColor = vec4(clamp(sky, 0.0, 1.0), 1.0);
}
