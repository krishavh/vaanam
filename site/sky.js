/* The skies of Vaanam in a web page: the same scene shaders as the app, drawn with WebGL2. */
(function () {
  'use strict';

  var T = [
    ['wheel', 'Kolam wheel', '#ff9f7a', [.96, .62, .36], [.72, .22, .36], [1, .93, .82], [.032, .014, .020]],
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
    ['mecha', 'Mecha', '#4d9bff', [.95, .20, .16], [.16, .48, 1], [.76, .86, 1], [.012, .016, .034]],
    ['karthigai', 'Karthigai', '#ffb45a', [1, .62, .2], [.8, .26, .1], [1, .9, .66], [.012, .01, .024]],
    ['kurinji', 'Kurinji', '#a99cff', [1, .72, .26], [.36, .34, .92], [.93, .92, 1], [.01, .012, .034]],
    ['mullai', 'Mullai', '#9fdc8c', [.55, .85, .5], [.8, .3, .34], [.97, .98, .92], [.01, .022, .02]],
    ['marutham', 'Marutham', '#ff9e90', [.98, .55, .5], [.34, .5, .62], [1, .9, .8], [.012, .022, .036]],
    ['neithal', 'Neithal', '#ff9e66', [1, .5, .26], [.22, .4, .62], [1, .88, .72], [.02, .024, .04]],
    ['paalai', 'Paalai', '#ff9a4c', [1, .42, .14], [.5, .24, .12], [1, .82, .52], [.034, .018, .012]],
    ['margazhi', 'Margazhi', '#ffc06c', [1, .7, .3], [.3, .42, .66], [.95, .95, .92], [.01, .014, .026]],
    ['koodal', 'Koodal', '#b4c6f6', [.62, .72, .95], [.26, .32, .5], [.96, .94, .86], [.016, .02, .036]],
    ['vizha', 'Vizha', '#ffbe62', [1, .74, .32], [.62, .12, .1], [1, .94, .84], [.03, .014, .014]]
  ].map(function (t) { return { name: t[0], label: t[1], accent: t[2], c1: t[3], c2: t[4], c3: t[5], bg: t[6] }; });

  var HEAD = '#version 300 es\nprecision highp float;\nprecision highp int;\nprecision highp sampler2D;\n' +
    'uniform float u_time; uniform vec2 u_res; uniform float u_energy; uniform float u_spin; uniform uvec4 u_own[6]; uniform vec4 u_ownk; uniform vec3 u_c1; uniform vec3 u_c2; uniform vec3 u_c3; uniform vec3 u_bg;\n' +
    'uniform vec2 u_cursor; uniform float u_seed; uniform float u_daytime; uniform float u_moonage; uniform vec4 u_fireball;\n' +
    'uniform sampler2D u_mask; uniform vec2 u_mask_size; uniform float u_side;\nout vec4 fragColor;\n';
  var VERT = '#version 300 es\nvoid main(){vec2 p=vec2(float((gl_VertexID<<1)&2),float(gl_VertexID&2));gl_Position=vec4(p*2.0-1.0,0.0,1.0);}';
  var JOIN = '#version 300 es\nprecision highp float;\nuniform sampler2D a; uniform sampler2D b; uniform vec2 r; out vec4 o;\n' +
    'void main(){vec2 u=gl_FragCoord.xy/r;o=vec4(texture(a,u).rgb,texture(b,u).r);}';
  var OWN = ['own[0]', 'ownk'];                      // a kolam that you made
  var W = ['at', 'rot', 'turn', 'show', 'clock', 'dive', 'mouse'];          // only the wheel has these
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
    var full = coarse ? 5e5 : 1.5e6, budget = full, good = 0, fails = {};
    var programs = new Map(), sources = new Map();
    var vao, blank, plate = null, plateSize = [0, 0], plateWait = null;
    var par, lost = false, paused = still, raf = 0, token = 0;
    var now = null, cur = null, time = 40, last = 0, drawn = 0, slow = 0, frames = 0;
    var seed = Math.random() * 10, cursor = [.2, .8];
    var fire = { age: -1, s: 1, z: 0, hit: false };
    var size = { w: 0, h: 0 }, wheel = null, rate = 14, own = null, snap = opts.snap || null, snapRun = null;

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
    function text(name) {
      if (!sources.has(name)) {
        var job = fetch(base + name + '.frag').then(function (r) { if (!r.ok) throw new Error(name + ' ' + r.status); return r.text(); });
        sources.set(name, job); job.catch(function () { sources.delete(name); });
      }
      return sources.get(name);
    }
    function program(name) {
      if (programs.has(name)) return programs.get(name);
      // the wheel = the designs of kolam.frag + the camera of wheel.frag
      var src = name === 'wheel' ? Promise.all([text('kolam'), text('wheel')]).then(function (a) { return a[0].split('void main()')[0] + a[1]; }) : text(name);
      var job = src.then(function (s) { return ready(link(HEAD + s)); }).then(function (p) {
        var at = {}; U.concat(name === 'wheel' ? W.concat(OWN) : name === 'kolam' ? OWN : []).forEach(function (u) { at[u] = gl.getUniformLocation(p, 'u_' + u); });
        // one invisible pixel now: some drivers finish their work only at the first drawing, and then the page would stop for a moment
        if (cur) {
          var t = texture(gl.NEAREST), f = gl.createFramebuffer(); gl.texImage2D(gl.TEXTURE_2D, 0, gl.RGBA8, 1, 1, 0, gl.RGBA, gl.UNSIGNED_BYTE, null);
          gl.bindFramebuffer(gl.FRAMEBUFFER, f); gl.framebufferTexture2D(gl.FRAMEBUFFER, gl.COLOR_ATTACHMENT0, gl.TEXTURE_2D, t, 0); gl.bindTexture(gl.TEXTURE_2D, blank);
          gl.viewport(0, 0, 1, 1); gl.useProgram(p); gl.uniform1i(at.mask, 1); gl.drawArrays(gl.TRIANGLES, 0, 3);
          gl.bindFramebuffer(gl.FRAMEBUFFER, null); gl.deleteFramebuffer(f); gl.deleteTexture(t);
        }
        return { p: p, at: at };
      });
      programs.set(name, job);
      job.catch(function () { programs.delete(name); });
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
      if (a.ownk) { gl.uniform4fv(a.ownk, own ? own.k : [0, 0, 0, 1]); gl.uniform4uiv(a['own[0]'], own ? own.bits : new Uint32Array(24)); }
      if (t.name === 'wheel' && wheel) {
        gl.uniform4fv(a.at, wheel.at); gl.uniformMatrix3fv(a.rot, false, wheel.rot); gl.uniform4fv(a.turn, wheel.turn);
        gl.uniform4fv(a.show, wheel.show); gl.uniform4fv(a.clock, wheel.clock); gl.uniform4fv(a.dive, wheel.dive); gl.uniform2fv(a.mouse, cursor);
      }
      gl.drawArrays(gl.TRIANGLES, 0, 3);
    }
    function loop(ts) {
      raf = 0;
      if (paused || lost || document.hidden) return;
      raf = requestAnimationFrame(loop);
      if (!cur) return;
      if (ts - drawn < (cur.theme.name === 'wheel' ? rate : 30)) return;   // the wheel follows your hand; the skies run at 30 like the app
      var gap = ts - drawn; drawn = ts;
      var dt = Math.min(Math.max((ts - last) / 1000, 0), .1); last = ts; time += dt;
      tell('onframe', dt, time);
      if (fire.age >= 0) {
        fire.age += dt;
        if (!fire.hit && fire.age >= FLIGHT) { fire.hit = true; tell('onfire', 'burst'); }
        if (fire.age > FIRE_END) fire.age = -1;
      }
      // Too slow: fewer pixels. Fast for a while again: more pixels, but not above a size that was too slow twice.
      if (gap < 400) {
        slow += gap;
        if (++frames === 24) {
          var mean = slow / 24, quick = cur.theme.name === 'wheel' && rate < 20; slow = frames = 0;
          if (mean > (quick ? 27 : 50) && budget > 1.6e5) { fails[Math.round(budget)] = (fails[Math.round(budget)] || 0) + 1; budget = Math.max(1.6e5, budget * .7); good = 0; resize(); }
          else if (mean < (quick ? 19 : 37) && budget < full) { if (++good > 9) { good = 0; var up = Math.min(full, budget / .7); if (!(fails[Math.round(up)] > 1)) { budget = up; resize(); } } }
          else good = 0;
        }
      }
      draw();
    }
    /* The old sky stays as a picture on top and a hole opens in it. */
    function iris() {
      if (!snap || lost || still) return;
      draw(); snap.width = canvas.width; snap.height = canvas.height; snap.getContext('2d').drawImage(canvas, 0, 0);
      var o = opts.iris ? opts.iris() : [.5, .5]; snap.style.setProperty('--ix', o[0] * 100 + '%'); snap.style.setProperty('--iy', o[1] * 100 + '%');
      if (snapRun) snapRun.cancel();
      snap.style.visibility = 'visible';
      snapRun = snap.animate([{ '--ir': '-22%' }, { '--ir': '125%' }], { duration: 1300, easing: 'cubic-bezier(.5,0,.3,1)', fill: 'forwards' });
      snapRun.onfinish = function () { snap.style.visibility = 'hidden'; snap.width = snap.height = 1; };
    }
    function poke() { if (paused || document.hidden) draw(); else if (!raf) { last = drawn = performance.now(); raf = requestAnimationFrame(loop); } }
    function tell(k, a, b) { if (opts[k]) try { opts[k](a, b); } catch (e) { console.warn(e); } }
    function wait(ms) { return new Promise(function (r) { setTimeout(r, ms); }); }

    var api = {
      list: T.filter(function (t) { return t.name !== 'wheel'; }).map(function (t) { return { name: t.name, label: t.label, accent: t.accent }; }),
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
          if (!first) iris();
          cur = { theme: theme, prog: r[0] }; slow = frames = 0;
          if (still && name !== 'wheel') time = 60;
          if (name === 'kolam') seed = freshKolam();
          resize(); tell('onframe', 0, time); draw(); poke(); canvas.style.opacity = '1';
          tell('onchange', name, theme);
        }).catch(function (e) {
          console.warn('sky ' + name + ':', e.message);
          if (my === token) { now = cur ? cur.theme.name : null; canvas.style.opacity = cur ? '1' : '0'; }
        });
      },
      preload: function (name) { return program(name).catch(function () {}); },
      fire: function (s) {
        if (fire.age >= 0 && fire.age < 5) return;
        fire = { age: 0, s: s || 1, z: Math.random(), hit: false }; tell('onfire', 'start');
      },
      pointer: function (x, y) { cursor = [x, 1 - y]; },
      wheel: function (w) { wheel = w; if (paused) draw(); },
      own: function (o, every) { own = o && { bits: o.bits, k: o.k.concat(every || 1) }; },
      rate: function (ms) { if (ms !== rate) { rate = ms; slow = frames = 0; } },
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
