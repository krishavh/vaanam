/* The kolam wheel behind the page: the page scrolls, the wheel flies. Drag it and it spins. */
(function () {
  'use strict';
  var SPAN = [17, 29, 37], TINT = ['#ffb95c', '#ff7d5e', '#ff7fab', '#58d9d2', '#a2e274', '#a996ff'];
  // where the wheel is: x (half widths from the middle), y and r (picture heights), l light, p pitch, w yaw, g distance of the parts, h b c heart braid petals, f far kolam
  var KEYS = {
    hero:     { x: .50, y: .00, r: .400, l: 1, p: -.42, w: -.34, g: 0, h: 1, b: 1, c: 1, f: 1, m: { x: 0, y: .20, r: .235 } },
    dots:     { x: .42, y: 0, r: .640, l: 1, p: 0, w: 0, g: 0, h: 1, b: 0, c: 0, f: .5, m: { x: 0, y: .20, r: .34 } },
    weave:    { x: -.78, y: -.26, r: 1.42, l: .95, p: -.30, w: .25, g: 0, h: 1, b: 0, c: 0, f: 0, m: { x: 0, y: .42, r: .75 } },
    three:    { x: .40, y: 0, r: .330, l: 1, p: -.84, w: -.46, g: .60, h: 1, b: 1, c: 1, f: .6, m: { x: 0, y: .20, r: .20 } },
    through:  { x: 0, y: 0, r: .400, l: 1, p: 0, w: 0, g: 0, h: 1, b: 1, c: 1, f: .4, m: { x: 0, y: 0, r: .24 } },
    draw:     { x: 0, y: -.10, r: 1.05, l: .20, p: -.95, w: .2, g: .15, h: 1, b: 1, c: 1, f: .5, m: { r: .7 } },
    films:    { x: .78, y: -.10, r: .95, l: .30, p: -.75, w: -.5, g: .25, h: 1, b: 1, c: 1, f: .5, m: { r: .7 } },
    features: { x: .10, y: -.34, r: .80, l: .55, p: -1.22, w: 0, g: .05, h: 1, b: 1, c: 1, f: .5, m: { r: .5 } },
    install:  { x: .62, y: .05, r: .420, l: .9, p: -.55, w: -.55, g: .1, h: 1, b: 1, c: 1, f: .8, m: { x: 0, y: .3, r: .2 } },
    made:     { x: 0, y: 0, r: .400, l: 1, p: -.25, w: 0, g: 0, h: 0, b: 1, c: 1, f: .8, m: { r: .22 } }
  };
  var NAMES = ['x', 'y', 'r', 'l', 'p', 'w', 'g', 'h', 'b', 'c', 'f'];

  function create(sky, o) {
    var S = {}, V = {}, turn = [0, 0, 0, 0], boost = 0, wind = 0, windTo = 0, dive = 0, diveTo = 0, mouse = [.5, .5], lean = [0, 0];
    var clock = [17 * o.first + .1, 29 * 3 + .1, 37 * 2 + .1], design = -1, marks = [], lastY = scrollY, awake = performance.now(), dragging = null, stage = null, w = { at: [], rot: [], turn: turn, show: [], clock: [], dive: [] };
    NAMES.forEach(function (n) { S[n] = KEYS.hero[n]; V[n] = 0; });
    if (o.calm) clock = [17 * o.first + 9, 29 * 3 + 9, 37 * 2 + 9];

    function asp() { return innerWidth / innerHeight; }
    function key(id) {
      var k = KEYS[id], a = asp(), q = {};
      NAMES.forEach(function (n) { q[n] = a < .95 && k.m[n] !== undefined ? k.m[n] : k[n]; });
      if (a >= .95 && a < 1.55 && q.r < .7) q.r *= a / 1.55;
      return q;
    }
    function measure() {
      marks = Object.keys(KEYS).map(function (id) { var e = document.getElementById(id), r = e && e.getBoundingClientRect(); return e && { id: id, y: r.top + scrollY + r.height / 2, h: r.height, k: key(id) }; }).filter(Boolean);
      marks[0].y = innerHeight / 2;
    }
    function target() {
      var c = scrollY + innerHeight / 2, i = 0;
      while (i < marks.length - 2 && c > marks[i + 1].y) i++;
      var a = marks[i], b = marks[i + 1], u = Math.max(0, Math.min(1, (c - a.y) / (b.y - a.y)));
      // stay a while at each place
      var room = Math.max(a.h, b.h) > innerHeight * 1.7 ? .5 : .18; u = Math.max(0, Math.min(1, (u - room) / (1 - 2 * room))); u = u * u * (3 - 2 * u);
      var q = {}; NAMES.forEach(function (n) { q[n] = a.k[n] + (b.k[n] - a.k[n]) * u; });
      var th = marks.find(function (m) { return m.id === 'through'; }); diveTo = th ? Math.max(0, Math.min(1, (c - th.y + th.h * .10) / (th.h * .5))) : 0;
      var end = marks[marks.length - 1]; windTo = Math.max(0, Math.min(1, (c - end.y + end.h * .02) / (end.h * .36)));
      return q;
    }
    function rot(p, y) {                       // columns of Ry * Rx
      var a = Math.cos(p), b = Math.sin(p), c = Math.cos(y), d = Math.sin(y);
      return [c, 0, -d, b * d, a, b * c, a * d, -b, a * c];
    }
    /* Your kolam alone on the stage: from the middle, large. */
    var STAGE = { x: 0, y: .035, r: .39, l: 1, p: -.34, w: .30, g: 0, h: 1, b: 1, c: 1, f: 1 };
    function show(on) {
      stage = on; if (!on) { if (o.still()) { jump(); frame(0); } return; }
      clock[0] = 17 * (Math.floor(clock[0] / 17) + 1) + .1; clock[1] = 29 * (Math.floor(clock[1] / 29) + 1) + .1; clock[2] = 37 * (Math.floor(clock[2] / 37) + 1) + .1; boost += 1.2;
      if (o.still()) { NAMES.forEach(function (n) { S[n] = STAGE[n]; }); clock = [clock[0] + 9, clock[1] + 9, clock[2] + 9]; frame(0); }
    }
    function jump() { measure(); var q = target(); NAMES.forEach(function (n) { S[n] = q[n]; }); dive = diveTo; wind = windTo; }
    function frame(dt) {
      if (sky.current !== 'wheel' && !o.always) return;
      if (!marks.length) measure();
      var q = target(); if (stage) { NAMES.forEach(function (n) { q[n] = STAGE[n]; }); if (asp() < .95) q.r = .42 * asp(); diveTo = windTo = 0; dive = 0; }
      var k = o.calm ? 1 : 1 - Math.exp(-dt * 5.5);
      NAMES.forEach(function (n) { S[n] += (q[n] - S[n]) * (dt ? k : o.calm ? 1 : 0); });
      wind += (windTo - wind) * k; dive += (diveTo - dive) * k;
      lean[0] += ((mouse[1] - .5) * .50 - lean[0]) * k * .6; lean[1] += ((mouse[0] - .5) * .60 - lean[1]) * k * .6;
      var dy = scrollY - lastY; lastY = scrollY; if (!dragging) boost += Math.max(-1.2, Math.min(1.2, dy * .0016));
      boost *= Math.exp(-dt * (dragging ? 9 : .85)); boost = Math.max(-9, Math.min(9, boost));
      var v = .16 * dt + (dragging ? 0 : boost * dt);
      turn[0] += v; turn[1] -= v * .8; turn[2] += v * .55; turn[3] += dt * .016 + boost * dt * .06;
      for (var i = 0; i < 3; i++) clock[i] += dt;
      var n = Math.floor(clock[0] / 17); if (n !== design) { design = n; o.ondesign(TINT[((n % 6) + 6) % 6]); }
      var e = dive * dive * dive, first = S.r * Math.pow(16, dive), a = asp();
      w.at = [S.x * a / 2, S.y, first, S.l * (1 - Math.max(0, Math.min(1, (dive - .55) / .35)))];
      w.rot = rot(S.p + lean[0] * .9, S.w + lean[1]);
      w.show = [S.h, S.b, S.c, S.f];
      w.clock = [clock[0], clock[1], clock[2], wind];
      w.dive = [Math.max(.0001, S.r * (.02 + .98 * e)), S.l * Math.max(0, Math.min(1, (dive - .25) / .35)), 17 * 3, S.g];
      if (dive > .999) w.at = [S.x * a / 2, S.y, S.r, S.l], w.dive[1] = 0, w.clock[0] += 17 * 3, w.clock[1] += 29, w.clock[2] += 37;
      // 60 pictures a second while it is the main thing and somebody is here, else 30
      sky.rate(S.l > .5 && performance.now() - awake < 45000 ? 14 : 30); sky.wheel(w);
    }
    function middle() { return [innerWidth * (.5 + S.x / 2), innerHeight * (.5 - S.y)]; }
    function inside(x, y) { var m = middle(); return sky.current === 'wheel' && S.l > .5 && Math.hypot(x - m[0], y - m[1]) < Math.min(S.r, .6) * innerHeight * 1.1; }
    /* The wind takes the heart now, and the next design begins. */
    function fresh() {
      if (o.still()) { clock[0] += 17; frame(0); return; }
      var n = Math.floor(clock[0] / 17), t = clock[0] - 17 * n; if (t < 13.6 && t > 1) clock[0] = 17 * n + 13.6;
    }
    function free(e) { return !e.target.closest('a,button,input,video,pre,summary,.glass,.stage,[role=button]'); }

    addEventListener('pointerdown', function (e) {
      if (e.button || e.pointerType === 'touch' || !free(e) || !inside(e.clientX, e.clientY)) return;
      e.preventDefault(); var m = middle(); var far = Math.hypot(e.clientX - m[0], e.clientY - m[1]) / (S.r * innerHeight);
      // the ring under your hand follows your hand, the others answer
      dragging = { s: far < .69 ? 1 : far < .88 ? -1.25 : 1.8, a: Math.atan2(e.clientY - m[1], e.clientX - m[0]), t: e.timeStamp, far: 0, x: e.clientX, y: e.clientY }; document.documentElement.classList.add('grab');
    });
    addEventListener('pointermove', function (e) {
      mouse = [e.clientX / innerWidth, e.clientY / innerHeight];
      if (!dragging) { if (e.pointerType !== 'touch') document.documentElement.classList.toggle('can', free(e) && inside(e.clientX, e.clientY)); return; }
      var m = middle(), a = Math.atan2(e.clientY - m[1], e.clientX - m[0]), d = a - dragging.a; d -= 2 * Math.PI * Math.round(d / 2 / Math.PI);
      dragging.a = a; dragging.far = Math.max(dragging.far, Math.hypot(e.clientX - dragging.x, e.clientY - dragging.y));
      d *= dragging.s; turn[0] += d; turn[1] -= d * .8; turn[2] += d * .55;
      var dt = Math.max(8, e.timeStamp - dragging.t) / 1000; dragging.t = e.timeStamp; boost += (d / dt - boost) * .35;
      o.onspin();
    }, { passive: true });
    function drop() { if (!dragging) return; if (dragging.far < 5) { fresh(); o.onspin(); } dragging = null; document.documentElement.classList.remove('grab'); }
    addEventListener('pointerup', drop); addEventListener('pointercancel', drop); addEventListener('blur', drop);
    ['pointermove', 'scroll', 'keydown'].forEach(function (n) { addEventListener(n, function () { awake = performance.now(); }, { passive: true }); });
    addEventListener('resize', measure); addEventListener('load', measure);
    if (window.ResizeObserver) new ResizeObserver(measure).observe(document.body);

    return { frame: frame, fresh: fresh, show: show, middle: middle, inside: inside, spin: function (v) { boost += v; }, get state() { return S; }, get turn() { return turn; }, get radius() { return S.r * innerHeight; }, get clock() { return clock; }, jump: jump };
  }

  /* The pointer draws too: every move is repeated around the middle of the wheel, and fades like powder. */
  function powder(canvas, wheel, colour) {
    var c = canvas.getContext('2d'), lines = [], specks = [], raf = 0, last = null, idle = 0, W = 0, H = 0;
    function size() { W = canvas.width = innerWidth; H = canvas.height = innerHeight; }
    size(); addEventListener('resize', size);
    function go() {
      raf = 0; c.globalCompositeOperation = 'destination-out'; c.fillStyle = 'rgba(0,0,0,.032)'; c.fillRect(0, 0, W, H); c.globalCompositeOperation = 'lighter';
      var m = wheel.middle(), N = 12; c.lineCap = 'round'; c.strokeStyle = c.fillStyle = colour();
      lines.forEach(function (l) {
        c.lineWidth = l[4];
        for (var f = 0; f < 2; f++) for (var i = 0; i < N; i++) {
          c.setTransform(1, 0, 0, 1, m[0], m[1]); c.rotate(i * 2 * Math.PI / N); if (f) c.scale(1, -1);
          c.globalAlpha = f || i ? .46 : .75; c.beginPath(); c.moveTo(l[0], l[1]); c.lineTo(l[2], l[3]); c.stroke();
          if (Math.random() < .10) specks.push([m[0] + (l[2] * Math.cos(i * Math.PI / 6) - (f ? -1 : 1) * l[3] * Math.sin(i * Math.PI / 6)), m[1] + (l[2] * Math.sin(i * Math.PI / 6) + (f ? -1 : 1) * l[3] * Math.cos(i * Math.PI / 6)), Math.random() * .8 - .2, -Math.random() * .7, 1]);
        }
      });
      lines.length = 0; c.setTransform(1, 0, 0, 1, 0, 0);
      specks = specks.filter(function (p) { p[0] += p[2]; p[1] += p[3]; p[4] -= .018; if (p[4] <= 0) return false; c.globalAlpha = p[4] * .5; c.fillRect(p[0], p[1], 1.6, 1.6); return true; }).slice(-500);
      c.globalAlpha = 1;
      if (++idle < 150) raf = requestAnimationFrame(go); else { c.clearRect(0, 0, W, H); specks = []; }
    }
    addEventListener('pointermove', function (e) {
      if (e.pointerType === 'touch' || !wheel.active()) { last = null; return; }
      var m = wheel.middle(), x = e.clientX - m[0], y = e.clientY - m[1];
      if (e.target.closest && e.target.closest('.glass,.stage')) { last = null; return; }
      if (last) { var d = Math.hypot(x - last[0], y - last[1]); if (d > 2) lines.push([last[0], last[1], x, y, Math.max(.9, 2.6 - d * .03)]); }
      last = [x, y]; idle = 0; if (!raf) raf = requestAnimationFrame(go);
    }, { passive: true });
    return { clear: function () { c.clearRect(0, 0, W, H); } };
  }
  window.VaanamWheel = { create: create, powder: powder };
})();
