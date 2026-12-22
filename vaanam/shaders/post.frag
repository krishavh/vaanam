// Post pass: upscale scene, ripples, frosted glass, cursor glow, vignette, intro, fade, grain, rounded corners.

float hash12(vec2 p) {
    vec3 p3 = fract(vec3(p.xyx) * 0.1031);
    p3 += dot(p3, p3.yzx + 33.33);
    return fract((p3.x + p3.y) * p3.z);
}

float sd_round_rect(vec2 p, vec2 center, vec2 halfSize, float r) {
    float rr = min(r, min(halfSize.x, halfSize.y));
    vec2 q = abs(p - center) - halfSize + vec2(rr);
    return length(max(q, vec2(0.0))) + min(max(q.x, q.y), 0.0) - rr;
}

vec3 sample_blur(vec2 uv, vec2 uvOffset, vec2 res, float rot, float RADIUS) {
    const int TAPS = 16;
    const float GOLDEN = 2.39996323;
    vec3 sum = vec3(0.0);
    for (int i = 0; i < TAPS; i++) {
        float fi = float(i);
        float r = sqrt((fi + 0.5) / float(TAPS)) * RADIUS;
        float a = fi * GOLDEN + rot;
        vec2 off = vec2(cos(a), sin(a)) * r;
        vec2 tuv = clamp(uv + uvOffset + off / res, vec2(0.0), vec2(1.0));
        sum += texture(u_scene, tuv).rgb;
    }
    return sum / float(TAPS);
}

