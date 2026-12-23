/* Line kolams: dots, and lines that go around them. Between two neighbour dots the line crosses, or it turns
   back. That is the whole rule. The same rule and the same codes as rust/app/src/kolam.rs of the app. */
(function () {
  'use strict';
  var PI = Math.PI;
  var SIDES = { 4: [[1, 0], [0, 1], [-1, 0], [0, -1]], 6: [[1, 0], [0, 1], [-1, 1], [-1, 0], [0, -1], [1, -1]] };

  function Kolam(kind, r) {
    this.kind = kind; this.r = r; var n = this.n = kind === 'h' ? 6 : 4;
    this.rho = n === 6 ? 0.4330127 : 0.3535534;
    this.dots = []; this.at = {}; this.sides = []; this.side = {}; this.shut = [];
    for (var a = -r; a <= r; a++) for (var b = -r; b <= r; b++) {
      if (kind === 'd' ? Math.abs(a) + Math.abs(b) <= r : kind === 'h' ? Math.abs(a + b) <= r : true) { this.at[a + ',' + b] = this.dots.length; this.dots.push([a, b]); }
    }
    for (var i = 0; i < this.dots.length; i++) for (var s = 0; s < n; s++) {
      var j = this.next(i, s);
      if (j === undefined || j < i) continue;
      this.side[i + ':' + s] = this.side[j + ':' + (s + n / 2) % n] = this.sides.length; this.sides.push([i, s]); this.shut.push(false);
    }
  }
  Kolam.prototype = {
    next: function (i, s) { var d = this.dots[i], v = SIDES[this.n][s]; return this.at[(d[0] + v[0]) + ',' + (d[1] + v[1])]; },
    xy: function (i) { var d = this.dots[i]; return this.n === 6 ? [d[0] + d[1] / 2, d[1] * 0.8660254] : [d[0], d[1]]; },
    mid: function (k) { var s = this.sides[k], p = this.xy(s[0]), a = s[1] * 2 * PI / this.n; return [p[0] + Math.cos(a) / 2, p[1] + Math.sin(a) / 2, a]; },
    isShut: function (i, s) { var k = this.side[i + ':' + s]; return k === undefined || this.shut[k]; },
    /* Follow every line. A line = list of [x, y, kind]: L = straight on, A = around the dot. */
    lines: function () {
      var n = this.n, seen = {}, out = []; this.owner = {};
      for (var i = 0; i < this.dots.length; i++) for (var j = 0; j < n; j++) {
        if (seen[i + ':' + j]) continue;
        var pts = [], d = i, c = j, dir = 1;
        do {
          seen[d + ':' + c] = 1;
          var p = this.xy(d), a = (c + 0.5) * 2 * PI / n; pts.push([p[0] + this.rho * Math.cos(a), p[1] + this.rho * Math.sin(a)]);
          var s = dir > 0 ? (c + 1) % n : c;                       // the side that comes next
          if (this.isShut(d, s)) { pts[pts.length - 1].arc = dir; c = (c + dir + n) % n; }
          else {
            var k = this.side[d + ':' + s]; (this.owner[k] = this.owner[k] || []).push(out.length);
            d = this.next(d, s); c = (c + n / 2) % n; dir = -dir;
          }
        } while (!(d === i && c === j));
        out.push(pts);
      }
      return out;
    },
    count: function () { return this.lines().length; },
    path: function (pts) {
      var f = function (v) { return v.toFixed(3); }, s = 'M' + f(pts[0][0]) + ' ' + f(pts[0][1]);
      for (var i = 0; i < pts.length; i++) {
        var a = pts[i], b = pts[(i + 1) % pts.length];
        s += a.arc ? 'A' + f(this.rho) + ' ' + f(this.rho) + ' 0 0 ' + (a.arc > 0 ? 1 : 0) + ' ' + f(b[0]) + ' ' + f(b[1]) : 'L' + f(b[0]) + ' ' + f(b[1]);
      }
      return s + 'Z';
    },
    /* All sides that belong together when the picture turns (and mirrors). */
    family: function (k, mirror) {
      var n = this.n, m = this.mid(k), out = [], self = this;
      for (var t = 0; t < n; t++) for (var f = 0; f < (mirror ? 2 : 1); f++) {
        var a = t * 2 * PI / n, y = f ? -m[1] : m[1], x = m[0] * Math.cos(a) - y * Math.sin(a), z = m[0] * Math.sin(a) + y * Math.cos(a);
        this.sides.forEach(function (_, i) { var q = self.mids[i]; if (Math.abs(q[0] - x) + Math.abs(q[1] - z) < 0.01 && out.indexOf(i) < 0) out.push(i); });
      }
      return out;
    },
    get mids() { if (!this._m) { var s = this; this._m = this.sides.map(function (_, k) { return s.mid(k); }); } return this._m; },
    set: function (ks, v) { var s = this; ks.forEach(function (k) { s.shut[k] = v; }); },
    /* A new figure from a rule: every family of sides is open or shut. */
    random: function (share, mirror) {
      var done = {}, s = this;
      this.sides.forEach(function (_, k) { if (done[k]) return; var fam = s.family(k, mirror), v = Math.random() < share; fam.forEach(function (i) { done[i] = 1; s.shut[i] = v; }); });
      return this;
    },
    single: function () {
      for (var t = 0; t < 400; t++) { this.random(0.12 + 0.10 * Math.random(), false); if (this.count() === 1 && this.shut.some(Boolean)) return this; }
      return this;
    }
  };
  /* The shut sides as numbers for the wheel (see kolam.frag): 3 bits for each dot, 10 dots in a number. */
  Kolam.prototype.bits = function () {
    var out = new Uint32Array(24), n = this.n, s = this;
    this.sides.forEach(function (q, i) {
      if (!s.shut[i]) return;
      var d = q[0], k = q[1]; if (k >= n / 2) { d = s.next(d, k); k -= n / 2; }
      var t = (s.dots[d][1] + 7) * 15 + s.dots[d][0] + 7; out[Math.floor(t / 10)] |= 1 << (t % 10 * 3 + k);
    });
    return { bits: out, k: this.kind === 'h' ? [6, this.r, 0] : this.kind === 's' ? [4, this.r + 1, .5] : [4, this.r, .2] };
  };
  /* The same short text as in the app: d4:20c0... */
  Kolam.prototype.code = function () {
    var h = '', w = 2 * this.r + 1;
    for (var i = 0; i < this.shut.length; i += 4) { var v = 0; for (var j = 0; j < 4; j++) v = v * 2 + (this.shut[i + j] ? 1 : 0); h += v.toString(16); }
    return (this.kind === 's' ? 's' + w + 'x' + w : this.kind + this.r) + ':' + h;
  };
  function fromCode(c) {
    var p = c.split(':'), sq = /^s(\d)x\1$/.exec(p[0]), k = sq ? new Kolam('s', (+sq[1] - 1) / 2) : new Kolam(p[0][0], +p[0].slice(1));
    for (var i = 0; i < k.sides.length; i++) k.shut[i] = !!((parseInt(p[1][i >> 2], 16) >> (3 - (i & 3))) & 1);
    return k;
  }

  var NS = 'http://www.w3.org/2000/svg', TINT = ['#ffb347', '#ff6a4a', '#ff6f9f', '#45d3cb', '#93dc60', '#9c86ff'];
  function el(n, a, to) { var e = document.createElementNS(NS, n); for (var k in a) e.setAttribute(k, a[k]); if (to) to.append(e); return e; }

  function valid(c) { return /^(d[1-5]|s(3x3|5x5|7x7)|h[1-3]):[0-9a-f]{1,40}$/.test(c) && fromCode(c).code().length === c.length; }

  function studio(o) {
    var svg = o.svg, k, mirror = true, calm = o.calm, focus = 0, lines = [];
    // y points up in the app
    var spin = el('g', { 'class': 'spin' }, svg), up = el('g', { transform: 'scale(1 -1)' }, spin), under = el('g', {}, up), over = el('g', {}, up), lights = el('g', {}, up), dots = el('g', {}, up), hits = el('g', { 'class': 'hits' }, up);
    function box() { var R = (k.kind === 's' ? k.r * 1.42 : k.r) + 0.95; svg.setAttribute('viewBox', [-R, -R, 2 * R, 2 * R].map(function (v) { return v.toFixed(2); }).join(' ')); }
    function colour(i) { return lines.length === 1 ? '#ffe9cf' : TINT[i % 6]; }
    function put(write) {
      lines = k.lines(); under.replaceChildren(); over.replaceChildren(); lights.replaceChildren();
      lines.forEach(function (pts, i) {
        var d = k.path(pts), p = el('path', { d: d, fill: 'none', stroke: colour(i), 'stroke-width': 0.105, 'stroke-linejoin': 'round' }, under), len = p.getTotalLength();
        if (write && !calm) p.animate([{ strokeDasharray: len + ' ' + len, strokeDashoffset: len }, { strokeDasharray: len + ' ' + len, strokeDashoffset: 0 }], { duration: Math.min(3800, 700 + len * 45), easing: 'ease-in-out' });
        if (!calm) {
          var g = el('path', { d: d, fill: 'none', stroke: '#fff', 'stroke-width': 0.13, 'stroke-linecap': 'round', 'stroke-dasharray': '0.5 ' + (len - 0.5), 'class': 'walk' }, lights);
          g.style.setProperty('--len', -len); g.style.animationDuration = (len / 5.5) + 's';
        }
      });
      // where two lines cross, one goes over
      k.sides.forEach(function (_, i) {
        if (k.shut[i]) return;
        var m = k.mids[i], own = k.owner[i] || [0, 0], a = m[2] + (k.n === 6 ? PI / 6 : PI / 4) + PI / 2, x = Math.cos(a), y = Math.sin(a), L = 0.155;
        el('path', { d: 'M' + (m[0] - x * L) + ' ' + (m[1] - y * L) + 'L' + (m[0] + x * L) + ' ' + (m[1] + y * L), stroke: '#0b0812', 'stroke-width': 0.215 }, over);
        el('path', { d: 'M' + (m[0] - x * L * 1.1) + ' ' + (m[1] - y * L * 1.1) + 'L' + (m[0] + x * L * 1.1) + ' ' + (m[1] + y * L * 1.1), stroke: colour(own[strand(i, a)]), 'stroke-width': 0.105 }, over);
      });
      if (write && !calm) over.animate([{ opacity: 0 }, { opacity: 0, offset: 0.75 }, { opacity: 1 }], { duration: 2600 });
      o.onlines(lines.length, k);
    }
    /* Which of the two owners of a crossing is the upper line: look where it runs. */
    function strand(i, a) {
      if (!k.owner[i] || k.owner[i][0] === k.owner[i][1]) return 0;
      var m = k.mids[i], x = m[0] + Math.cos(a) * 0.12, y = m[1] + Math.sin(a) * 0.12, best = 0, bd = 9;
      k.owner[i].forEach(function (li, w) {
        var p = lines[li];
        for (var q = 0; q < p.length; q++) { var A = p[q], B = p[(q + 1) % p.length]; if (A.arc) continue; var dx = B[0] - A[0], dy = B[1] - A[1], t = Math.max(0, Math.min(1, ((x - A[0]) * dx + (y - A[1]) * dy) / (dx * dx + dy * dy))), e = Math.hypot(A[0] + dx * t - x, A[1] + dy * t - y); if (e < bd) { bd = e; best = w; } }
      });
      return best;
    }
    function board() {
      dots.replaceChildren(); hits.replaceChildren(); box();
      k.dots.forEach(function (_, i) { var p = k.xy(i); el('circle', { cx: p[0], cy: p[1], r: 0.075, fill: '#ffd9b0' }, dots); });
      k.sides.forEach(function (_, i) {
        var m = k.mids[i], g = el('circle', { cx: m[0], cy: m[1], r: 0.23, tabindex: -1, role: 'button' }, hits);
        name(g, i);
        g.addEventListener('click', function () { focus = i; toggle(i); });
        g.addEventListener('pointerenter', function () { k.family(i, mirror).forEach(function (f) { hits.children[f].classList.add('near'); }); });
        g.addEventListener('pointerleave', function () { [].forEach.call(hits.children, function (c) { c.classList.remove('near'); }); });
      });
      focus = Math.min(focus, k.sides.length - 1); hits.children[focus].setAttribute('tabindex', 0);
    }
    function name(g, i) { g.setAttribute('aria-label', 'Gap ' + (i + 1) + ' of ' + k.sides.length + ', ' + (k.shut[i] ? 'the line turns back' : 'the lines cross')); }
    function names() { [].forEach.call(hits.children, name); }
    function toggle(i) { k.set(k.family(i, mirror), !k.shut[i]); put(false); names(); }
    hits.addEventListener('keydown', function (e) {
      var v = { ArrowRight: [1, 0], ArrowLeft: [-1, 0], ArrowDown: [0, -1], ArrowUp: [0, 1] }[e.key];
      if (e.key === 'Enter' || e.key === ' ') { e.preventDefault(); toggle(focus); return; }
      if (!v) return;
      e.preventDefault(); var m = k.mids[focus], best = -1, bd = 9;
      k.mids.forEach(function (q, i) { var x = q[0] - m[0], y = q[1] - m[1], f = x * v[0] + y * v[1], s = Math.abs(x * v[1]) + Math.abs(y * v[0]); if (f > 0.05 && f + 2 * s < bd) { bd = f + 2 * s; best = i; } });
      if (best >= 0) { hits.children[focus].setAttribute('tabindex', -1); focus = best; hits.children[best].setAttribute('tabindex', 0); hits.children[best].focus(); }
    });
    function load(n) { k = n; board(); put(true); }
    var api = {
      today: function () { load(fromCode(o.today)); },
      code: function (c) { if (!valid(c)) return false; load(fromCode(c)); return true; },
      shape: function (kind, r) { load(new Kolam(kind, r).single()); },
      single: function () { load(new Kolam(k.kind, k.r).single()); },
      surprise: function () { load(new Kolam(k.kind, k.r).random(0.10 + 0.22 * Math.random(), Math.random() < 0.6)); },
      open: function () { load(new Kolam(k.kind, k.r)); },
      mirror: function (v) { mirror = v; },
      get kolam() { return k; },
      svg: function () {
        var s = svg.cloneNode(false), keep = up.cloneNode(false); s.setAttribute('xmlns', NS); s.setAttribute('width', 1200); s.setAttribute('height', 1200); s.removeAttribute('id'); s.removeAttribute('aria-describedby');
        var v = svg.getAttribute('viewBox').split(' '); el('rect', { x: v[0], y: v[1], width: v[2], height: v[3], fill: '#0b0812' }, s);
        [under, over, dots].forEach(function (g) { keep.append(g.cloneNode(true)); }); s.append(keep);
        return new XMLSerializer().serializeToString(s);
      }
    };
    return api;
  }
  window.VaanamDraw = { Kolam: Kolam, fromCode: fromCode, valid: valid, studio: studio };
})();
