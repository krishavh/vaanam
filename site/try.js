/* A small imitation of the prompt, for the page. Nothing runs: every answer below is written here. */
(function () {
  'use strict';
  var KNOWN = ['ls', 'git status', 'git log --oneline', 'cargo build --release', 'cargo test', 'docker compose up -d', 'cat notes.txt', 'help', 'kolam', 'spin', 'sky neithal', 'sky karthigai', 'sky singularity', 'clear'];
  var SAY = [
    [/port\s*8080|using port/i, "ss -ltnp 'sport = :8080'"], [/(big|large)\w*\s+files?/i, 'du -ah . | sort -rh | head -5'],
    [/undo.*commit/i, 'git reset --soft HEAD~1'], [/extract|unpack/i, 'tar -xzf moon.tar.gz'], [/(who|what).*(ip|address)/i, 'hostname -I']
  ];
  var ANSWER = {
    'ls': 'moon.tar.gz  notes.txt  src', 'cat notes.txt': 'Friday: draw the kolam before sunrise.',
    'git status': 'On branch main\nnothing to commit, working tree clean', 'git log --oneline': '6f21c0e Lamp on every dot\na41b7d2 The braid turns the other way\n09c3e5a First kolam',
    'cargo build --release': '   Compiling orbit v0.3.0\n    Finished `release` profile in 4.18s', 'cargo test': 'test result: ok. 42 passed; 0 failed',
    'docker compose up -d': ' ✔ Container orbit-db   Started\n ✔ Container orbit-web  Started', "ss -ltnp 'sport = :8080'": 'LISTEN  0  128  127.0.0.1:8080  users:(("orbit",pid=4121))',
    'du -ah . | sort -rh | head -5': '1.2M  .\n1.1M  ./moon.tar.gz\n 48K  ./src', 'git reset --soft HEAD~1': 'The last commit is open again. Your files did not change.',
    'tar -xzf moon.tar.gz': '', 'hostname -I': '192.0.2.17'
  };
  function near(a, b) {                       // how many letters are wrong (two swapped letters count as one)
    var d = [], i, j;
    for (i = 0; i <= a.length; i++) { d[i] = [i]; for (j = 1; j <= b.length; j++) d[i][j] = i ? 9e9 : j; }
    for (i = 1; i <= a.length; i++) for (j = 1; j <= b.length; j++) {
      d[i][j] = Math.min(d[i - 1][j] + 1, d[i][j - 1] + 1, d[i - 1][j - 1] + (a[i - 1] === b[j - 1] ? 0 : 1));
      if (i > 1 && j > 1 && a[i - 1] === b[j - 2] && a[i - 2] === b[j - 1]) d[i][j] = Math.min(d[i][j], d[i - 2][j - 2] + 1);
    }
    return d[a.length][b.length];
  }
  function create(o) {
    var out = o.out, inp = o.input, ghost = o.ghost, tip = o.tip, repair = '', armed = '', busy = 0, own = false, step = 0, inView = false, run = 0;
    function rest() { var v = inp.value; if (!v) return repair; var k = KNOWN.find(function (c) { return c !== v && c.indexOf(v) === 0; }); return k ? k.slice(v.length) : ''; }
    var before = '';
    function look() {
      if (inp.value !== before) { before = inp.value; if (o.typed) o.typed(); }      // every key turns the wheel a little, like in the app
      var v = inp.value, r = rest(), say = !r && SAY.find(function (s) { return s[0].test(v); });
      ghost.firstChild.textContent = v; ghost.lastChild.textContent = r;
      tip.textContent = armed && armed === v ? 'Stop: this deletes your home folder. Press Enter again if you mean it.' : r ? (v ? 'Tab takes the grey text' : 'Tab takes the repaired command') : say ? 'Ctrl+Enter turns your words into a command' : '';
    }
    function print(cls, text) { if (!text) return; var p = document.createElement('div'); p.className = cls; p.textContent = text; out.append(p); while (out.children.length > 40) out.firstChild.remove(); out.scrollTop = 1e6; }
    function enter() {
      var v = inp.value.trim(); if (!v) return;
      var say = SAY.find(function (s) { return s[0].test(v); });
      if (say && !(v in ANSWER)) { inp.value = say[1]; armed = ''; look(); tip.textContent = 'Read it. Enter runs it.'; return; }
      if (/^(sudo\s+)?rm\s+-\w*\s+(~|\/|\*)\/?$/.test(v) && armed !== v) { armed = v; look(); return; }
      print('cmd', v); inp.value = ''; repair = '';
      if (/^(sudo\s+)?rm\b/.test(v)) print('', 'Not here. This is only a page.');
      else if (v === 'clear') out.replaceChildren();
      else if (v === 'help') print('', 'Try: gti status, what is using port 8080, rm -rf ~, spin, kolam, sky neithal');
      else if (v === 'spin') { o.spin(); print('', 'Round and round.'); }
      else if (v === 'kolam') { o.kolam(); print('', 'A new one begins.'); }
      else if (/^sky\s+\w+/.test(v)) print('', o.sky(v.split(/\s+/)[1].toLowerCase()) ? 'The whole page is under it now. Type kolam to come back.' : 'No sky with this name. Try: sky neithal');
      else if (v in ANSWER) print('', ANSWER[v]);
      else {
        var best = '', bd = 3; Object.keys(ANSWER).concat(KNOWN).forEach(function (c) { var n = near(v, c); if (n < bd) { bd = n; best = c; } });
        print('bad', v.split(' ')[0] + ': command not found'); repair = best;
      }
      armed = ''; look();
    }
    function tab() { var r = rest(); if (!r) return false; inp.value += r; repair = ''; look(); return true; }
    inp.addEventListener('input', function () { if (inp.value) repair = ''; if (armed !== inp.value) armed = ''; look(); });
    inp.addEventListener('keydown', function (e) {
      if (e.key === 'Enter') { e.preventDefault(); enter(); }
      else if (e.key === 'Tab' && !e.shiftKey && tab()) e.preventDefault();
      else if (e.key === 'ArrowRight' && inp.selectionStart === inp.value.length && tab()) e.preventDefault();
      else if (e.key === 'Escape') { inp.value = ''; repair = ''; armed = ''; look(); }
    });
    function take() { if (!own) { own = true; run++; inp.value = ''; repair = ''; look(); } }
    inp.addEventListener('focus', take);
    /* It plays by itself until you touch it. */
    var SHOW = [['gti status', 1], ['what is using port 8080', 0, 1], ['cargo b', 2], ['rm -rf ~', 3], ['git l', 2]];
    function wait(ms) { return new Promise(function (r) { setTimeout(r, ms); }); }
    function type(s, my, then) {
      var i = 0; return (function next() { if (my !== run) return Promise.reject(0); inp.value = s.slice(0, ++i); look(); return i < s.length ? wait(45 + Math.random() * 70).then(next) : wait(then || 700); })();
    }
    function ok(my) { if (my !== run) throw 0; }
    function play() {
      if (own || !inView || o.calm) return; var my = ++run, s = SHOW[step++ % SHOW.length];
      type(s[0], my, 800).then(function () {
        ok(my);
        if (s[1] === 1) { enter(); return wait(1300).then(function () { ok(my); tab(); return wait(700); }).then(function () { ok(my); enter(); }); }
        if (s[1] === 2) { tab(); return wait(600).then(function () { ok(my); enter(); }); }
        if (s[1] === 3) { enter(); return wait(2200).then(function () { ok(my); inp.value = ''; armed = ''; look(); }); }
        enter(); return wait(1500).then(function () { ok(my); enter(); });
      }).then(function () { return wait(2300); }).then(function () { ok(my); play(); }).catch(function () {});
    }
    return {
      view: function (v) { inView = v; if (v) play(); else run++; }, stop: function () { run++; },
      say: function (s) { take(); var my = ++run; inp.focus({ preventScroll: true }); type(s, my, 350).then(function () { ok(my); enter(); }).catch(function () {}); }
    };
  }
  window.VaanamTry = { create: create, near: near };
})();
