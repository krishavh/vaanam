// koodal.frag - a kolam drawn by a finger in pale moonlit sand, seen from above.
// Source: Nachiyar Tirumoli 4, "koodidu koodale" (o circle, come together).
// u_time: 90 s cycle (drawing, pairing, closing, wind); u_res: render size;
// u_energy: warm light boost; u_c1/c2/c3/bg: theme colors;
// u_cursor: soft glow near the text cursor; u_seed: per-start variation.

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
    for (int i = 0; i < 3; i++) {
        s += a * vnoise(p);
        p = rot * p * 2.03 + 11.7;
        a *= 0.5;
    }
    return s;
}

float ripple(vec2 p) {
    float phase = dot(p, vec2(14.0, 78.0)) + 5.0 * vnoise(p * 2.2) + 2.0 * vnoise(p * 6.0);
    float s = 0.5 + 0.5 * sin(phase);
    return 0.0060 * pow(s, 1.6);
}

float dunes(vec2 p) {
    return 0.0022 * fbm(p * 9.0);
}

float ground(vec2 p) {
    return ripple(p) + dunes(p);
}

float furrowProfile(float d, vec2 p) {
    float groove = -0.0125 * exp(-pow(d / 0.0085, 2.0));
    float rim = 0.0060 * exp(-pow((d - 0.0180) / 0.0070, 2.0));
    rim *= 0.75 + 0.5 * vnoise(p * 60.0);
    return groove + rim;
}

float furrowSlope(float d, vec2 p) {
    float g = -0.0125 * exp(-pow(d / 0.0085, 2.0)) * (-2.0 * d / (0.0085 * 0.0085));
    float rim = 0.0060 * exp(-pow((d - 0.0180) / 0.0070, 2.0));
    float rimD = rim * (-2.0 * (d - 0.0180) / (0.0070 * 0.0070));
    float rimN = 0.75 + 0.5 * vnoise(p * 60.0);
    return g + rimD * rimN;
}

