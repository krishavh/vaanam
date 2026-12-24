(function () {
  'use strict';
  var $ = function (id) { return document.getElementById(id); }, root = document.documentElement, main = $('main');
  var calm = matchMedia('(prefers-reduced-motion: reduce)').matches;
  var paused = calm, pinned = false, wanted = 'wheel', accent = '#ffb95c', wheel = null, dust = null;
  function setAccent(c) { accent = c; root.style.setProperty('--accent', c); }

  /* ---- sky and wheel ---- */
  var chips = [];
  var sky = window.VaanamSky ? VaanamSky.create($('sky'), {
    snap: $('snap'),
    iris: function () { if (!wheel || sky.current !== 'wheel') return [.5, .5]; var m = wheel.middle(); return [m[0] / innerWidth, m[1] / innerHeight]; },
    onframe: function (dt, t) { if (wheel) wheel.frame(dt, t); },
    onchange: function (name, info) {
      if (name !== 'wheel') setAccent(info.accent); else if (wheel) setAccent(wheel.colour || accent);
      if (dust) dust.clear();
      chips.forEach(function (c) { c.setAttribute('aria-pressed', String(c.dataset.name === name)); });
    },
    onfire: function (phase) {
      if (phase !== 'burst' || calm || paused) return;
      main.classList.remove('tremble'); void main.offsetWidth; main.classList.add('tremble');
    }
  }) : null;
  main.addEventListener('animationend', function (e) { if (e.animationName === 'tremble') main.classList.remove('tremble'); });
  if (!sky) root.classList.add('nogl');
  if (sky) {
    root.classList.add('gl'); $('skies').hidden = false; if (calm) $('hint').textContent = 'Click the wheel for a new one.';
    wheel = VaanamWheel.create(sky, {
      calm: calm, first: 163, still: function () { return paused; },
      ondesign: function (c) { wheel && (wheel.colour = c); if (sky.current === 'wheel') setAccent(c); },
      onspin: function () { $('hint').style.opacity = 0; }
    });
    wheel.active = function () { return sky.current === 'wheel' && !paused && !calm && wheel.state.l > .5; };
    if (matchMedia('(pointer: fine)').matches && !calm) dust = VaanamWheel.powder($('dust'), wheel, function () { return accent; });
    sky.list.forEach(function (s) {
      var b = document.createElement('button'); b.type = 'button'; b.className = 'chip'; b.textContent = s.label;
      b.dataset.name = s.name; b.style.setProperty('--c', s.accent); b.setAttribute('aria-pressed', 'false');
      b.onclick = function () { pinned = true; $('follow').hidden = false; sky.show(s.name).then(function () { if (s.name === 'ursid' && !calm) setTimeout(function () { sky.fire(1); }, 1600); }); };
      $('chips').append(b); chips.push(b);
    });
    $('follow').onclick = function () { pinned = false; this.hidden = true; sky.show(wanted); chips[0].focus({ preventScroll: true }); };
    sky.show('wheel').then(function () { sky.preload('margazhi'); });
    if (matchMedia('(pointer: fine)').matches) {
      var pt = 0;
      addEventListener('pointermove', function (e) {
        if (!pt) pt = requestAnimationFrame(function () { pt = 0; sky.pointer(e.clientX / innerWidth, e.clientY / innerHeight); });
      }, { passive: true });
    }
  }
  var settle = 0;
  function want(name) { wanted = name; clearTimeout(settle); settle = setTimeout(function () { if (sky && !pinned) sky.show(wanted); }, 180); }
  var middle = new IntersectionObserver(function (es) {
    es.forEach(function (e) {
      if (!e.isIntersecting) return;
      root.style.setProperty('--dim', e.target.dataset.dim); if (e.target.id === 'draw' || e.target.id === 'films') warm();
      if (e.target.id === 'places' && sky) walk(); else want(e.target.dataset.sky);
    });
  }, { rootMargin: '-48% 0px -48% 0px' });
  document.querySelectorAll('section[data-sky]').forEach(function (s) { middle.observe(s); });
  new IntersectionObserver(function (es) { $('top').classList.toggle('on', !es[0].isIntersecting); }).observe($('edge'));

  /* Get the nine places ready, one after the other, while the wheel is in the background. */
  var warmed = false;
  function warm() {
    if (warmed || !sky) return; warmed = true;
    places.map(function (e) { return e.dataset.sky; }).concat('singularity').reduce(function (p, n) { return p.then(function () { return sky.preload(n); }).then(function () { return new Promise(function (r) { setTimeout(r, 700); }); }); }, Promise.resolve());
  }

  /* ---- one day, nine places ---- */
  var places = [].slice.call($('day').children), stop = -1;
  places.forEach(function (p, i) {
    var b = document.createElement('button'); b.type = 'button'; b.textContent = p.querySelector('h3').textContent;
    b.onclick = function () { var r = $('places').getBoundingClientRect(); scrollTo({ top: scrollY + r.top + (r.height - innerHeight) * (i + .5) / places.length, behavior: calm ? 'auto' : 'smooth' }); };
    $('sun').append(b);
  });
  function walk() {
    var r = $('places').getBoundingClientRect(), u = -r.top / Math.max(1, r.height - innerHeight), i = Math.max(0, Math.min(places.length - 1, Math.floor(u * places.length)));
    if (r.top > innerHeight * .5 || r.bottom < innerHeight * .5) return;
    if (i !== stop) {
      stop = i; places.forEach(function (p, k) { p.classList.toggle('on', k === i); $('sun').children[k].setAttribute('aria-current', String(k === i)); });
      [i + 1, i + 2].forEach(function (k) { if (places[k]) sky.preload(places[k].dataset.sky); });
    }
    want(places[i].dataset.sky);
  }
  if (sky) { var wk = 0; addEventListener('scroll', function () { if (!wk) wk = requestAnimationFrame(function () { wk = 0; walk(); }); }, { passive: true }); places[0].classList.add('on'); }

  /* ---- draw one yourself ---- */
  var studio = VaanamDraw.studio({
    svg: $('board'), calm: calm, today: VaanamDays[Math.max(0, Math.round((new Date().setHours(12, 0, 0, 0) - new Date(2026, 11, 20, 12)) / 864e5)) % VaanamDays.length],
    onlines: function (n) { $('count').textContent = n === 1 ? 'One single line, without an end.' : n + ' lines. Each has its own colour.'; }
  });
  var linked = /^#k=(.+)$/.exec(location.hash);
  if (!(linked && studio.code(decodeURIComponent(linked[1])))) studio.today();
  (function () {                               // the sign at the top is a kolam too; the page draws it while you scroll
    var k = VaanamDraw.fromCode('d2:' + '0000'), m = $('mark'); k.single(); m.setAttribute('d', k.path(k.lines()[0])); var l = m.getTotalLength(); m.style.strokeDasharray = l; m.style.setProperty('--pl', l);
  })();
  /* the days around today */
  (function () {
    var today = Math.max(0, Math.round((new Date().setHours(12, 0, 0, 0) - new Date(2026, 11, 20, 12)) / 864e5)), T = ['#ffb95c', '#ff7d5e', '#ff7fab', '#58d9d2', '#a2e274', '#a996ff'], n = innerWidth < 700 ? 13 : 24;
    var rows = [document.createElement('div'), document.createElement('div')];
    rows.forEach(function (r, w) {
      r.className = 'row';
      for (var i = 0; i < n; i++) {
        var d = today + (w ? n + i : i), code = VaanamDays[d]; if (!code) continue;
        var k = VaanamDraw.fromCode(code), R = k.r + .7, b = document.createElement('button'), c = T[d % 6], date = new Date(2026, 11, 20 + d, 12);
        b.type = 'button'; b.className = 'day1' + (d === today ? ' now' : ''); b.tabIndex = -1; b.dataset.code = code; b.style.setProperty('--c', c);
        b.innerHTML = '<svg viewBox="' + [-R, -R, 2 * R, 2 * R].join(' ') + '" stroke="' + c + '"><path transform="scale(1 -1)" d="' + k.path(k.lines()[0]) + '"/></svg>';
        b.append(d === today ? 'today' : date.toLocaleDateString('en-GB', { day: 'numeric', month: 'short' })); r.append(b); b.firstChild.style.animationDelay = -i * 3.7 + 's';
      }
      $('ribbon').append(r);
    });
    $('ribbon').onclick = function (e) { var b = e.target.closest('.day1'); if (!b) return; shapes(null); studio.code(b.dataset.code); $('draw').scrollIntoView({ behavior: calm ? 'auto' : 'smooth', block: 'center' }); };
    $('days').hidden = false;
  })();
  function shapes(b) { [].forEach.call($('shape').children, function (x) { x.setAttribute('aria-pressed', String(x === b)); }); }
  [].forEach.call($('shape').children, function (b) { b.onclick = function () { shapes(b); studio.shape(b.dataset.k, +b.dataset.r); }; });
  shapes(null);
  $('d-one').onclick = function () { studio.single(); if (wheel) wheel.spin(1.5); };
  $('d-any').onclick = function () { studio.surprise(); if (wheel) wheel.spin(-1.5); };
  $('d-day').onclick = function () { shapes(null); studio.today(); };
  $('d-mirror').onclick = function () { var on = this.getAttribute('aria-pressed') !== 'true'; this.setAttribute('aria-pressed', String(on)); this.textContent = 'Mirror: ' + (on ? 'on' : 'off'); studio.mirror(on); };
  /* Your kolam becomes the heart of the wheel, and the page steps back to look at it. */
  var aloneTimer = 0;
  function alone(on) {
    clearTimeout(aloneTimer); if (!wheel) return;
    root.classList.toggle('alone', on); wheel.show(on); main.inert = on; if (on) { $('back').focus({ preventScroll: true }); aloneTimer = setTimeout(function () { alone(false); }, 16000); } else $('d-wheel').focus({ preventScroll: true });
  }
  $('d-wheel').onclick = function () {
    if (!sky) return; pinned = false; $('follow').hidden = true; if (paused && !calm) setPaused(false);
    sky.own(studio.kolam.bits(), 1); alone(true); if (sky.current !== 'wheel') sky.show('wheel');
  };
  $('d-wheel').hidden = !sky; $('back').onclick = function () { alone(false); };
  addEventListener('keydown', function (e) { if (e.key === 'Escape' && root.classList.contains('alone')) alone(false); });
  addEventListener('wheel', function () { if (root.classList.contains('alone')) alone(false); }, { passive: true });
  addEventListener('touchmove', function () { if (root.classList.contains('alone')) alone(false); }, { passive: true });
  $('d-link').onclick = function () {
    var b = this, u = location.origin + location.pathname + '#k=' + studio.kolam.code();
    history.replaceState(null, '', u); navigator.clipboard.writeText(u).then(function () { b.textContent = 'Copied'; setTimeout(function () { b.textContent = 'Copy link'; }, 1400); }).catch(function () {});
  };
  $('d-code').onclick = function () {
    var b = this; navigator.clipboard.writeText(studio.kolam.code()).then(function () { b.textContent = 'Copied'; setTimeout(function () { b.textContent = 'Copy code'; }, 1400); }).catch(function () {});
  };
  if (linked && VaanamDraw.valid(decodeURIComponent(linked[1])) && sky && !calm) { sky.own(studio.kolam.bits(), 1); }
  $('d-save').onclick = function () {
    var a = document.createElement('a'); a.href = URL.createObjectURL(new Blob([studio.svg()], { type: 'image/svg+xml' })); a.download = 'my-kolam.svg'; a.click();
    setTimeout(function () { URL.revokeObjectURL(a.href); }, 4000);
  };

  /* ---- films ---- */
  var F = [
    ['kolam', 'Kolam, the default sky', 'Open the window and it starts to draw. The wheel turns behind your text, the wind takes it, and a new one begins.', '', '0:22'],
    ['meteor', 'Meteor over the garden', 'The Ursid sky. Every few minutes a fireball bursts, lights up the palms, and the window trembles for a moment.', '', '0:18'],
    ['fixit', 'Fix-it', 'A command fails. The repaired one stands there in grey. Tab takes it, and nothing runs before you press Enter.', 'Tab', '0:16'],
    ['english', 'Say it in plain English', 'Write what you want. Vaanam puts the command on the line, and you decide.', 'Ctrl+Enter', '0:20'],
    ['starmap', 'Star map', 'Every command of your day is a star, every folder a constellation. Pick one and it is back on your prompt.', 'Ctrl+Shift+L', '0:17'],
    ['onebar', 'One bar for everything', 'Actions, past commands, hosts, folders and skies in one field. It calculates too.', 'Ctrl+Shift+P', '0:16'],
    ['skies', 'Twenty-one skies', 'One key walks through all of them.', 'Ctrl+Shift+Y', '0:39']
  ];
  var EXT = $('film').canPlayType('video/mp4; codecs="avc1.640020"') ? '.mp4' : '.webm', blobs = {};
  var film = $('film'), player = $('player'), at = 0, seen = false, held = calm, bars = [], tick = 0;
  F.forEach(function (f, i) {
    var li = document.createElement('li'), b = document.createElement('button'), n = document.createElement('small'), p = document.createElement('em');
    b.type = 'button'; b.append(f[1]); n.textContent = f[4]; b.append(n, p); b.onclick = function () { held = false; choose(i, true); };
    li.append(b); $('reel').append(li); bars.push(p);
  });
  function mark() {
    [].forEach.call($('reel').children, function (li, i) { li.firstChild.setAttribute('aria-current', String(i === at)); if (i !== at) bars[i].style.transform = ''; });
  }
  function choose(i, play) {
    at = (i + F.length) % F.length; var f = F[at];
    function set() {
      film.poster = 'film/' + f[0] + '.webp'; film.src = blobs[f[0]] || 'film/' + f[0] + EXT;
      $('cap-title').textContent = f[1]; $('cap-text').textContent = f[2];
      if (f[3]) { var k = document.createElement('kbd'); k.textContent = f[3]; $('cap-text').append(' ', k); }
      mark(); if (play) start();
    }
    var b = $('reel').children[at], r = $('reel');
    if (r.scrollWidth > r.clientWidth) r.scrollTo({ left: b.offsetLeft - 20, behavior: calm ? 'auto' : 'smooth' });
    set();
    if (!calm && player.animate) player.querySelector('.stage').animate([{ opacity: .25 }, { opacity: 1 }], { duration: 450, easing: 'ease-out' });
  }
  function start() { var p = film.play(); if (p) p.catch(function () {}); }
  function label() {
    var on = !film.paused; player.classList.toggle('playing', on); $('play').textContent = on ? 'Pause' : 'Play'; $('big').tabIndex = on ? -1 : 0;
    cancelAnimationFrame(tick);
    if (on) (function go() { if (film.duration) bars[at].style.transform = 'scaleX(' + film.currentTime / film.duration + ')'; tick = requestAnimationFrame(go); })();
  }
  film.onplay = film.onpause = label;
  /* Some browsers refuse a film when the host cannot send parts of a file: then load it whole. */
  film.addEventListener('error', function () {
    var id = F[at][0]; if (blobs[id]) return;
    fetch('film/' + id + EXT).then(function (r) { if (!r.ok) throw 0; return r.blob(); }).then(function (b) {
      blobs[id] = URL.createObjectURL(b);
      if (F[at][0] === id) { film.src = blobs[id]; if (seen && !held) start(); }
    }).catch(function () {});
  }, true);
  film.onended = function () { choose(at + 1, !held && seen); };
  $('big').onclick = $('play').onclick = function () { if (film.paused) { held = false; start(); } else { held = true; film.pause(); } };
  film.onclick = $('play').onclick;
  $('full').onclick = function () { if (film.requestFullscreen) film.requestFullscreen(); else if (film.webkitEnterFullscreen) film.webkitEnterFullscreen(); held = false; start(); };
  new IntersectionObserver(function (es) {
    seen = es[es.length - 1].isIntersecting;
    if (seen && !held) start(); else if (!seen) film.pause();
  }, { threshold: .4 }).observe(film);
  mark();

  /* ---- a prompt to try ---- */
  var demo = VaanamTry.create({
    out: $('t-out'), input: $('t-in'), ghost: $('t-ghost'), tip: $('t-tip'), calm: calm,
    spin: function () { if (wheel) wheel.spin(8); },
    typed: function () { if (wheel) wheel.spin(.35); },
    kolam: function () { pinned = false; $('follow').hidden = true; if (!sky) return; if (sky.current === 'wheel') wheel.fresh(); else sky.show(wanted); },
    sky: function (n) { if (!sky || !sky.list.some(function (s) { return s.name === n; })) return false; pinned = true; $('follow').hidden = false; sky.show(n); return true; }
  });
  $('t-asks').onclick = function (e) { var b = e.target.closest('button'); if (b) demo.say(b.textContent); };
  new IntersectionObserver(function (es) { demo.view(es[es.length - 1].isIntersecting && !paused); }, { threshold: .5 }).observe($('try'));

  /* the film leans a little to the pointer */
  if (!calm && matchMedia('(pointer: fine)').matches) $('films').addEventListener('pointermove', function (e) {
    var b = player.getBoundingClientRect(), g = player.querySelector('.stage').style;
    g.setProperty('--ry', ((e.clientX - b.left) / b.width - .5) * 7 + 'deg'); g.setProperty('--rx', (.5 - (e.clientY - b.top) / b.height) * 5 + 'deg');
  }, { passive: true });

  /* ---- pause everything ---- */
  var ICON = { stop: 'M6 4h4v16H6zM14 4h4v16h-4z', go: 'M6 3.5v17l14-8.5z' };
  function setPaused(p) {
    paused = p; root.classList.toggle('rest', p); if (sky) sky.setPaused(p); if (p) demo.stop();
    held = p; if (p) film.pause(); else if (seen) start();
    $('pause').setAttribute('aria-label', p ? 'Play motion' : 'Pause motion');
    $('pause').querySelector('path').setAttribute('d', p ? ICON.go : ICON.stop);
  }
  $('pause').onclick = function () { setPaused(!paused); };
  if (calm) setPaused(true);
  /* When the motion rests, the wheel still goes where the page goes. */
  addEventListener('scroll', function () { if (paused && wheel && sky.current === 'wheel') { wheel.jump(); wheel.frame(0); } }, { passive: true });

  /* ---- install ---- */
  var tabs = [$('tab-linux'), $('tab-mac'), $('tab-omarchy')];
  function pick(i, focus) {
    tabs.forEach(function (t, k) { var on = k === i; t.setAttribute('aria-selected', String(on)); t.tabIndex = on ? 0 : -1; $(t.getAttribute('aria-controls')).hidden = !on; });
    if (focus) tabs[i].focus();
  }
  tabs.forEach(function (t, i) {
    t.onclick = function () { pick(i); };
    t.onkeydown = function (e) { if (e.key === 'ArrowRight' || e.key === 'ArrowLeft') { e.preventDefault(); pick((i + (e.key === 'ArrowRight' ? 1 : tabs.length - 1)) % tabs.length, true); } };
  });
  if (/mac/i.test((navigator.userAgentData && navigator.userAgentData.platform) || navigator.platform || '')) pick(1);
  document.querySelectorAll('.copy').forEach(function (b) {
    b.onclick = function () {
      navigator.clipboard.writeText(b.parentElement.querySelector('code').textContent).then(function () {
        b.textContent = 'Copied'; setTimeout(function () { b.textContent = 'Copy'; }, 1400);
      }).catch(function () {});
    };
  });
})();
