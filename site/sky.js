/* The skies of Vaanam in a web page: the same scene shaders as the app, drawn with WebGL2. */
(function () {
  'use strict';

  var T = [
    ['ursid', 'Ursid', '#5fd6e0', [.98, .72, .40], [.10, .45, 1], [.10, .85, .80], [.030, .035, .070]],
    ['kolam', 'Kolam', '#ff9f7a', [.96, .62, .36], [.72, .22, .36], [1, .93, .82], [.032, .014, .020]],
    ['sky', 'Sky', '#8fb8ff', [1, .74, .45], [.30, .52, .95], [.78, .84, 1], [.015, .020, .060]],
    ['singularity', 'Singularity', '#ffb56b', [1, .58, .24], [.52, .24, .14], [1, .90, .74], [.008, .008, .014]],
    ['monsoon', 'Monsoon', '#7fc4ff', [1, .66, .30], [.22, .52, .86], [.95, .32, .42], [.016, .026, .044]],
    ['aurora', 'Aurora', '#5cffc8', [.10, .95, .60], [.15, .55, .95], [.62, .30, .95], [.010, .020, .045]],
    ['nebula', 'Nebula', '#c78bff', [.95, .25, .65], [.30, .28, .95], [1, .62, .28], [.030, .018, .055]],
    ['horizon', 'Horizon', '#ff6ec7', [1, .30, .62], [1, .62, .18], [.25, .92, 1], [.055, .020, .075]],
    ['abyss', 'Abyss', '#4fd8ff', [.15, .90, .85], [.08, .35, .85], [.35, .95, .55], [.008, .028, .038]],
    ['ember', 'Ember', '#ffa24a', [1, .48, .12], [.72, .12, .10], [1, .78, .30], [.045, .022, .015]],
    ['void', 'Void', '#9fb4ff', [.55, .65, .85], [.30, .36, .48], [.85, .92, 1], [.020, .024, .039]],
    ['mecha', 'Mecha', '#4d9bff', [.95, .20, .16], [.16, .48, 1], [.76, .86, 1], [.012, .016, .034]]
  ].map(function (t) { return { name: t[0], label: t[1], accent: t[2], c1: t[3], c2: t[4], c3: t[5], bg: t[6] }; });

  var HEAD = '#version 300 es\nprecision highp float;\nprecision highp int;\nprecision highp sampler2D;\n' +
    'uniform float u_time; uniform vec2 u_res; uniform float u_energy; uniform vec3 u_c1; uniform vec3 u_c2; uniform vec3 u_c3; uniform vec3 u_bg;\n' +
    'uniform vec2 u_cursor; uniform float u_seed; uniform float u_daytime; uniform float u_moonage; uniform vec4 u_fireball;\n' +
    'uniform sampler2D u_mask; uniform vec2 u_mask_size; uniform float u_side;\nout vec4 fragColor;\n';
  var VERT = '#version 300 es\nvoid main(){vec2 p=vec2(float((gl_VertexID<<1)&2),float(gl_VertexID&2));gl_Position=vec4(p*2.0-1.0,0.0,1.0);}';
  var JOIN = '#version 300 es\nprecision highp float;\nuniform sampler2D a; uniform sampler2D b; uniform vec2 r; out vec4 o;\n' +
    'void main(){vec2 u=gl_FragCoord.xy/r;o=vec4(texture(a,u).rgb,texture(b,u).r);}';
  var U = ['time', 'res', 'energy', 'c1', 'c2', 'c3', 'bg', 'cursor', 'seed', 'daytime', 'moonage', 'fireball', 'mask', 'mask_size', 'side'];
  var FLIGHT = 1.2, FIRE_END = 14;

  function create(canvas, opts) {
    opts = opts || {};
    var base = opts.base || 'skies/';
    var gl = null;
    try {
      gl = canvas.getContext('webgl2', { alpha: false, antialias: false, depth: false, stencil: false, powerPreference: 'low-power' });
    } catch (e) { gl = null; }
    if (!gl) return null;

    var coarse = matchMedia('(pointer: coarse)').matches;
    var still = matchMedia('(prefers-reduced-motion: reduce)').matches;
    var budget = coarse ? 5e5 : 1.5e6;
    var programs = new Map(), sources = new Map();
    var vao, blank, plate = null, plateSize = [0, 0], plateWait = null;
    var par, lost = false, paused = still, raf = 0, token = 0;
    var now = null, cur = null, time = 40, last = 0, drawn = 0, slow = 0, frames = 0;
    var seed = Math.random() * 10, cursor = [.2, .8];
    var fire = { age: -1, s: 1, z: 0, hit: false };
    var size = { w: 0, h: 0 };

    function setup() {
      par = gl.getExtension('KHR_parallel_shader_compile');
      vao = gl.createVertexArray(); gl.bindVertexArray(vao);
      blank = texture(gl.LINEAR);
      gl.texImage2D(gl.TEXTURE_2D, 0, gl.RGBA8, 1, 1, 0, gl.RGBA, gl.UNSIGNED_BYTE, new Uint8Array(4));
    }
    function texture(min) {
      var t = gl.createTexture();
      gl.activeTexture(gl.TEXTURE1); gl.bindTexture(gl.TEXTURE_2D, t);
      gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_MIN_FILTER, min);
      gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_MAG_FILTER, gl.LINEAR);
      gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_WRAP_S, gl.CLAMP_TO_EDGE);
      gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_WRAP_T, gl.CLAMP_TO_EDGE);
      return t;
    }
    function link(frag) {
      var p = gl.createProgram();
      [[gl.VERTEX_SHADER, VERT], [gl.FRAGMENT_SHADER, frag]].forEach(function (s) {
        var o = gl.createShader(s[0]); gl.shaderSource(o, s[1]); gl.compileShader(o); gl.attachShader(p, o); gl.deleteShader(o);
      });
      gl.linkProgram(p);
      return p;
    }
    function ready(p) {                       // resolves when the driver is done, without blocking the page
      return new Promise(function (ok, no) {
        (function look() {
          if (lost) return no(new Error('context lost'));
          if (par && !gl.getProgramParameter(p, par.COMPLETION_STATUS_KHR)) return setTimeout(look, 16);
          if (gl.getProgramParameter(p, gl.LINK_STATUS)) ok(p); else no(new Error(gl.getProgramInfoLog(p) || 'link'));
        })();
      });
    }
    function program(name) {
      if (programs.has(name)) return programs.get(name);
      var src = sources.get(name) || fetch(base + name + '.frag').then(function (r) {
        if (!r.ok) throw new Error(name + ' ' + r.status);
        return r.text();
      });
      sources.set(name, src);
      var job = src.then(function (s) { return ready(link(HEAD + s)); }).then(function (p) {
        var at = {}; U.forEach(function (u) { at[u] = gl.getUniformLocation(p, 'u_' + u); });
        return { p: p, at: at };
      });
      programs.set(name, job);
      job.catch(function () { programs.delete(name); sources.delete(name); });
      return job;
    }

    /* The garden of Ursid: colour (jpg) and coverage (png) become one texture on the GPU. */
    function picture(file) { var i = new Image(); i.src = base + file; return i.decode().then(function () { return i; }); }
    function loadPlate() {
      if (plateWait) return plateWait;
      plateWait = Promise.all([picture('ursid.jpg'), picture('ursid-a.png'), ready(link(JOIN))]).then(function (r) {
        var max = Math.min(coarse ? 1900 : 3800, gl.getParameter(gl.MAX_TEXTURE_SIZE));
        var w = Math.min(max, r[0].naturalWidth), h = Math.round(r[0].naturalHeight * w / r[0].naturalWidth);
        gl.pixelStorei(gl.UNPACK_FLIP_Y_WEBGL, true);
        gl.pixelStorei(gl.UNPACK_COLORSPACE_CONVERSION_WEBGL, gl.NONE);
        var src = [r[0], r[1]].map(function (im) {
          var t = texture(gl.LINEAR);
          gl.texImage2D(gl.TEXTURE_2D, 0, gl.RGBA8, gl.RGBA, gl.UNSIGNED_BYTE, im);
          return t;
        });
        gl.pixelStorei(gl.UNPACK_FLIP_Y_WEBGL, false);
        var out = texture(gl.LINEAR_MIPMAP_LINEAR), fb = gl.createFramebuffer();
        gl.texImage2D(gl.TEXTURE_2D, 0, gl.RGBA8, w, h, 0, gl.RGBA, gl.UNSIGNED_BYTE, null);
        gl.bindFramebuffer(gl.FRAMEBUFFER, fb);
        gl.framebufferTexture2D(gl.FRAMEBUFFER, gl.COLOR_ATTACHMENT0, gl.TEXTURE_2D, out, 0);
        gl.viewport(0, 0, w, h); gl.useProgram(r[2]);
        src.forEach(function (t, i) { gl.activeTexture(gl.TEXTURE2 + i); gl.bindTexture(gl.TEXTURE_2D, t); });
        gl.uniform1i(gl.getUniformLocation(r[2], 'a'), 2); gl.uniform1i(gl.getUniformLocation(r[2], 'b'), 3);
        gl.uniform2f(gl.getUniformLocation(r[2], 'r'), w, h);
        gl.activeTexture(gl.TEXTURE1); gl.bindTexture(gl.TEXTURE_2D, blank);
        gl.drawArrays(gl.TRIANGLES, 0, 3);
        gl.bindFramebuffer(gl.FRAMEBUFFER, null); gl.deleteFramebuffer(fb); src.forEach(function (t) { gl.deleteTexture(t); });
        gl.bindTexture(gl.TEXTURE_2D, out); gl.generateMipmap(gl.TEXTURE_2D);
        plate = out; plateSize = [w, h]; poke();
      });
      plateWait.catch(function () { plateWait = null; });
      return plateWait;
    }

    function dayNow() {
      var d = new Date(), t = (d.getHours() * 60 + d.getMinutes()) / 1440;
      return t > .27 && t < .69 ? .745 : t;    // broad daylight is too bright behind text: show the evening
    }
    function moonNow() {
      var m = ((Date.now() - Date.UTC(2000, 0, 6, 18, 14)) / 864e5 / 29.530588853) % 1;
      return m < 0 ? m + 1 : m;
    }
    /* The clock of the large kolam is u_time + 400 fract(0.137 seed), one design each 17 s: start at the first dot. */
    function freshKolam() {
      var from = still ? 9 : .2, f = ((17 - time % 17 + from) % 17 + 17 * Math.floor(Math.random() * 22)) / 400;
      return f / .137;
    }
    function resize() {
      var w = canvas.clientWidth || innerWidth, h = canvas.clientHeight || innerHeight;
      if (coarse && w === size.w && Math.abs(h - size.h) < 130) h = size.h;   // the address bar of a phone
      size.w = w; size.h = h;
      var k = Math.min(devicePixelRatio || 1, 2);
      k = Math.min(k, Math.sqrt(budget / Math.max(w * h, 1)));
      var W = Math.max(2, Math.round(w * k)), H = Math.max(2, Math.round(h * k));
      if (canvas.width !== W || canvas.height !== H) { canvas.width = W; canvas.height = H; }
    }
    function draw() {
      if (!cur || lost) return;
      var t = cur.theme, a = cur.prog.at, garden = t.name === 'ursid' && plate;
      gl.viewport(0, 0, canvas.width, canvas.height); gl.useProgram(cur.prog.p);
      gl.activeTexture(gl.TEXTURE1); gl.bindTexture(gl.TEXTURE_2D, garden ? plate : blank);
      gl.uniform1i(a.mask, 1); gl.uniform2f(a.mask_size, garden ? plateSize[0] : 0, garden ? plateSize[1] : 0);
      gl.uniform1f(a.time, time); gl.uniform2f(a.res, canvas.width, canvas.height); gl.uniform1f(a.energy, .15);
      gl.uniform3fv(a.c1, t.c1); gl.uniform3fv(a.c2, t.c2); gl.uniform3fv(a.c3, t.c3); gl.uniform3fv(a.bg, t.bg);
      gl.uniform2f(a.cursor, cursor[0], cursor[1]); gl.uniform1f(a.seed, seed); gl.uniform1f(a.side, 0);
      gl.uniform1f(a.daytime, dayNow()); gl.uniform1f(a.moonage, moonNow());
      gl.uniform4f(a.fireball, fire.age, fire.s, fire.z, FLIGHT);
      gl.drawArrays(gl.TRIANGLES, 0, 3);
    }
    function loop(ts) {
      raf = 0;
      if (paused || lost || document.hidden) return;
      raf = requestAnimationFrame(loop);
      if (!cur) return;
      if (ts - drawn < 30) return;             // about 30 pictures a second, like the app
      var gap = ts - drawn; drawn = ts;
      var dt = Math.min(Math.max((ts - last) / 1000, 0), .1); last = ts; time += dt;
      if (fire.age >= 0) {
        fire.age += dt;
        if (!fire.hit && fire.age >= FLIGHT) { fire.hit = true; tell('onfire', 'burst'); }
        if (fire.age > FIRE_END) fire.age = -1;
      }
      if (gap < 400) { slow += gap; if (++frames === 24) { if (slow / 24 > 50 && budget > 1.2e5) { budget = Math.max(1.2e5, budget * .6); resize(); } slow = frames = 0; } }
      draw();
    }
    function poke() { if (paused || document.hidden) draw(); else if (!raf) { last = drawn = performance.now(); raf = requestAnimationFrame(loop); } }
    function tell(k, a, b) { if (opts[k]) try { opts[k](a, b); } catch (e) { console.warn(e); } }
    function wait(ms) { return new Promise(function (r) { setTimeout(r, ms); }); }

    var api = {
      list: T.map(function (t) { return { name: t.name, label: t.label, accent: t.accent }; }),
      get current() { return now; },
      get paused() { return paused; },
      show: function (name) {
        var theme = T.find(function (t) { return t.name === name; });
        if (!theme || name === now) return Promise.resolve();
        var my = ++token, first = !cur; now = name;
        var need = [program(name)];
        if (name === 'ursid') need.push(Promise.race([loadPlate().catch(function () {}), wait(2500)]));
        return Promise.all(need).then(function (r) {
          if (my !== token) return;
          canvas.style.opacity = '0';
          return wait(first ? 0 : 420).then(function () {
            if (my !== token) return;
            cur = { theme: theme, prog: r[0] }; slow = frames = 0;
            if (still) time = 60;
            if (name === 'kolam') seed = freshKolam();
            resize(); draw(); poke(); canvas.style.opacity = '1';
            tell('onchange', name, theme);
          });
        }).catch(function (e) {
          console.warn('sky ' + name + ':', e.message);
          if (my === token) { now = cur ? cur.theme.name : null; canvas.style.opacity = cur ? '1' : '0'; }
        });
      },
      preload: function (name) { program(name).catch(function () {}); },
      fire: function (s) {
        if (fire.age >= 0 && fire.age < 5) return;
        fire = { age: 0, s: s || 1, z: Math.random(), hit: false }; tell('onfire', 'start');
      },
      pointer: function (x, y) { cursor = [x, 1 - y]; },
      setPaused: function (p) { paused = !!p; poke(); }
    };

    canvas.addEventListener('webglcontextlost', function (e) { e.preventDefault(); lost = true; });
    canvas.addEventListener('webglcontextrestored', function () {
      lost = false; programs.clear(); plate = null; plateWait = null; cur = null; setup();
      var n = now; now = null; if (n) api.show(n);
    });
    document.addEventListener('visibilitychange', function () { if (!document.hidden) poke(); });
    addEventListener('resize', function () { resize(); draw(); });
    setup(); resize();
    return api;
  }

  window.VaanamSky = { create: create };
})();