void main() {
    vec2 uv = gl_FragCoord.xy / u_res;
    float aspect = u_res.x / u_res.y;

    // Ripples: compute uv displacement and additive glow.
    vec2 uvOffset = vec2(0.0);
    vec3 rippleGlow = vec3(0.0);
    vec2 pA = vec2(uv.x * aspect, uv.y);
    for (int i = 0; i < 4; i++) {
        vec4 rp = u_ripples[i];
        float age = rp.z;
        if (age >= 0.0) {
            vec2 c = vec2(rp.x * aspect, rp.y);
            vec2 d = pA - c;
            float dist = length(d);
            float radius = age * 0.55;
            float width = 0.060 + age * 0.030;
            float x = (dist - radius) / width;
            float ring = exp(-x * x) * smoothstep(0.0, 0.12, age);
            float amp = rp.w * exp(-age * 2.2);
            vec2 dir = d / max(dist, 1e-4);
            uvOffset += vec2(dir.x / aspect, dir.y) * (0.005 * amp * ring);
            rippleGlow += u_accent * (0.14 * amp * ring);
        }
    }

    // Parallax: the scene is shown slightly zoomed (2.8 %) so that it can shift with the pointer
    // without showing its edges.
    vec2 suv = (uv - 0.5) * 0.972 + 0.5 + u_parallax;
    vec3 sceneCol = texture(u_scene, clamp(suv + uvOffset, vec2(0.0), vec2(1.0))).rgb;

    // Meteors.
    for (int i = 0; i < 3; i++) {
        vec4 m = u_meteors[i];
        if (m.z >= 0.0 && m.w > 0.0) {
            float age = m.z;
            float life = 1.5;
            if (age <= life) {
                vec2 start = vec2(m.x * aspect, m.y);
                vec2 dir = normalize(vec2(0.86, -0.42));
                float t = clamp(age / life, 0.0, 1.0);
                float travel = 0.85 * age * (1.0 - 0.5 * t);
                vec2 head = start + dir * travel;
                float tailLen = 0.28 * m.w;
                vec2 tail = head - dir * tailLen;
                vec2 pa = pA - tail;
                vec2 ba = head - tail;
                float h = clamp(dot(pa, ba) / max(dot(ba, ba), 1e-6), 0.0, 1.0);
                float dist = length(pa - ba * h);
                float width = mix(0.0006, 0.0016, h);
                float line = exp(-dist * dist / max(width * width, 1e-12));
                float fadeIn = smoothstep(0.0, 0.08, age);
                float fadeOut = 1.0 - smoothstep(life - 0.5, life, age);
                float fade = fadeIn * fadeOut;
                float bright = h * 0.45 * m.w * fade;
                vec3 mcol = mix(vec3(1.0), u_accent, 0.35);
                sceneCol += mcol * (line * bright);
                float glow = exp(-length(pA - head) * length(pA - head) / (0.006 * 0.006));
                sceneCol += mcol * (glow * 0.45 * m.w * fade);
            }
        }
    }

    // Ember.
    if (u_ember.x >= 0.0 && u_ember.y > 0.0) {
        float age = u_ember.x;
        float strength = u_ember.y;
        float life = 3.2;
        if (age <= life) {
            float rise = smoothstep(0.0, 0.35, age);
            float fall = 1.0 - smoothstep(0.35, life, age);
            float env = rise * fall;
            float noise = 0.75 + 0.25 * (sin(uv.x * 12.0 + u_time * 0.7) * 0.5 + sin(uv.x * 23.0 - u_time * 1.1) * 0.5);
            float amount = strength * 0.60 * env * exp(-uv.y * 3.6) * noise;
            sceneCol += vec3(0.95, 0.32, 0.10) * amount;
            float low = 1.0 - smoothstep(0.0, 0.12, uv.y);
            sceneCol = mix(sceneCol, vec3(0.95, 0.32, 0.10), 0.25 * env * strength * low);
        }
    }

    // Moon.
    if (u_moon.y > 0.0) {
        float p = u_moon.x;
        float alpha = u_moon.y;
        float mx = mix(0.05, 0.74, p);
        float my = 0.70 + 0.20 * sin(3.14159 * p);
        if (abs(uv.y - my) <= 0.25) {
            vec2 center = vec2(mx * aspect, my);
            vec2 d = pA - center;
            float dist = length(d);
            float radius = 0.020;
            float disc = 1.0 - smoothstep(radius - 0.002, radius + 0.002, dist);
            float phase = clamp(p, 0.0, 1.0);
            float offset = mix(0.1, 2.0, phase) * radius;
            vec2 shadowCenter = center + vec2(offset, 0.0);
            float shadowDist = length(pA - shadowCenter);
            float shadow = 1.0 - smoothstep(radius - 0.002, radius + 0.002, shadowDist);
            float lit = 1.0 - shadow * (1.0 - 0.12);
            vec3 moonCol = mix(vec3(0.96, 0.95, 0.90), u_accent, 0.12);
            float shade = 1.0 - 0.20 * smoothstep(-radius, radius, d.x + d.y);
            sceneCol += moonCol * (disc * lit * shade * alpha);
            float halo = exp(-dist * dist / (0.10 * 0.10)) * 0.16 * alpha;
            sceneCol += moonCol * halo;
            float p_path = (uv.x - 0.05) / 0.69;
            if (p_path >= 0.0 && p_path <= p) {
                float y_path = 0.70 + 0.20 * sin(3.14159 * p_path);
                float d_path = abs(uv.y - y_path);
                float phase_dot = fract(p_path / 0.02);
                float dot = 1.0 - smoothstep(0.0, 0.15, min(phase_dot, 1.0 - phase_dot));
                float dot_mask = dot * (1.0 - smoothstep(0.0, 0.004, d_path));
                sceneCol += moonCol * (dot_mask * 0.10 * alpha);
            }
        }
    }

    // Frosted glass rectangles.
    float maxCov = 0.0;
    float bestDark = 0.0;
    float bestSd = 1e9;
    float bestStrength = 0.0;
    float bestTopY = 0.0;
    float bestBlur = 11.0;
    float shadow = 0.0;
    for (int i = 0; i < 6; i++) {
        vec4 par = u_glass_par[i];
        if (par.y > 0.0) {
            vec4 rc = u_glass_rect[i];
            vec2 center = rc.xy + rc.zw * 0.5;
            vec2 halfSize = rc.zw * 0.5;
            float sd = sd_round_rect(gl_FragCoord.xy, center, halfSize, par.x);
            float cov = (1.0 - smoothstep(-1.0, 1.0, sd)) * par.y;
            if (cov > maxCov) {
                maxCov = cov;
                bestDark = par.z;
                bestSd = sd;
                bestStrength = par.y;
                bestTopY = rc.y + rc.w;
                bestBlur = par.w > 0.0 ? par.w : 11.0;
            }
            if (sd > 0.0) {
                float sh = (1.0 - smoothstep(0.0, 18.0, sd)) * 0.25 * par.y;
                shadow = max(shadow, sh);
            }
        }
    }

    vec3 col = sceneCol;
    col *= (1.0 - shadow);

    if (maxCov > 0.0) {
        float rot = hash12(gl_FragCoord.xy) * 6.2831853;
        vec3 blur = sample_blur(suv, uvOffset, u_res, rot, bestBlur);
        // Dark glass that keeps the scene visible: darken, then compress only the highlights so that
        // text on top keeps its contrast (shadows and color stay).
        vec3 glassCol = blur * (1.0 - bestDark * 0.50);
        float lum = dot(glassCol, vec3(0.299, 0.587, 0.114));
        glassCol *= 1.0 / (1.0 + 1.5 * lum);
        glassCol += u_accent * 0.012;
        col = mix(col, glassCol, maxCov);
    }

    col += rippleGlow;

    // Hairline edge on glass.
    if (maxCov > 0.0) {
        float edge = smoothstep(-1.5, 0.0, bestSd) * (1.0 - smoothstep(0.0, 0.5, bestSd));
        float topFactor = 1.0 - smoothstep(0.0, 2.0, abs(gl_FragCoord.y - bestTopY));
        float edgeAlpha = mix(0.10, 0.18, topFactor) * edge * bestStrength;
        col += vec3(edgeAlpha);
    }

    // Dim outside glass.
    col *= mix(1.0 - u_dim * 0.6, 1.0, maxCov);

    // Cursor glow.
    if (u_cursor.z > 0.0) {
        vec2 cA = vec2(u_cursor.x * aspect, u_cursor.y);
        float d = length(pA - cA);
        float k = 1.5 / (0.16 * 0.16);
        float glow = exp(-d * d * k);
        float intensity = 0.10 * u_cursor.z * (0.85 + 0.15 * u_energy);
        float glassAtten = mix(1.0, 0.6, maxCov);
        col += u_accent * (intensity * glow * glassAtten);
    }

    // Energy lift.
    col *= 1.0 + 0.08 * u_energy;

    // Vignette.
    vec2 vuv = uv * 2.0 - 1.0;
    float vig = 1.0 - 0.28 * smoothstep(0.3, 1.0, length(vuv));
    col *= vig;

    // Intro iris.
    if (u_intro < 1.0) {
        float t = clamp(u_intro, 0.0, 1.0);
        float ease = t * t * (3.0 - 2.0 * t);
        vec2 cA = vec2(0.5 * aspect, 0.5);
        float d = length(pA - cA);
        float maxR = length(vec2(0.5 * aspect, 0.5));
        float reveal = ease * maxR * 1.05;
        float mask = 1.0 - smoothstep(reveal - 0.02, reveal, d);
        col *= mask;
        float bx = (d - reveal) / 0.015;
        float band = exp(-bx * bx);
        col += u_accent * (band * 0.6 * (1.0 - t));
    }

    // Fade.
    col *= u_fade;

    // Film grain / dither.
    float grain = (hash12(gl_FragCoord.xy + vec2(u_time * 13.7, u_time * 7.3)) - 0.5) * (1.5 / 255.0);
    col += vec3(grain);

    // Rounded window corners and premultiplied alpha.
    float winSd = -1.0;
    if (u_corner > 0.5) {
        vec2 center = u_res * 0.5;
        vec2 halfSize = u_res * 0.5;
        winSd = sd_round_rect(gl_FragCoord.xy, center, halfSize, u_corner);
    }
    float cornerCov = 1.0;
    if (u_corner > 0.5) {
        cornerCov = 1.0 - smoothstep(-0.5, 0.5, winSd);
    }
    float glassAlpha = max(u_opacity, 0.92);
    float aBase = mix(u_opacity, glassAlpha, maxCov);
    float alpha = cornerCov * aBase;
    if (u_corner > 0.5) {
        float winEdge = smoothstep(-1.0, 0.0, winSd) * (1.0 - smoothstep(0.0, 0.5, winSd));
        col += vec3(winEdge * 0.08);
    }
    col = clamp(col, vec3(0.0), vec3(1.0));
    fragColor = vec4(col * alpha, alpha);
}