// Returns distance to nearest curve, its depth factor, accumulated light,
// and the unit gradient of the distance field (direction away from the curve).
void curveInfo(vec2 p, float cyc, out float dmin, out float depth, out float light, out vec2 grad) {
    dmin = 1e9;
    depth = 0.0;
    light = 0.0;
    grad = vec2(0.0, 1.0);

    vec2 pc = vec2(0.38, 0.00);
    float sector = 0.62831853; // 36 deg
    float halfAng = 0.31415927;   // 18 deg
    float ang0 = 0.31415927;   // 18 deg

    // Wind depth: fills from right to left during 80..90 s.
    float wind = 1.0;
    if (cyc > 80.0) {
        float front = mix(0.85, -0.85, clamp((cyc - 80.0) / 10.0, 0.0, 1.0));
        wind = 1.0 - smoothstep(front - 0.12, front + 0.12, p.x);
    }

    // Big circle
    {
        vec2 q = p - pc;
        float r = length(q);
        float a = atan(q.y, q.x);
        float rad = 0.375 + 0.003 * sin(3.0 * a + 1.0) + 0.002 * sin(7.0 * a + 2.0);
        float d = abs(r - rad);
        float bigDrawn;
        if (cyc < 13.0) bigDrawn = clamp(cyc / 13.0, 0.0, 1.0) * 0.9611;
        else if (cyc < 66.0) bigDrawn = 0.9611;
        else if (cyc < 70.0) bigDrawn = mix(0.9611, 1.0, (cyc - 66.0) / 4.0);
        else bigDrawn = 1.0;
        // Start at the top (90 deg); the gap of 14 deg sits just before it.
        float frac = fract((a - 1.5707963) / 6.2831853);
        float drawn = (bigDrawn >= 0.999) ? 1.0 : 1.0 - smoothstep(bigDrawn - 0.02, bigDrawn + 0.02, frac);
        float dep = drawn * wind;
        if (d < dmin) {
            dmin = d;
            depth = dep;
            grad = normalize(q) * sign(r - rad);
        }
        // Light on big circle after closing
        if (cyc > 70.0) {
            float aGap = 4.276; // 245 deg
            float da = abs(mod(a - aGap + 3.14159265, 6.2831853) - 3.14159265);
            float front = clamp((cyc - 70.0) / 2.5, 0.0, 1.0) * 3.14159265;
            float lit = 1.0 - smoothstep(front - 0.15, front + 0.15, da);
            if (cyc > 72.5) lit = 1.0;
            if (cyc > 80.0) lit *= 1.0 - clamp((cyc - 80.0) / 10.0, 0.0, 1.0);
            float breathe = 1.0 + 0.08 * sin(cyc * 0.9);
            light += lit * breathe * 0.75 * exp(-pow(d / 0.0070, 2.0));
        }
    }

    // Middle circle: one furrow, lit with the closing of the big circle.
    {
        vec2 q = p - pc;
        float r = length(q);
        float d = abs(r - 0.055);
        float start = 63.0;
        float prog = clamp((cyc - start) / 2.0, 0.0, 1.0);
        float a = atan(q.y, q.x);
        float frac = fract((a - 1.5707963) / 6.2831853);
        float drawn = (prog >= 0.999) ? 1.0 : 1.0 - smoothstep(prog - 0.02, prog + 0.02, frac);
        float dep = drawn * wind;
        if (d < dmin) {
            dmin = d;
            depth = dep;
            grad = normalize(q) * sign(r - 0.055);
        }
        if (cyc > 70.0) {
            float lit = clamp((cyc - 70.0) / 2.5, 0.0, 1.0);
            if (cyc > 80.0) lit *= 1.0 - clamp((cyc - 80.0) / 10.0, 0.0, 1.0);
            float breathe = 1.0 + 0.08 * sin(cyc * 0.9);
            light += lit * breathe * 0.75 * exp(-pow(d / 0.0070, 2.0));
        }
    }

    // Folded sectors: own and two neighbours
    float a = atan(p.y - pc.y, p.x - pc.x);
    float k0 = floor((a - ang0 + halfAng) / sector);
    for (int j = -1; j <= 1; j++) {
        float k = k0 + float(j);
        float ang = ang0 + k * sector;
        vec2 dir = vec2(cos(ang), sin(ang));

        // Outer circle
        vec2 cOut = pc + 0.285 * dir;
        float rOut = 0.046;
        vec2 qOut = p - cOut;
        float dOut = abs(length(qOut) - rOut);
        float startOut = 14.0 + 1.5 * mod(k + 10.0, 10.0);
        float progOut = clamp((cyc - startOut) / 1.5, 0.0, 1.0);
        float aOut = atan(qOut.y, qOut.x);
        float aStartOut = atan(pc.y - cOut.y, pc.x - cOut.x);
        float fracOut = fract((aOut - aStartOut) / 6.2831853);
        float drawnOut = (progOut >= 0.999) ? 1.0 : 1.0 - smoothstep(progOut - 0.02, progOut + 0.02, fracOut);
        float depOut = drawnOut * wind;
        if (dOut < dmin) {
            dmin = dOut;
            depth = depOut;
            grad = normalize(qOut) * sign(length(qOut) - rOut);
        }

        // Inner circle
        vec2 cIn = pc + 0.160 * vec2(cos(ang - halfAng), sin(ang - halfAng));
        float rIn = 0.034;
        vec2 qIn = p - cIn;
        float dIn = abs(length(qIn) - rIn);
        float startIn = 29.0 + 1.3 * mod(k + 10.0, 10.0);
        float progIn = clamp((cyc - startIn) / 1.3, 0.0, 1.0);
        float aIn = atan(qIn.y, qIn.x);
        float aStartIn = atan(pc.y - cIn.y, pc.x - cIn.x);
        float fracIn = fract((aIn - aStartIn) / 6.2831853);
        float drawnIn = (progIn >= 0.999) ? 1.0 : 1.0 - smoothstep(progIn - 0.02, progIn + 0.02, fracIn);
        float depIn = drawnIn * wind;
        if (dIn < dmin) {
            dmin = dIn;
            depth = depIn;
            grad = normalize(qIn) * sign(length(qIn) - rIn);
        }

        // Stem: quarter arc from inner to outer, clipped to the rims.
        vec2 A = cIn;
        vec2 B = cOut;
        vec2 AB = B - A;
        float chord = length(AB);
        float R = chord * 0.70710678;
        vec2 M = (A + B) * 0.5;
        vec2 nrm = normalize(vec2(-AB.y, AB.x));
        float h = sqrt(max(R * R - (chord * 0.5) * (chord * 0.5), 0.0));
        vec2 C = M + nrm * h;
        vec2 va = A - C;
        vec2 vb = B - C;
        vec2 vp = p - C;
        float angA = atan(va.y, va.x);
        float angB = atan(vb.y, vb.x);
        float angP = atan(vp.y, vp.x);
        float dAng = angB - angA;
        if (dAng > 3.14159265) dAng -= 6.2831853;
        if (dAng < -3.14159265) dAng += 6.2831853;
        float dp = angP - angA;
        if (dp > 3.14159265) dp -= 6.2831853;
        if (dp < -3.14159265) dp += 6.2831853;
        float tArc = dp / dAng;
        float dStem = 1e9;
        vec2 gStem = vec2(0.0, 1.0);
        if (tArc >= 0.0 && tArc <= 1.0) {
            float rr = length(vp);
            dStem = abs(rr - R);
            gStem = normalize(vp) * sign(rr - R);
        }
        // A stem must begin and end exactly on the rims: inside either
        // circle the stem distance does not count.
        if (length(qIn) < rIn || length(qOut) < rOut) {
            dStem = 10.0;
        }
        float startStem = 44.0 + 1.8 * mod(k + 10.0, 10.0);
        float progStem = clamp((cyc - startStem) / 1.8, 0.0, 1.0);
        float drawnStem = (progStem >= 0.999) ? 1.0 : 1.0 - smoothstep(progStem - 0.02, progStem + 0.02, tArc);
        float depStem = drawnStem * wind;
        if (dStem < dmin) {
            dmin = dStem;
            depth = depStem;
            grad = gStem;
        }

        // Light for paired circles and stem
        float pairStart = 44.0 + 1.8 * mod(k + 10.0, 10.0);
        float pairProg = clamp((cyc - pairStart) / 1.8, 0.0, 1.0);
        if (pairProg > 0.0) {
            float lit = smoothstep(0.0, 1.0, pairProg);
            if (cyc > 80.0) lit *= 1.0 - clamp((cyc - 80.0) / 10.0, 0.0, 1.0);
            float dPair = min(dOut, min(dIn, dStem));
            light += lit * 0.75 * exp(-pow(dPair / 0.0070, 2.0));
        }
    }
}

