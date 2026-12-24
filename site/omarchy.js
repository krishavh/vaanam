/* The Omarchy page: one theme for the whole page, and the kolam of the app drawn in its colours. */
(function () {
  'use strict';
  var $ = function (id) { return document.getElementById(id); }, root = document.documentElement;
  var T = window.OmarchyThemes, calm = matchMedia('(prefers-reduced-motion: reduce)').matches, paused = calm, at = 0;

  /* ---- colours ---- */
  function rgb(h) { return [1, 3, 5].map(function (i) { return parseInt(h.substr(i, 2), 16) / 255; }); }
  function hex(c) { return '#' + c.map(function (v) { return Math.round(v * 255).toString(16).padStart(2, '0'); }).join(''); }
  function mix(a, b, k) { return a.map(function (v, i) { return v + (b[i] - v) * k; }); }
  function lum(c) { var l = c.map(function (v) { return v <= .04045 ? v / 12.92 : Math.pow((v + .055) / 1.055, 2.4); }); return .2126 * l[0] + .7152 * l[1] + .0722 * l[2]; }
  function contrast(a, b) { var x = lum(a), y = lum(b); return (Math.max(x, y) + .05) / (Math.min(x, y) + .05); }
  /* A colour for text: as near to the wish as the contrast allows. */
  function readable(c, ground, far, least) { for (var k = 0; k < 1; k += .04) { var m = mix(c, far, k); if (contrast(m, ground) >= least) return m; } return far; }

  function dress(t) {
    var p = t.pal.map(rgb), bg = p[0], light = t.light, end = light ? [0, 0, 0] : [1, 1, 1];
    var fg = readable(contrast(p[15], bg) > contrast(p[7], bg) ? p[15] : p[7], bg, end, 7), accent = rgb(t.accent), sel = rgb(t.selection), s = root.style;
    var on = contrast(bg, accent) > contrast(fg, accent) ? bg : fg; on = readable(on, accent, lum(accent) > .18 ? [0, 0, 0] : [1, 1, 1], 4.5);
    t.pal.forEach(function (c, i) { s.setProperty('--k' + i, c); });
    s.setProperty('--bg', t.pal[0]); s.setProperty('--fg', hex(fg)); s.setProperty('--soft', hex(readable(mix(fg, bg, .3), bg, fg, 5.2)));
    s.setProperty('--accent', t.accent); s.setProperty('--at', hex(readable(accent, bg, fg, 4.6))); s.setProperty('--on', hex(on));
    s.setProperty('--sel', t.selection); s.setProperty('--kt', hex(readable(fg, sel, lum(sel) > .18 ? [0, 0, 0] : [1, 1, 1], 4.6))); s.setProperty('--line', hex(mix(bg, fg, .3)));
    s.setProperty('--edge', t.border.length > 1 ? t.border.join(',') : t.accent + ',' + t.accent);
    root.classList.toggle('light', light); document.querySelector('meta[name=theme-color]').content = t.pal[0];
  }

  /* ---- the kolam: one WebGL picture, copied into the tiles ---- */
  var HEAD = '#version 300 es\nprecision highp float;\nprecision highp int;\nprecision highp sampler2D;\n#define VAANAM_THEME\n' +
    'uniform float u_time; uniform vec2 u_res; uniform float u_energy; uniform float u_spin; uniform uvec4 u_own[6]; uniform vec4 u_ownk; uniform vec3 u_c1; uniform vec3 u_c2; uniform vec3 u_c3; uniform vec3 u_bg;\n' +
    'uniform vec2 u_cursor; uniform float u_seed; uniform float u_side; uniform vec3 u_ground; uniform float u_paper; uniform vec3 u_read;\nout vec4 fragColor;\n';
  /* Dark theme: light over the ground. Light theme: the same amount is taken away from the paper, so it is ink. */
  var LAY = '\nvec3 lay(vec3 l) { l = clamp(l, 0.0, 1.0); return mix(1.0 - (1.0 - u_ground) * (1.0 - l), u_ground * (1.0 - l), u_paper); }\n';
  /* The tile: the scene of the app; it steps back where text is. */
  var TILE = LAY + 'void main() { scene_main(); float x = gl_FragCoord.x / u_res.x; fragColor = vec4(lay(fragColor.rgb * (1.0 - u_read.z * (1.0 - smoothstep(u_read.x, u_read.y, x)))), 1.0); }';
  /* Behind the page: the same three parts with the free camera of the front page (wheel.frag), on the ground of the theme. */
  var FREE = LAY + 'void main() {\n' +
    '  float asp = u_res.x / u_res.y, px = 1.0 / u_res.y, R = max(u_at.z, 0.001); vec2 s = gl_FragCoord.xy * px, p = s - vec2(asp * 0.5, 0.5), q = (p - u_at.xy) / R; vec3 col = vec3(0.0);\n' +
    '  vec2 far = (p - u_at.xy * 0.55) * rot(u_turn.w) / 1.05; g_own = false; vec4 fs = loops6(far, 3.0);\n' +
    '  col += mix(u_c2, tint(floor(u_clock.x / SPAN) + 1.0), 0.45) * (1.0 - smoothstep(0.0, 0.034, fs.x)) * (1.0 - smoothstep(0.0, 0.5, fs.w)) * 0.10 * u_show.w;\n' +
    '  col += tint(floor(u_clock.x / SPAN)) * exp(-dot(q, q) * 1.5) * 0.050 * u_at.w + big(q, u_clock.xyz, u_dive.w, u_at.w, px / R, u_time);\n' +
    '  for (int i = 0; i < 16; i++) { float f = float(i); vec2 r = h22(vec2(f, 3.0)); float z = 0.4 + 0.6 * h11(f + 8.0);\n' +
    '    vec2 c = vec2(fract(r.x + u_time * 0.006 * z + 0.02 * sin(u_time * 0.12 + f)) * asp, fract(r.y + u_time * 0.009 * z));\n' +
    '    col += mix(u_ink, tint(floor(f * 0.5)), 0.6) * exp(-pow(length(s - c) / (0.0016 + 0.0026 * z), 2.0)) * 0.24 * z * u_at.w; }\n' +
    '  float top = max(col.r, max(col.g, col.b)), soft = min(top, 0.72) + 0.28 * (1.0 - exp(-max(top - 0.72, 0.0) / 0.28));\n' +
    '  col = mix(col * (soft / max(top, 1e-4)), min(col, vec3(1.0)), smoothstep(1.1, 2.0, top)); fragColor = vec4(lay(col) + (h21(gl_FragCoord.xy) - 0.5) / 255.0, 1.0); }';
  var VERT = '#version 300 es\nvoid main(){vec2 p=vec2(float((gl_VertexID<<1)&2),float(gl_VertexID&2));gl_Position=vec4(p*2.0-1.0,0.0,1.0);}';

  function painter(canvas) {
    var gl = null, par, lost = false, P = {}, vao;
    try { gl = canvas.getContext('webgl2', { alpha: false, antialias: false, depth: false, stencil: false, powerPreference: 'low-power' }); } catch (e) { gl = null; }
    if (!gl) return null;
    var now = null, goal = null, text = Promise.all(['kolam', 'wheel'].map(function (n) { return fetch('skies/' + n + '.frag').then(function (r) { if (!r.ok) throw new Error(n + ' ' + r.status); return r.text(); }); }));
    function link(frag) {
      var p = gl.createProgram();
      [[gl.VERTEX_SHADER, VERT], [gl.FRAGMENT_SHADER, frag]].forEach(function (s) { var o = gl.createShader(s[0]); gl.shaderSource(o, s[1]); gl.compileShader(o); gl.attachShader(p, o); gl.deleteShader(o); });
      gl.linkProgram(p); return p;
    }
    function ready(p) {
      return new Promise(function (ok, no) {
        (function look() {
          if (lost) return no(new Error('context lost'));
          if (par && !gl.getProgramParameter(p, par.COMPLETION_STATUS_KHR)) return setTimeout(look, 16);
          if (gl.getProgramParameter(p, gl.LINK_STATUS)) ok(p); else no(new Error(gl.getProgramInfoLog(p) || 'link'));
        })();
      });
    }
    function build() {
      par = gl.getExtension('KHR_parallel_shader_compile'); vao = gl.createVertexArray(); gl.bindVertexArray(vao); P = {};
      return text.then(function (s) {
        var parts = { tile: HEAD + '#define main scene_main\n' + s[0] + '\n#undef main\n' + TILE, free: HEAD + s[0].split('void main()')[0] + s[1].split('void main()')[0] + FREE };
        return Object.keys(parts).reduce(function (before, n) {      // the tile first: it is on the first screen
          return before.then(function () { return ready(link(parts[n])); }).then(function (p) {
            var u = {}; ['time', 'res', 'energy', 'spin', 'own[0]', 'ownk', 'c1', 'c2', 'c3', 'bg', 'seed', 'side', 'ground', 'paper', 'read', 'powder[0]', 'ink', 'at', 'rot', 'turn', 'show', 'clock', 'dive'].forEach(function (k) { u[k] = gl.getUniformLocation(p, 'u_' + k); });
            P[n] = { p: p, u: u }; poke();
          });
        }, Promise.resolve());
      });
    }
    /* A theme as numbers for the shader: ground 0-2, ink 3-5, accent 6-8, six powders 9-26, paper 27 */
    function numbers(t) {
      var p = t.pal.map(rgb), g = p[0], c = function (v) { return t.light ? v.map(function (x, i) { return Math.min(1, Math.max(0, 1 - x / Math.max(g[i], .01))); }) : v; };
      return [].concat(g, c(p[7]), c(rgb(t.accent)), c(p[3]), c(p[1]), c(p[5]), c(p[6]), c(p[2]), c(p[4]), t.light ? 1 : 0);
    }
    function use(n, w, h, time) {
      var q = P[n], u = q.u; gl.viewport(0, 0, w, h); gl.useProgram(q.p);
      gl.uniform1f(u.time, time); gl.uniform2f(u.res, w, h); gl.uniform1f(u.energy, .15); gl.uniform1f(u.side, 0); gl.uniform4f(u.ownk, 0, 0, 0, 1);
      gl.uniform3fv(u.ground, now.slice(0, 3)); gl.uniform3fv(u.ink, now.slice(3, 6)); gl.uniform3fv(u.c2, now.slice(6, 9)); gl.uniform3fv(u['powder[0]'], now.slice(9, 27)); gl.uniform1f(u.paper, now[27]);
      return u;
    }
    canvas.addEventListener('webglcontextlost', function (e) { e.preventDefault(); lost = true; });
    canvas.addEventListener('webglcontextrestored', function () { lost = false; build(); });
    return {
      build: build,
      get ok() { return !lost && !!P.tile; },
      theme: function (t, ease) { goal = numbers(t); if (!now || !ease) now = goal.slice(); },
      step: function (dt) { var k = 1 - Math.exp(-dt * 16), d = 0; for (var i = 0; i < now.length; i++) { var x = goal[i] - now[i]; d = Math.max(d, Math.abs(x)); now[i] += x * k; } if (d < .002) now = goal.slice(); },
      size: function (w, h) { if (canvas.width !== w || canvas.height !== h) { canvas.width = w; canvas.height = h; } },
      tile: function (c, w, h, time, seed, spin, read) {
        var u = use('tile', w, h, time); gl.uniform1f(u.seed, seed); gl.uniform1f(u.spin, spin); gl.uniform3fv(u.read, read); gl.drawArrays(gl.TRIANGLES, 0, 3);
        if (c.width !== w || c.height !== h) { c.width = w; c.height = h; }
        c.getContext('2d', { alpha: false }).drawImage(canvas, 0, canvas.height - h, w, h, 0, 0, w, h);
      },
      free: function (s, time) {
        if (s.at[3] < .004 || !P.free) { gl.viewport(0, 0, canvas.width, canvas.height); gl.clearColor(now[0], now[1], now[2], 1); gl.clear(gl.COLOR_BUFFER_BIT); return; }
        var u = use('free', canvas.width, canvas.height, time);
        gl.uniform4fv(u.at, s.at); gl.uniformMatrix3fv(u.rot, false, s.rot); gl.uniform4fv(u.turn, s.turn); gl.uniform4fv(u.show, s.show); gl.uniform4fv(u.clock, s.clock); gl.uniform4fv(u.dive, s.dive);
        gl.drawArrays(gl.TRIANGLES, 0, 3);
      }
    };
  }

  /* ---- where the wheel is ----  x: half widths from the middle, y and r: picture heights, l light, p pitch, w yaw, g distance of the parts */
  var KEYS = {
    desk:      { x: .50, y: .00, r: .30, l: 0, p: -.42, w: -.34, g: 0 },
    follow:    { x: .47, y: .00, r: .42, l: 1, p: -.40, w: -.34, g: 0, m: { x: 0, y: .22, r: .235 } },
    paper:     { x: -.47, y: .00, r: .42, l: 1, p: -.52, w: .40, g: .10, m: { x: 0, y: .22, r: .235 } },
    tiles:     { x: .72, y: .10, r: .62, l: 0, p: -1.0, w: -.2, g: .2 },
    'default': { x: .55, y: .10, r: .36, l: .75, p: -.84, w: -.46, g: .60, m: { x: .1, y: .30, r: .17 } },
    install:   { x: .86, y: -.10, r: .80, l: .32, p: -.7, w: -.5, g: .2, m: { r: .5 } },
    honest:    { x: .46, y: .00, r: .40, l: 1, p: 0, w: 0, g: 0, m: { x: 0, y: .22, r: .235 } }
  }, NAMES = ['x', 'y', 'r', 'l', 'p', 'w', 'g'];
  /* time 142.2: the wheel in the tile has just been finished and stays for a while */
  var S = {}, marks = [], turn = [0, 0, 0, 0], boost = 0, spin = 0, time = 142.2, clock = [17 * 163 + 6, 29 * 3 + 8, 37 * 2 + 9];
  NAMES.forEach(function (n) { S[n] = KEYS.desk[n]; });
  function measure() {
    var tall = innerWidth / innerHeight < 1;
    marks = Object.keys(KEYS).map(function (id) {
      var r = $(id).getBoundingClientRect(), k = KEYS[id], q = {};
      NAMES.forEach(function (n) { q[n] = tall && k.m && k.m[n] !== undefined ? k.m[n] : k[n]; }); if (!tall && innerWidth / innerHeight < 1.5) q.r *= innerWidth / innerHeight / 1.5;
      return { y: r.top + scrollY + r.height / 2, k: q };
    });
  }
  function target() {
    var c = scrollY + innerHeight / 2, i = 0; while (i < marks.length - 2 && c > marks[i + 1].y) i++;
    var a = marks[i], b = marks[i + 1], u = Math.max(0, Math.min(1, ((c - a.y) / (b.y - a.y) - .2) / .6)), q = {}; u = u * u * (3 - 2 * u);
    NAMES.forEach(function (n) { q[n] = a.k[n] + (b.k[n] - a.k[n]) * u; }); return q;
  }
  function pose() {
    var asp = innerWidth / innerHeight, a = Math.cos(S.p), b = Math.sin(S.p), c = Math.cos(S.w), d = Math.sin(S.w);
    return { at: [S.x * asp / 2, S.y, S.r, S.l], rot: [c, 0, -d, b * d, a, b * c, a * d, -b, a * c], turn: turn, show: [1, 1, 1, S.l], clock: [clock[0], clock[1], clock[2], 0], dive: [0, 0, 0, S.g] };
  }

  /* ---- drawing ---- */
  var paint = painter($('sky')), tiles = [].map.call(document.querySelectorAll('.tile>canvas'), function (c, i) {
    return { c: c, seen: false, seed: i ? +c.dataset.seed * 3.1 : 0, read: c.dataset.read.split(' ').map(Number) };
  });
  var raf = 0, last = 0, k = 1, coarse = matchMedia('(pointer: coarse)').matches, full = Math.min(devicePixelRatio || 1, coarse ? 1.6 : 2), slow = 0, frames = 0;
  k = full = Math.min(full, Math.sqrt((coarse ? 7e5 : 2.1e6) / (innerWidth * innerHeight)));
  var least = Math.min(full, coarse ? .8 : .5), pace = 14, good = 0, fails = 0;
  /* Too slow: first 30 pictures a second, then fewer pixels. Fast for a while: back again, but not for ever. */
  function judge(mean) {
    if (mean > (pace < 20 ? 23 : 42)) { good = 0; fails++; if (pace < 20) pace = 30; else if (k > least) k = Math.max(least, k * .84); }
    else if (++good > 12 && fails < 6) { good = 0; if (k < full) k = Math.min(full, k / .84); else if (pace > 20 && mean < 34.5) pace = 14; }
  }
  function draw() {
    if (!paint || !paint.ok) return;
    paint.size(Math.max(2, Math.round(innerWidth * k)), Math.max(2, Math.round(($('sky').clientHeight || innerHeight) * k)));
    tiles.forEach(function (t) {
      if (!t.seen) return; var w = t.c.clientWidth, h = t.c.clientHeight; if (w < 8 || h < 8) return;
      var z = Math.min(k * 1.25, $('sky').width / w, $('sky').height / h); paint.tile(t.c, Math.floor(w * z), Math.floor(h * z), time, t.seed, spin, t.read);
    });
    paint.free(pose(), time); root.classList.add('up');
  }
  function move(dt) {
    var q = target(), e = 1 - Math.exp(-dt * 4.2); NAMES.forEach(function (n) { S[n] += (q[n] - S[n]) * e; });
    if (S.l < .004 && q.l === 0) S.l = 0;
    boost *= Math.exp(-dt * 1.7); time += dt; spin += dt * boost * .9;
    turn[0] -= dt * (.105 + boost); turn[1] += dt * (.085 + boost * .8); turn[2] -= dt * (.060 + boost * .55); turn[3] += dt * .018;
    clock[0] += dt; clock[1] += dt * 1.03; clock[2] += dt * .97; paint.step(dt);
  }
  function loop(ts) {
    raf = 0; if (paused || document.hidden) return; raf = requestAnimationFrame(loop);
    if (!paint.ok || ts - last < pace) return;
    var gap = ts - last, dt = Math.min(gap / 1000, .1); last = ts;
    if (gap < 400) { slow += gap; if (++frames === 24) { judge(slow / 24); slow = frames = 0; } }
    move(dt); draw();
  }
  function still() { NAMES.forEach(function (n) { S[n] = target()[n]; }); paint.step(9); draw(); }
  function poke() { if (!paint) return; if (paused) still(); else if (!raf) { last = performance.now(); raf = requestAnimationFrame(loop); } }
  if (paint) {
    var eye = new IntersectionObserver(function (es) { es.forEach(function (e) { tiles.find(function (t) { return t.c === e.target; }).seen = e.isIntersecting; }); if (paused) poke(); });
    tiles.forEach(function (t) { eye.observe(t.c); });
    addEventListener('resize', function () { measure(); if (paused) poke(); });
    addEventListener('load', measure); new ResizeObserver(measure).observe(document.body);
    addEventListener('scroll', function () { if (paused) poke(); }, { passive: true });
    document.addEventListener('visibilitychange', function () { if (!document.hidden) poke(); });
    /* drag the wheel and it spins */
    var drag = null;
    addEventListener('pointerdown', function (e) { if (e.pointerType !== 'touch' && !e.button && S.l > .5 && !e.target.closest('a,button,pre,p,h2,dl,.tile,.strip')) { drag = e.clientX; e.preventDefault(); } });
    addEventListener('pointermove', function (e) { if (drag !== null) { boost = Math.max(-7, Math.min(7, boost + (e.clientX - drag) * .02)); drag = e.clientX; } });
    addEventListener('pointerup', function () { drag = null; });
  }

  /* ---- the theme of the page ---- */
  var chips = T.map(function (t, i) {
    var b = document.createElement('button'), s = document.createElement('i'), p = t.pal; b.type = 'button'; b.className = 'chip'; b.append(t.label, s);
    b.style.setProperty('--b', p[0]); b.style.setProperty('--f', hex(readable(rgb(p[7]), rgb(p[0]), t.light ? [0, 0, 0] : [1, 1, 1], 4.6)));
    b.style.setProperty('--g', [p[1], p[3], p[2], p[6], p[4], p[5]].map(function (c, n) { return c + ' ' + n * 16.667 + '% ' + (n + 1) * 16.667 + '%'; }).join(','));
    b.onclick = function () { wear(i); }; $('chips').append(b); return b;
  });
  for (var n = 0; n < 16; n++) { var cell = document.createElement('i'); cell.style.background = 'var(--k' + n + ')'; $('strip').append(cell); }
  var typing = 0, dark = 0;
  function type(text) {
    clearInterval(typing); var full = 'omarchy theme set "' + text + '"', i = 19;
    if (paused) { $('cmd').textContent = full; return; }
    typing = setInterval(function () { $('cmd').textContent = full.slice(0, ++i); if (i >= full.length) clearInterval(typing); }, 24);
  }
  function wear(i, first) {
    at = (i + T.length) % T.length; var t = T[at], focus = $('chips').contains(document.activeElement); dress(t); if (!t.light) dark = at;
    chips.forEach(function (b, n) { b.setAttribute('aria-pressed', String(n === at)); b.tabIndex = n === at ? 0 : -1; }); if (focus) chips[at].focus({ preventScroll: true });
    $('now').textContent = t.label; $('strip').setAttribute('aria-label', 'The sixteen terminal colours of ' + t.label);
    $('flip').textContent = t.light ? 'Back to the night' : 'Show me paper'; type(t.label);
    if (paint) { paint.theme(t, !first && !paused); boost = Math.min(4, boost + (first ? 0 : 1.6)); poke(); }
  }
  $('prev').onclick = function () { wear(at - 1); }; $('next').onclick = function () { wear(at + 1); };
  $('flip').onclick = function () { wear(T[at].light ? dark : T.findIndex(function (t) { return t.name === 'rose-pine'; })); };
  addEventListener('keydown', function (e) {
    if (e.ctrlKey || e.altKey || e.metaKey || e.shiftKey || e.target.closest('pre,input,textarea')) return;
    var inside = $('chips').contains(e.target), row = inside ? getComputedStyle($('chips')).gridTemplateColumns.split(' ').length : 0;
    var d = e.key === 'ArrowRight' ? 1 : e.key === 'ArrowLeft' ? -1 : row && e.key === 'ArrowDown' ? row : row && e.key === 'ArrowUp' ? -row : 0;
    if (!d) return; e.preventDefault(); if (Math.abs(d) > 1 && (at + d < 0 || at + d >= T.length)) return; wear(at + d);
  });
  if (coarse) $('hint').textContent = T.length + ' themes';
  /* the pointer gives a tile the focus, as in Hyprland */
  document.querySelectorAll('.desk,.dwindle').forEach(function (g) {
    g.addEventListener('pointerover', function (e) { var t = e.target.closest('.tile'); if (!t || e.pointerType === 'touch') return; [].forEach.call(g.children, function (x) { x.classList.toggle('on', x === t); }); });
  });
  new IntersectionObserver(function (es) { root.classList.toggle('past', !es[0].isIntersecting); }).observe($('pick'));

  /* ---- pause ---- */
  function rest(p) {
    paused = p; root.classList.toggle('rest', p); poke();
    stops.forEach(function (b) { b.setAttribute('aria-label', p ? 'Play motion' : 'Pause motion'); b.querySelector('path').setAttribute('d', p ? 'M6 3.5v17l14-8.5z' : 'M6 4h4v16H6zM14 4h4v16h-4z'); });
  }
  var stops = document.querySelectorAll('.pause'); stops.forEach(function (b) { b.onclick = function () { rest(!paused); }; b.hidden = !paint; });
  document.querySelectorAll('.copy').forEach(function (b) {
    b.onclick = function () { navigator.clipboard.writeText(b.parentElement.querySelector('code').textContent).then(function () { b.textContent = 'Copied'; setTimeout(function () { b.textContent = 'Copy'; }, 1400); }).catch(function () {}); };
  });

  measure(); var asked = T.findIndex(function (t) { return '#' + t.name === location.hash; }); wear(Math.max(0, asked), true);
  if (paint) paint.build().catch(function (e) { console.warn('kolam:', e.message); });
  if (calm) rest(true);
})();
