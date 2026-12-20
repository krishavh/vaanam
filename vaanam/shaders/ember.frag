// Ember: a dark hearth with floating embers.

float hash21(vec2 p) {
    vec3 p3 = fract(vec3(p.xyx) * 0.1031);
    p3 += dot(p3, p3.yzx + 33.33);
    return fract((p3.x + p3.y) * p3.z);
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

const mat2 ROT = mat2(0.8, 0.6, -0.6, 0.8);

float fbm(vec2 p) {
    float v = 0.0;
    float a = 0.5;
    for (int i = 0; i < 5; i++) {
        v += a * noise(p);
        p = ROT * p * 2.02 + 11.7;
        a *= 0.5;
    }
    return v;
}

// One layer of sparks. 3x3 neighbour loop so glows cross cell borders.
// rise = seconds a spark needs to cross the whole picture height.
vec3 ember_layer(vec2 p, float t, float n, float rise, float thresh, float gain) {
    float speed = n * 0.55 / rise;
    vec2 g = vec2(p.x * n, p.y * n * 0.55 - t * speed);
    vec2 base = floor(g);
    vec3 acc = vec3(0.0);

    for (int j = -1; j <= 1; j++) {
        for (int i = -1; i <= 1; i++) {
            vec2 id = base + vec2(float(i), float(j));

            float h1 = hash21(id + 1.7);
            float h2 = hash21(id + 5.3);
            float h3 = hash21(id + 9.1);
            float h4 = hash21(id + 13.7);
            float h5 = hash21(id + 21.1);
            float h6 = hash21(id + 27.3);

            // spark position inside the cell: full random x and y
            vec2 sp = vec2(0.15 + 0.7 * h1, 0.15 + 0.7 * h2);
            // sideways wobble
            sp.x += 0.07 * sin(t * (0.4 + 0.5 * h3) + h4 * 6.28);

            // spark height in picture coords, from the cell id (not the pixel)
            float spark_py = (id.y + sp.y + t * speed) / (n * 0.55);

            // fade in at the bottom, burn out towards the top
            float fade = smoothstep(0.02, 0.15, spark_py)
                       * (1.0 - smoothstep(0.40, 0.95, spark_py + h3 * 0.35));
            float flick = 0.75 + 0.25 * sin(t * 6.0 * h1 + h2 * 40.0);
            float on = step(thresh, h4);

            // distance from the pixel to the spark
            vec2 d = (g - id) - sp;
            float dd = dot(d, d);

            // size variation 0.5x .. 1.6x
            float sz = mix(0.5, 1.6, h5);

            // point-like core, dim wide halo
            float cr = 0.035 * sz;
            float hr = 0.22 * sz;
            float core = exp(-dd / (cr * cr));
            float halo = exp(-dd / (hr * hr)) * 0.25;

            vec3 c = u_c3 * core * 1.15 + u_c1 * halo;

            // 1 in 8: soft out-of-focus bokeh disc
            float bokeh = step(0.875, h6);
            float br = 0.30 * sz;
            float bd = length(d);
            float disc = (1.0 - smoothstep(br * 0.55, br, bd)) * 0.18;
            c = mix(c, u_c1 * disc, bokeh);

            acc += c * (fade * flick * on * gain);
        }
    }
    return acc;
}

void main() {
    vec2 uv = gl_FragCoord.xy / u_res;
    float aspect = u_res.x / u_res.y;
    vec2 p = vec2((uv.x - 0.5) * aspect, uv.y);

    float t = u_time;
    float bright = 1.0 + 0.08 * u_energy;

    vec3 col = u_bg;

    // soft heat glow from below
    float hg = exp(-p.y * 4.5) * exp(-p.x * p.x * 1.1);
    col += mix(u_c2, u_c1, hg) * hg * 0.55;

    // subtle rising smoke, domain warped
    vec2 q = vec2(p.x * 1.6, p.y * 1.1 - t * 0.035) + u_seed;
    float w = fbm(q + vec2(0.0, t * 0.01));
    float sm = fbm(q * 1.4 + 2.2 * vec2(w, -w) + 3.0);
    sm = smoothstep(0.40, 0.90, sm);
    col += (u_c2 * 0.50 + u_c1 * 0.12) * sm * (0.06 + 0.40 * exp(-p.y * 2.6));
    col *= 1.0 - 0.20 * sm * uv.y;

    // low uneven coal bed: ~6 % of the picture, noisy top edge
    float top = 0.060
              + 0.020 * (noise(vec2(p.x * 6.0, 3.0)) - 0.5)
              + 0.012 * (noise(vec2(p.x * 17.0, 7.0)) - 0.5);
    float bed = smoothstep(top, top - 0.015, p.y);

    // cellular bright spots separated by dark cracks
    vec2 cp = vec2(p.x * 14.0, p.y * 42.0) + u_seed;
    float rn = 1.0 - abs(2.0 * noise(cp) - 1.0);
    float spots = pow(rn, 3.0);
    float pulse = 0.70 + 0.30 * sin(t * 0.9 + 6.28 * noise(vec2(p.x * 3.0, 2.0)));
    float heat = spots * pulse;

    vec3 coal = mix(u_c2 * 0.30, u_c1 * 0.95 + u_c3 * 0.35, heat);
    col = mix(col, coal, bed * (0.35 + 0.65 * heat));

    // floating embers: near, mid, far
    float thresh = mix(0.70, 0.66, u_energy);
    col += ember_layer(p, t, 9.0, 12.0, thresh, 1.00);
    col += ember_layer(p, t, 15.0, 20.0, thresh, 0.80);
    col += ember_layer(p, t, 24.0, 30.0, thresh, 0.60);

    // subtle cursor glow
    vec2 cp2 = vec2((u_cursor.x - 0.5) * aspect, u_cursor.y);
    vec2 cd = p - cp2;
    col += u_c1 * 0.10 * exp(-dot(cd, cd) * 5.0);

    col *= bright;
    col = 1.0 - exp(-col * 1.5);
    fragColor = vec4(col, 1.0);
}