float heightAt(vec2 p, float cyc) {
    float dmin, depth, light;
    vec2 grad;
    curveInfo(p, cyc, dmin, depth, light, grad);
    float furrow = furrowProfile(dmin, p) * depth;
    float insideBig = smoothstep(0.375 + 0.01, 0.375 - 0.01, length(p - vec2(0.38, 0.00)));
    float bigDrawn = (cyc < 13.0) ? clamp(cyc / 13.0, 0.0, 1.0) * 0.9611 : 0.9611;
    float flatten = max(smoothstep(0.035, 0.0, dmin) * depth, insideBig * bigDrawn);
    float rippleAmp = mix(1.0, 0.35, flatten);
    return dunes(p) + ripple(p) * rippleAmp + furrow;
}

void main() {
    vec2 uv = gl_FragCoord.xy / u_res;
    float aspect = u_res.x / u_res.y;
    vec2 p = vec2((uv.x - 0.5) * aspect, uv.y - 0.5);
    p.x += 0.80 * u_side;                             // the picture moves aside for the side panel
    float t = u_time;
    float energy = clamp(u_energy, 0.0, 1.0);
    float px = 1.0 / u_res.y;
    float cyc = mod(t + 25.0, 90.0);

    // ---- SAND HEIGHT AND SLOPE ----
    // The curve distance is computed once; the furrow slope comes from the
    // profile derivative times the gradient of the distance field. Only the
    // ripples are sampled three times.
    float dmin, depth, light;
    vec2 grad;
    curveInfo(p, cyc, dmin, depth, light, grad);
    float e = 0.0016;
    float rx = (ripple(p + vec2(e, 0.0)) - ripple(p)) / e;
    float ry = (ripple(p + vec2(0.0, e)) - ripple(p)) / e;
    float insideBig = smoothstep(0.375 + 0.01, 0.375 - 0.01, length(p - vec2(0.38, 0.00)));
    float bigDrawn = (cyc < 13.0) ? clamp(cyc / 13.0, 0.0, 1.0) * 0.9611 : 0.9611;
    float flatten = max(smoothstep(0.035, 0.0, dmin) * depth, insideBig * bigDrawn);
    float rippleAmp = mix(1.0, 0.15, flatten);
    float slopeF = furrowSlope(dmin, p) * depth;
    float dhx = rx * rippleAmp * 0.22 + slopeF * grad.x;
    float dhy = ry * rippleAmp * 0.22 + slopeF * grad.y;
    vec3 n = normalize(vec3(-dhx, -dhy, 1.0));
    vec3 L = normalize(vec3(0.62, 0.48, 0.42));
    float lit = clamp(dot(n, L), 0.0, 1.0);

    // ---- SAND COLOR ----
    float side = mix(0.30, 1.0, smoothstep(-0.70, 0.30, p.x));
    vec3 sandDark = vec3(0.070, 0.090, 0.150);
    vec3 sandLight = vec3(0.560, 0.590, 0.660);
    vec3 col = mix(sandDark, sandLight, pow(lit, 1.15)) * side;

    // Fine grain and quartz glints
    float grain = (hash21(gl_FragCoord.xy + u_seed) - 0.5) * 0.14;
    col *= 1.0 + grain;
    float qg = hash21(floor(gl_FragCoord.xy * 0.5) + u_seed * 7.0);
    if (qg > 0.9989) {
        float tw = 0.5 + 0.5 * sin(t * 1.3 + qg * 100.0);
        col += vec3(0.55, 0.65, 0.85) * tw * 0.35;
    }

    // ---- FURROW LIGHT ----
    vec3 warm = vec3(1.0, 0.86, 0.62);
    col += warm * light * (1.0 + 0.2 * energy) * side;

    // ---- PALM FROND SHADOW ----
    // A slightly curved rib from (0.86, 0.52) to (0.50, 0.30) with 22
    // leaflets on each side, every 1/22 in the rib parameter u, at 35 deg
    // to the rib, length 0.10 * sin(pi * (0.15 + 0.8 * u)), half width
    // 0.0030 with a soft edge of 0.004.
    {
        vec2 A = vec2(0.86, 0.52);
        vec2 B = vec2(0.50, 0.30);
        vec2 AB = B - A;
        float ab2 = dot(AB, AB);
        vec2 perp = normalize(vec2(-AB.y, AB.x));
        float bulge = 0.045;
        float u = clamp(dot(p - A, AB) / ab2, 0.0, 1.0);
        vec2 R = A + AB * u + perp * bulge * 4.0 * u * (1.0 - u);
        vec2 T = AB + perp * bulge * 4.0 * (1.0 - 2.0 * u);
        u = clamp(u + dot(p - R, T) / dot(T, T), 0.0, 1.0);
        R = A + AB * u + perp * bulge * 4.0 * u * (1.0 - u);
        float dRib = length(p - R);
        float rib = smoothstep(0.008, 0.004, dRib);
        float leaf = 0.0;
        float ca = cos(0.6108652);
        float sa = sin(0.6108652);
        for (int i = 0; i < 22; i++) {
            float ui = (float(i) + 0.5) / 22.0;
            vec2 Ri = A + AB * ui + perp * bulge * 4.0 * ui * (1.0 - ui);
            vec2 Ti = normalize(AB + perp * bulge * 4.0 * (1.0 - 2.0 * ui));
            float len = 0.10 * sin(3.14159265 * (0.15 + 0.8 * ui));
            vec2 d1 = vec2(Ti.x * ca - Ti.y * sa, Ti.x * sa + Ti.y * ca);
            vec2 d2 = vec2(Ti.x * ca + Ti.y * sa, -Ti.x * sa + Ti.y * ca);
            vec2 q = p - Ri;
            float t1 = clamp(dot(q, d1), 0.0, len);
            float t2 = clamp(dot(q, d2), 0.0, len);
            float e1 = length(q - d1 * t1);
            float e2 = length(q - d2 * t2);
            leaf = max(leaf, smoothstep(0.0070, 0.0030, min(e1, e2)));
        }
        float frond = max(rib, leaf);
        col *= 1.0 - 0.62 * frond * side;
    }

    // ---- PUNNAI FLOWERS ----
    vec2 f1 = vec2(0.70, -0.42);
    vec2 f2 = vec2(-0.08, -0.40);
    for (int i = 0; i < 2; i++) {
        vec2 fc = (i == 0) ? f1 : f2;
        vec2 q = p - fc;
        float r = length(q);
        if (r < 0.06) {
            float a = atan(q.y, q.x);
            float petal = 0.0;
            for (int j = 0; j < 4; j++) {
                float pa = float(j) * 1.5707963 + 0.4;
                vec2 pd = vec2(cos(pa), sin(pa)) * 0.010;
                petal = max(petal, smoothstep(0.011, 0.009, length(q - pd)));
            }
            vec3 fcol = vec3(0.92, 0.92, 0.88);
            float heart = smoothstep(0.006, 0.004, r);
            fcol = mix(fcol, vec3(0.95, 0.75, 0.20), heart);
            col = mix(col, fcol * side, petal);
            // Shadow to lower left
            vec2 sh = q - vec2(-0.004, -0.004);
            col *= 1.0 - 0.30 * smoothstep(0.03, 0.0, length(sh)) * side;
        }
    }

    // ---- BIRD TRACK ----
    for (int i = 0; i < 9; i++) {
        float fi = float(i);
        vec2 bp = vec2(-0.75 + fi * 0.045, -0.45 + fi * 0.015 + 0.01 * sin(fi * 2.0));
        vec2 q = p - bp;
        float r = length(q);
        if (r < 0.03) {
            float a = atan(q.y, q.x);
            float toe = 0.0;
            for (int j = -1; j <= 1; j++) {
                float ta = float(j) * 0.5 + 0.3;
                vec2 td = vec2(cos(ta), sin(ta)) * 0.008;
                toe = max(toe, smoothstep(0.0025, 0.0015, length(q - td)));
            }
            col *= 1.0 - 0.35 * toe * side;
        }
    }

    // ---- WIND VEIL ----
    if (cyc > 80.0) {
        float w = clamp((cyc - 80.0) / 10.0, 0.0, 1.0);
        float streak = 0.5 + 0.5 * sin(dot(p, vec2(1.0, 0.25)) * 180.0 - t * 12.0);
        col += vec3(0.55, 0.58, 0.65) * streak * 0.10 * w * side;
    }

    // ---- CURSOR GLOW ----
    vec2 cuv = vec2(u_cursor.x, u_cursor.y);
    float cd = length((p - vec2((cuv.x - 0.5) * aspect, cuv.y - 0.5)) * vec2(1.0, 1.4));
    col += mix(u_c1, u_c2, 0.5) * exp(-cd * 5.0) * 0.05;

    // Dither
    float dither = (hash21(gl_FragCoord.xy + u_seed) - 0.5) / 255.0;
    col += dither;

    fragColor = vec4(col, 1.0);
}
