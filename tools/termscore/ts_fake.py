"""A small xterm-like terminal in Python, with bugs on request, to test the checks."""

import base64
import codecs
import collections
import os
import pty
import re
import select
import signal
import struct
import subprocess
import sys
import termios
import time
import unicodedata

# ---------------------------------------------------------------------------
# helpers
# ---------------------------------------------------------------------------

def _is_wide(ch):
    return unicodedata.east_asian_width(ch) in ("W", "F")


def _is_combining(ch):
    return unicodedata.category(ch) in ("Mn", "Me")


def _is_zwj(ch):
    return ch == "\u200d"


def _is_vs16(ch):
    return ch == "\ufe0f"


def _is_skin(ch):
    return 0x1F3FB <= ord(ch) <= 0x1F3FF


def _is_ri(ch):
    return 0x1F1E6 <= ord(ch) <= 0x1F1FF


def _is_hangul_lead(ch):
    o = ord(ch)
    return 0x1100 <= o <= 0x115F or 0xA960 <= o <= 0xA97C


def _is_hangul_vf(ch):
    o = ord(ch)
    return 0x1160 <= o <= 0x11FF or 0xD7B0 <= o <= 0xD7FF


def _char_width(ch):
    if _is_combining(ch) or _is_zwj(ch) or _is_vs16(ch) or _is_skin(ch):
        return 0
    if 0x200B <= ord(ch) <= 0x200F:
        return 0
    if _is_ri(ch):
        return 1
    if _is_hangul_vf(ch):
        return 0
    return 2 if _is_wide(ch) else 1


def _parse_color(s):
    """Return (r, g, b) 0..65535 or None."""
    s = s.strip()
    if s.startswith("#"):
        h = s[1:]
        if len(h) == 3:
            h = "".join(c * 2 for c in h)
        if len(h) == 6:
            try:
                return (int(h[0:2], 16) * 257, int(h[2:4], 16) * 257, int(h[4:6], 16) * 257)
            except ValueError:
                return None
        return None
    if s.startswith("rgb:"):
        parts = s[4:].split("/")
        if len(parts) == 3:
            try:
                vals = []
                for p in parts:
                    if len(p) == 1:
                        vals.append(int(p, 16) * 0x1111)
                    elif len(p) == 2:
                        vals.append(int(p, 16) * 0x0101)
                    elif len(p) == 3:
                        vals.append(int(p, 16) * 0x0011)
                    elif len(p) == 4:
                        vals.append(int(p, 16))
                    else:
                        return None
                return tuple(vals)
            except ValueError:
                return None
    return None


def _fmt_color(rgb):
    r, g, b = rgb
    return "rgb:%04x/%04x/%04x" % (r & 0xFFFF, g & 0xFFFF, b & 0xFFFF)


_DEFAULT_PALETTE = {
    0: (0x0000, 0x0000, 0x0000), 1: (0xCDCD, 0x0000, 0x0000),
    2: (0x0000, 0xCDCD, 0x0000), 3: (0xCDCD, 0xCDCD, 0x0000),
    4: (0x0000, 0x0000, 0xCDCD), 5: (0xCDCD, 0x0000, 0xCDCD),
    6: (0x0000, 0xCDCD, 0xCDCD), 7: (0xE5E5, 0xE5E5, 0xE5E5),
    8: (0x7F7F, 0x7F7F, 0x7F7F), 9: (0xFFFF, 0x0000, 0x0000),
    10: (0x0000, 0xFFFF, 0x0000), 11: (0xFFFF, 0xFFFF, 0x0000),
    12: (0x0000, 0x0000, 0xFFFF), 13: (0xFFFF, 0x0000, 0xFFFF),
    14: (0x0000, 0xFFFF, 0xFFFF), 15: (0xFFFF, 0xFFFF, 0xFFFF),
}


_DEC_SPECIAL = {
    "j": "\u2518", "k": "\u2510", "l": "\u250c", "m": "\u2514",
    "n": "\u253c", "q": "\u2500", "t": "\u251c", "u": "\u2524",
    "v": "\u2534", "w": "\u252c", "x": "\u2502",
}


def _default_palette_color(i):
    if i in _DEFAULT_PALETTE:
        return _DEFAULT_PALETTE[i]
    if 16 <= i <= 231:
        i -= 16
        r = i // 36
        g = (i // 6) % 6
        b = i % 6
        def lv(v):
            return 0 if v == 0 else 0x3737 + 0x2828 * v
        return (lv(r), lv(g), lv(b))
    if 232 <= i <= 255:
        v = 0x0808 + 0x0A0A * (i - 232)
        return (v, v, v)
    return (0, 0, 0)


# ---------------------------------------------------------------------------
# Fake terminal
# ---------------------------------------------------------------------------

class Fake:
    def __init__(self, cols=100, rows=30, bugs=(), lacks=()):
        self.cols = cols
        self.rows = rows
        self.bugs = set(bugs)
        self.lacks = set(lacks)
        self.grid = [[" "] * cols for _ in range(rows)]
        self.row = 0
        self.col = 0
        self.scroll_top = 0
        self.scroll_bottom = rows - 1
        self.left_margin = 0
        self.right_margin = cols - 1
        self.origin_mode = False
        self.autowrap = True
        self.reverse_wrap = False
        self.pending_wrap = False
        self.insert_mode = False
        self.cursor_visible = True
        self.cursor_shape = 2
        self.sgr = "0"
        self.charset_g0 = "B"
        self.charset_g1 = "B"
        self.shift_out = False
        self.saved_cursor = None
        self.saved_modes = {}
        self.tabs = set(range(8, cols, 8))
        if "tabs" in self.bugs:
            self.tabs = set(range(9, cols, 10))
        self.title = ""
        self.fg = (0xFFFF, 0xFFFF, 0xFFFF)
        self.bg = (0x0000, 0x0000, 0x0000)
        self.cursor_color = (0xFFFF, 0xFFFF, 0xFFFF)
        self.palette = {}
        self.clipboard = ""
        self.alt_screen = False
        self.alt_grid = None
        self.alt_row = 0
        self.alt_col = 0
        self.modes = {
            25: True, 7: True, 6: False, 69: False, 45: False,
            1049: False, 1047: False, 1048: False,
            1000: False, 1002: False, 1003: False, 1006: False,
            1016: False, 1007: True, 1004: False, 2004: False,
            2026: False, 2027: False, 2031: False, 2048: False,
        }
        if "sync" in self.lacks:
            self.modes.pop(2026, None)
        if "sides" in self.lacks:
            self.modes.pop(69, None)
        self.ansi_modes = {4: False, 20: False}
        self._decoder = codecs.getincrementaldecoder("utf-8")("replace")
        self._state = "ground"
        self._csi = ""
        self._osc = ""
        self._dcs = ""
        self._esc = ""
        self._last_char = None
        self._zwj = False
        self._ri_pending = False
        self._kitty_stack = [0]
        self._responses = []

    # -- public ------------------------------------------------------------

    def feed(self, data):
        text = self._decoder.decode(data)
        for ch in text:
            self._consume(ch)
        out = b"".join(self._responses)
        self._responses = []
        if "answers" in self.lacks:
            return b""
        return out

    def lines(self):
        out = []
        for r in self.grid:
            s = "".join(r)
            out.append(s.rstrip())
        return out

    # -- screen helpers ----------------------------------------------------

    def _blank_cell(self, r, c):
        if r < 0 or r >= self.rows or c < 0 or c >= self.cols:
            return
        row = self.grid[r]
        if row[c] == "":
            if c > 0:
                row[c - 1] = " "
            row[c] = " "
        elif c + 1 < self.cols and row[c + 1] == "":
            row[c] = " "
            row[c + 1] = " "
        else:
            row[c] = " "

    def _put(self, r, c, ch, width):
        if r < 0 or r >= self.rows or c < 0 or c >= self.cols:
            return
        self._blank_cell(r, c)
        if width == 2:
            if c + 1 < self.cols:
                self._blank_cell(r, c + 1)
                self.grid[r][c] = ch
                self.grid[r][c + 1] = ""
            else:
                self.grid[r][c] = ch
        else:
            self.grid[r][c] = ch

    def _clear_row(self, r):
        self.grid[r] = [" "] * self.cols

    def _scroll_up(self, top, bottom, n=1):
        for _ in range(n):
            del self.grid[top]
            self.grid.insert(bottom, [" "] * self.cols)

    def _scroll_down(self, top, bottom, n=1):
        for _ in range(n):
            del self.grid[bottom]
            self.grid.insert(top, [" "] * self.cols)

    def _linefeed(self):
        if self.row == self.scroll_bottom:
            self._scroll_up(self.scroll_top, self.scroll_bottom)
        elif self.row < self.rows - 1:
            self.row += 1

    def _reverse_index(self):
        if self.row == self.scroll_top:
            self._scroll_down(self.scroll_top, self.scroll_bottom)
        elif self.row > 0:
            self.row -= 1

    def _carriage_return(self):
        if self.origin_mode:
            self.col = self.left_margin
        elif self.modes.get(69) and self.col >= self.left_margin:
            self.col = self.left_margin
        else:
            self.col = 0

    def _tab(self):
        for c in range(self.col + 1, self.cols):
            if c in self.tabs:
                self.col = c
                return
        self.col = self.cols - 1

    def _back_tab(self):
        for c in range(self.col - 1, -1, -1):
            if c in self.tabs:
                self.col = c
                return
        self.col = 0

    def _default_tabs(self):
        self.tabs = set(range(8, self.cols, 8))
        if "tabs" in self.bugs:
            self.tabs = set(range(9, self.cols, 10))

    def _home(self):
        if self.origin_mode:
            self.row = self.scroll_top
            self.col = self.left_margin
        else:
            self.row = 0
            self.col = 0
        self.pending_wrap = False

    def _clamp(self):
        if self.row < 0:
            self.row = 0
        if self.row >= self.rows:
            self.row = self.rows - 1
        if self.col < 0:
            self.col = 0
        if self.col >= self.cols:
            self.col = self.cols - 1

    # -- printing ----------------------------------------------------------

    def _print(self, ch):
        if self._state != "ground":
            return
        if ch == "\x1b":
            self._state = "escape"
            self._esc = ""
            return
        if ch == "\x07":
            return
        if ch == "\x08":
            if self.pending_wrap:
                self.pending_wrap = False
                return
            if self.col > 0:
                self.col -= 1
            elif self.reverse_wrap and self.row > 0:
                self.row -= 1
                self.col = self.cols - 1
            return
        if ch == "\x09":
            self._tab()
            self.pending_wrap = False
            return
        if ch in ("\x0a", "\x0b", "\x0c"):
            self._linefeed()
            self.pending_wrap = False
            return
        if ch == "\x0d":
            self._carriage_return()
            self.pending_wrap = False
            return
        if ch == "\x0e":
            self.shift_out = True
            return
        if ch == "\x0f":
            self.shift_out = False
            return
        if ch == "\x18" or ch == "\x1a":
            return
        if ord(ch) < 0x20 or ord(ch) == 0x7f:
            return
        self._put_char(ch)

    def _put_char(self, ch):
        cs = self.charset_g1 if self.shift_out else self.charset_g0
        if cs == "0":
            ch = _DEC_SPECIAL.get(ch, ch)
        # combining marks attach to the previous cell
        if _is_vs16(ch):
            self._attach_prev(ch)
            self._widen_prev()
            return
        if _is_combining(ch):
            self._attach_prev(ch)
            return
        if _is_skin(ch):
            self._attach_prev(ch)
            return
        if _is_zwj(ch):
            if "zwj" in self.bugs:
                self._emit(ch, 1)
            else:
                self._zwj = True
            return
        if self._zwj:
            self._zwj = False
            if "zwj" in self.bugs:
                self._emit(ch, _char_width(ch))
            else:
                self._attach_prev(ch)
            return
        if _is_ri(ch):
            if self._ri_pending:
                self._ri_pending = False
                self._attach_prev(ch)
                self._widen_prev()
                return
            self._ri_pending = True
            self._emit(ch, 1)
            return
        self._ri_pending = False
        if _is_hangul_vf(ch) and self._last_char is not None and _is_hangul_lead(self._last_char):
            self._attach_prev(ch)
            return
        w = _char_width(ch)
        if w == 0:
            self._attach_prev(ch)
            return
        self._emit(ch, w)

    def _emit(self, ch, width):
        if self.pending_wrap:
            self.pending_wrap = False
            if self.autowrap:
                self.col = self.left_margin if self.origin_mode else 0
                self._linefeed()
            else:
                self.col = self.cols - 1
        if width == 2 and self.col == self.cols - 1:
            if self.autowrap:
                self.col = self.left_margin if self.origin_mode else 0
                self._linefeed()
            else:
                self.col = self.cols - 2
        if self.insert_mode:
            self._insert_chars(width)
        self._put(self.row, self.col, ch, width)
        self._last_char = ch
        if width == 2:
            if self.col + 2 >= self.cols:
                self.col = self.cols - 1
                self.pending_wrap = True
            else:
                self.col += 2
        else:
            if self.col + 1 >= self.cols:
                self.col = self.cols - 1
                self.pending_wrap = True
            else:
                self.col += 1
        if "nowrapwait" in self.bugs and self.pending_wrap:
            self.pending_wrap = False
            self.col = self.left_margin if self.origin_mode else 0
            self._linefeed()

    def _attach_prev(self, ch):
        r, c = self.row, self.col
        if self.pending_wrap:
            c = self.cols - 1
        if c > 0:
            c -= 1
        if c >= 0 and self.grid[r][c] == "" and c > 0:
            c -= 1
        if 0 <= c < self.cols:
            self.grid[r][c] += ch
        self._last_char = ch

    def _widen_prev(self):
        r, c = self.row, self.col
        if self.pending_wrap:
            c = self.cols - 1
        if c > 0:
            c -= 1
        if c >= 0 and self.grid[r][c] == "" and c > 0:
            c -= 1
        if 0 <= c < self.cols - 1 and self.grid[r][c] != "":
            if self.grid[r][c + 1] == "":
                if self.pending_wrap:
                    self.col = self.cols - 1
                    self.pending_wrap = True
                elif self.col + 1 >= self.cols:
                    self.col = self.cols - 1
                    self.pending_wrap = True
                else:
                    self.col += 1
            else:
                self.grid[r][c + 1] = ""
                if self.pending_wrap:
                    self.col = self.cols - 1
                    self.pending_wrap = True
                elif self.col + 1 >= self.cols:
                    self.col = self.cols - 1
                    self.pending_wrap = True
                else:
                    self.col += 1

    def _insert_chars(self, n):
        row = self.grid[self.row]
        for _ in range(n):
            row.insert(self.col, " ")
            row.pop()

    # -- parser ------------------------------------------------------------

    def _consume(self, ch):
        st = self._state
        if st == "ground":
            self._print(ch)
            return
        if st == "escape":
            self._escape(ch)
            return
        if st == "csi":
            self._csi_char(ch)
            return
        if st == "osc":
            self._osc_char(ch)
            return
        if st == "dcs":
            self._dcs_char(ch)
            return
        if st in ("apc", "pm", "sos"):
            self._string_char(ch, st)
            return
        if st in ("osc_esc", "dcs_esc", "apc_esc", "pm_esc", "sos_esc"):
            kind = st[:-4]
            if ch == "\\":
                self._finish_string(kind)
            else:
                self._osc = ""
                self._dcs = ""
                self._state = "escape"
                self._esc = ""
                self._escape(ch)
            return

    def _escape(self, ch):
        if ch == "\x1b":
            self._esc = ""
            return
        if ch in ("\x18", "\x1a"):
            self._state = "ground"
            return
        if self._esc == "#":
            if ch == "8":
                self._decaln()
            self._esc = ""
            self._state = "ground"
            return
        if self._esc in ("(", ")"):
            if self._esc == "(":
                self.charset_g0 = ch
            else:
                self.charset_g1 = ch
            self._esc = ""
            self._state = "ground"
            return
        if self._esc in ("%", " ", "*", "+", "-", ".", "/"):
            self._esc = ""
            self._state = "ground"
            return
        if ch == "[":
            self._state = "csi"
            self._csi = ""
            return
        if ch == "]":
            self._state = "osc"
            self._osc = ""
            return
        if ch == "P":
            self._state = "dcs"
            self._dcs = ""
            return
        if ch == "_":
            self._state = "apc"
            self._osc = ""
            return
        if ch == "^":
            self._state = "pm"
            self._osc = ""
            return
        if ch == "X":
            self._state = "sos"
            self._osc = ""
            return
        if ch == "\\":
            self._state = "ground"
            return
        if ch == "(":
            self._esc = "("
            return
        if ch == ")":
            self._esc = ")"
            return
        if ch == "c":
            self._ris()
        elif ch == "D":
            self._linefeed()
        elif ch == "E":
            self._carriage_return()
            self._linefeed()
        elif ch == "M":
            self._reverse_index()
        elif ch == "H":
            if "tabs" in self.bugs:
                self.tabs.add(self.col + 1)
            else:
                self.tabs.add(self.col)
        elif ch == "7":
            self._decsc()
        elif ch == "8":
            self._decrc()
        elif ch == "Z":
            self._da1()
        elif ch == "#":
            self._esc = "#"
            return
        elif ch in ("=", ">", "N", "O", "%", " ", "*", "+", "-", ".", "/"):
            self._esc = ch
            return
        self._state = "ground"

    def _csi_char(self, ch):
        if ch == "\x1b":
            self._state = "escape"
            self._esc = ""
            return
        if ch in ("\x18", "\x1a"):
            self._state = "ground"
            return
        o = ord(ch)
        if 0x30 <= o <= 0x3F or 0x20 <= o <= 0x2F:
            self._csi += ch
            return
        if 0x40 <= o <= 0x7E:
            self._csi_dispatch(self._csi, ch)
            self._state = "ground"
            return
        # ignore other chars

    def _parse_csi(self, s):
        private = ""
        if s and s[0] in "<=>?":
            private = s[0]
            s = s[1:]
        i = 0
        while i < len(s) and not (0x20 <= ord(s[i]) <= 0x2F):
            i += 1
        params_str = s[:i]
        inter = s[i:]
        params = []
        if params_str:
            for part in params_str.split(";"):
                sub = []
                for p in part.split(":"):
                    if p == "":
                        sub.append(0)
                    else:
                        try:
                            sub.append(int(p))
                        except ValueError:
                            sub.append(0)
                params.append(sub)
        return private, inter, params, params_str

    def _p(self, params, i, default=0):
        if i < len(params) and params[i]:
            return params[i][0]
        return default

    def _csi_dispatch(self, raw, final):
        private, inter, params, raw_params = self._parse_csi(raw)
        if final == "m" and not private and not inter:
            self._sgr(params, raw_params)
            return
        if final == "m" and private == "?":
            self._xtmodkeys(params)
            return
        if final == "n" and not inter:
            self._dsr(params, private)
            return
        if final == "c" and not private and not inter:
            if self._p(params, 0, 0) == 0:
                self._da1()
            return
        if final == "c" and private == ">":
            self._da2()
            return
        if final == "c" and private == "=":
            self._da3()
            return
        if final == "q" and private == ">":
            self._xtversion()
            return
        if final == "p" and inter == "$":
            self._decrqm(private, params)
            return
        if final == "t" and not private and not inter:
            self._xtwinops(params)
            return
        if final == "y" and inter == "*":
            self._decrqcra(params)
            return
        if final == "q" and inter == " ":
            self._decscusr(params)
            return
        if final == "p" and inter == "!":
            self._decstr()
            return
        if final == "s" and private == "?":
            self._xtsave(params)
            return
        if final == "r" and private == "?":
            self._xtrestore(params)
            return
        if final == "s" and not private and not inter:
            if self.modes.get(69):
                self._set_lr_margins(params)
            else:
                self._decsc()
            return
        if final == "u" and not private and not inter:
            self._decrc()
            return
        if final == "r" and not private and not inter:
            self._set_scroll_region(params)
            return
        if final == "H" or final == "f":
            self._cup(params)
            return
        if final == "A":
            self._cuu(self._p(params, 0, 1))
            return
        if final == "B":
            self._cud(self._p(params, 0, 1))
            return
        if final == "C":
            self._cuf(self._p(params, 0, 1))
            return
        if final == "D":
            self._cub(self._p(params, 0, 1))
            return
        if final == "E":
            self._cnl(self._p(params, 0, 1))
            return
        if final == "F":
            self._cpl(self._p(params, 0, 1))
            return
        if final == "G" or final == "`":
            self._cha(self._p(params, 0, 1))
            return
        if final == "d":
            self._vpa(self._p(params, 0, 1))
            return
        if final == "a":
            self._hpr(self._p(params, 0, 1))
            return
        if final == "e":
            self._vpr(self._p(params, 0, 1))
            return
        if final == "I":
            self._cht(self._p(params, 0, 1))
            return
        if final == "Z":
            self._cbt(self._p(params, 0, 1))
            return
        if final == "g":
            self._tbc(self._p(params, 0, 0))
            return
        if final == "X":
            self._ech(self._p(params, 0, 1))
            return
        if final == "P":
            self._dch(self._p(params, 0, 1))
            return
        if final == "@":
            self._ich(self._p(params, 0, 1))
            return
        if final == "L":
            self._il(self._p(params, 0, 1))
            return
        if final == "M":
            self._dl(self._p(params, 0, 1))
            return
        if final == "S":
            self._su(self._p(params, 0, 1))
            return
        if final == "T":
            self._sd(self._p(params, 0, 1))
            return
        if final == "J":
            self._ed(self._p(params, 0, 0))
            return
        if final == "K":
            self._el(self._p(params, 0, 0))
            return
        if final == "b":
            self._rep(self._p(params, 0, 1))
            return
        if final == "h" or final == "l":
            self._set_modes(private, params, final == "h")
            return
        if final == "W" and private == "?":
            self._set_tab(params)
            return
        if final == "u" and private == "?":
            self._kitty_keyboard(private, params)
            return
        if final == "u" and private == ">":
            self._kitty_keyboard(private, params)
            return
        if final == "u" and private == "<":
            self._kitty_keyboard(private, params)
            return
        if final == "q" and private == ">" and inter == "":
            self._xtversion()
            return
        # unknown: swallow

    # -- CSI handlers ------------------------------------------------------

    def _sgr(self, params, raw_params=""):
        if not raw_params:
            self.sgr = "0"
            return
        parts = raw_params.split(";")
        for part in parts:
            if part == "" or part == "0":
                self.sgr = "0"
            else:
                if self.sgr == "":
                    self.sgr = part
                else:
                    self.sgr = self.sgr + ";" + part

    def _dsr(self, params, private=""):
        n = self._p(params, 0, 0)
        if n == 5:
            self._responses.append(b"\x1b[0n")
        elif n == 6:
            r, c = self._report_pos()
            if private == "?":
                self._responses.append(("\x1b[?%d;%d;1R" % (r, c)).encode())
            else:
                self._responses.append(("\x1b[%d;%dR" % (r, c)).encode())
        elif n == 15:
            self._responses.append(b"\x1b[?13n")
        elif n == 25:
            self._responses.append(b"\x1b[?21n")
        elif n == 26:
            self._responses.append(b"\x1b[?27;1n")
        elif n == 996:
            self._responses.append(b"\x1b[?997;1n")

    def _report_pos(self):
        if self.origin_mode:
            r = self.row - self.scroll_top + 1
            c = self.col - self.left_margin + 1
        else:
            r = self.row + 1
            c = self.col + 1
        return r, c

    def _da1(self):
        if "answers" in self.lacks:
            return
        if "sixel" in self.lacks:
            self._responses.append(b"\x1b[?62;22c")
        else:
            self._responses.append(b"\x1b[?62;4;22c")

    def _da2(self):
        if "answers" in self.lacks:
            return
        self._responses.append(b"\x1b[>0;276;0c")

    def _da3(self):
        if "answers" in self.lacks:
            return
        self._responses.append(b"\x1bP!|00000000\x1b\\")

    def _xtversion(self):
        if "answers" in self.lacks:
            return
        self._responses.append(b"\x1bP>|fake 1.0\x1b\\")

    def _decrqm(self, private, params):
        if "answers" in self.lacks:
            return
        n = self._p(params, 0, 0)
        if private == "?":
            if n in self.modes:
                v = 1 if self.modes[n] else 2
            else:
                v = 0
            self._responses.append(("\x1b[?%d;%d$y" % (n, v)).encode())
        else:
            if n in self.modes:
                v = 1 if self.modes[n] else 2
            else:
                v = 0
            self._responses.append(("\x1b[%d;%d$y" % (n, v)).encode())

    def _decrqss(self, setting):
        if "decrqss" in self.lacks or "answers" in self.lacks:
            return
        if setting == "m":
            self._responses.append(("\x1bP1$r%sm\x1b\\" % self.sgr).encode())
        elif setting == "r":
            self._responses.append(("\x1bP1$r%d;%dr\x1b\\" % (self.scroll_top + 1, self.scroll_bottom + 1)).encode())
        elif setting == " q":
            self._responses.append(("\x1bP1$r%d q\x1b\\" % self.cursor_shape).encode())
        else:
            self._responses.append(b"\x1bP0$r\x1b\\")

    def _xtwinops(self, params):
        if "answers" in self.lacks:
            return
        n = self._p(params, 0, 0)
        if n == 14:
            self._responses.append(("\x1b[4;%d;%dt" % (self.rows * 20, self.cols * 10)).encode())
        elif n == 16:
            self._responses.append(b"\x1b[6;20;10t")
        elif n == 18:
            self._responses.append(("\x1b[8;%d;%dt" % (self.rows, self.cols)).encode())
        elif n == 21:
            if "title" in self.bugs:
                self._responses.append(("\x1b]l%s\x1b\\" % self.title).encode())
        elif n == 11:
            self._responses.append(b"\x1b[1t")
        elif n == 13:
            self._responses.append(b"\x1b[3;0;0t")
        elif n == 19:
            self._responses.append(("\x1b[9;%d;%dt" % (self.rows, self.cols)).encode())
        elif n == 20:
            self._responses.append(b"\x1b[10;0;0t")

    def _decrqcra(self, params):
        if "checksum" in self.lacks or "answers" in self.lacks:
            return
        pid = self._p(params, 0, 0)
        top = self._p(params, 2, 1)
        left = self._p(params, 3, 1)
        bottom = self._p(params, 4, self.rows)
        right = self._p(params, 5, self.cols)
        total = 0
        for r in range(max(0, top - 1), min(self.rows, bottom)):
            for c in range(max(0, left - 1), min(self.cols, right)):
                cell = self.grid[r][c]
                if cell == "":
                    continue
                for ch in cell:
                    total += ord(ch)
        total = (-total) & 0xFFFF
        self._responses.append(("\x1bP%d!~%04X\x1b\\" % (pid, total)).encode())

    def _decscusr(self, params):
        n = self._p(params, 0, 0)
        if n == 0:
            self.cursor_shape = 1
        elif n in (1, 2):
            self.cursor_shape = n
        elif n in (3, 4):
            self.cursor_shape = n
        elif n in (5, 6):
            self.cursor_shape = n
        else:
            self.cursor_shape = 2

    def _decstr(self):
        self.scroll_top = 0
        self.scroll_bottom = self.rows - 1
        self.left_margin = 0
        self.right_margin = self.cols - 1
        self.origin_mode = False
        self.autowrap = True
        self.reverse_wrap = False
        self.pending_wrap = False
        self.insert_mode = False
        self.cursor_visible = True
        self.cursor_shape = 2
        self.sgr = "0"
        self.charset_g0 = "B"
        self.charset_g1 = "B"
        self.shift_out = False
        self.modes[25] = True
        self.modes[7] = True
        self.modes[6] = False
        if "sides" not in self.lacks:
            self.modes[69] = False
        self.modes[45] = False
        self.ansi_modes[4] = False
        self.ansi_modes[20] = False

    def _ris(self):
        self._decstr()
        self.grid = [[" "] * self.cols for _ in range(self.rows)]
        self.row = 0
        self.col = 0
        self._default_tabs()
        self.title = ""
        self.fg = (0xFFFF, 0xFFFF, 0xFFFF)
        self.bg = (0x0000, 0x0000, 0x0000)
        self.cursor_color = (0xFFFF, 0xFFFF, 0xFFFF)
        self.palette = {}
        self.clipboard = ""
        self.alt_screen = False
        self.alt_grid = None
        self.saved_cursor = None
        self.saved_modes = {}
        for k in list(self.modes):
            if k not in (25, 7, 6, 69, 45, 1049, 1047, 1048, 1000, 1002, 1003, 1006, 1016, 1007, 1004, 2004, 2026, 2027, 2031, 2048):
                self.modes[k] = False
        for k in (1049, 1047, 1048, 1000, 1002, 1003, 1006, 1016, 1007, 1004, 2004, 2026, 2027, 2031, 2048):
            if k in self.modes:
                self.modes[k] = False
        self.ansi_modes[4] = False
        self.ansi_modes[20] = False

    def _xtsave(self, params):
        for p in params:
            n = p[0] if p else 0
            if n in self.modes:
                self.saved_modes[n] = self.modes[n]

    def _xtrestore(self, params):
        for p in params:
            n = p[0] if p else 0
            if n in self.saved_modes:
                self.modes[n] = self.saved_modes[n]
                self._apply_mode(n, self.modes[n])

    def _set_lr_margins(self, params):
        l = self._p(params, 0, 1)
        r = self._p(params, 1, self.cols)
        if l < 1:
            l = 1
        if r > self.cols:
            r = self.cols
        if l < r:
            self.left_margin = l - 1
            self.right_margin = r - 1
            self.col = self.left_margin if self.origin_mode else 0
            self.row = self.scroll_top if self.origin_mode else 0
            self.pending_wrap = False

    def _set_scroll_region(self, params):
        t = self._p(params, 0, 1)
        b = self._p(params, 1, self.rows)
        if t < 1:
            t = 1
        if b > self.rows:
            b = self.rows
        if t < b:
            self.scroll_top = t - 1
            self.scroll_bottom = b - 1
            if "regionhome" not in self.bugs:
                self._home()
            else:
                self.pending_wrap = False

    def _cup(self, params):
        r = self._p(params, 0, 1)
        c = self._p(params, 1, 1)
        if r < 1:
            r = 1
        if c < 1:
            c = 1
        if self.origin_mode:
            self.row = self.scroll_top + r - 1
            if self.row > self.scroll_bottom:
                self.row = self.scroll_bottom
            self.col = self.left_margin + c - 1
        else:
            self.row = r - 1
            self.col = c - 1
        self._clamp()
        self.pending_wrap = False

    def _cuu(self, n):
        if n < 1:
            n = 1
        top = self.scroll_top if self.row >= self.scroll_top else 0
        self.row = max(top, self.row - n)
        self.pending_wrap = False

    def _cud(self, n):
        if n < 1:
            n = 1
        bottom = self.scroll_bottom if self.row <= self.scroll_bottom else self.rows - 1
        self.row = min(bottom, self.row + n)
        self.pending_wrap = False

    def _cuf(self, n):
        if n < 1:
            n = 1
        right = self.right_margin if self.col <= self.right_margin else self.cols - 1
        self.col = min(right, self.col + n)
        self.pending_wrap = False

    def _cub(self, n):
        if n < 1:
            n = 1
        left = self.left_margin if self.col >= self.left_margin else 0
        self.col = max(left, self.col - n)
        self.pending_wrap = False

    def _cnl(self, n):
        self._cud(n)
        self._carriage_return()

    def _cpl(self, n):
        self._cuu(n)
        self._carriage_return()

    def _cha(self, n):
        if n < 1:
            n = 1
        if self.origin_mode:
            self.col = self.left_margin + n - 1
        else:
            self.col = n - 1
        self._clamp()
        self.pending_wrap = False

    def _vpa(self, n):
        if n < 1:
            n = 1
        if self.origin_mode:
            self.row = self.scroll_top + n - 1
            if self.row > self.scroll_bottom:
                self.row = self.scroll_bottom
        else:
            self.row = n - 1
        self._clamp()
        self.pending_wrap = False

    def _hpr(self, n):
        self._cuf(n)

    def _vpr(self, n):
        self._cud(n)

    def _cht(self, n):
        if n < 1:
            n = 1
        for _ in range(n):
            self._tab()
        self.pending_wrap = False

    def _cbt(self, n):
        if n < 1:
            n = 1
        for _ in range(n):
            self._back_tab()
        self.pending_wrap = False

    def _tbc(self, n):
        if n == 0:
            self.tabs.discard(self.col)
        elif n == 3:
            self.tabs.clear()

    def _ech(self, n):
        if n < 1:
            n = 1
        for c in range(self.col, min(self.cols, self.col + n)):
            self._blank_cell(self.row, c)

    def _dch(self, n):
        if n < 1:
            n = 1
        row = self.grid[self.row]
        for _ in range(n):
            if self.col < self.cols:
                row.pop(self.col)
                row.append(" ")

    def _ich(self, n):
        if "ich" in self.bugs:
            return
        if n < 1:
            n = 1
        self._insert_chars(n)

    def _il(self, n):
        if n < 1:
            n = 1
        if self.scroll_top <= self.row <= self.scroll_bottom:
            for _ in range(n):
                del self.grid[self.scroll_bottom]
                self.grid.insert(self.row, [" "] * self.cols)

    def _dl(self, n):
        if n < 1:
            n = 1
        if self.scroll_top <= self.row <= self.scroll_bottom:
            for _ in range(n):
                del self.grid[self.row]
                self.grid.insert(self.scroll_bottom, [" "] * self.cols)

    def _su(self, n):
        if n < 1:
            n = 1
        self._scroll_up(self.scroll_top, self.scroll_bottom, n)

    def _sd(self, n):
        if n < 1:
            n = 1
        self._scroll_down(self.scroll_top, self.scroll_bottom, n)

    def _ed(self, n):
        if n == 0:
            for c in range(self.col, self.cols):
                self._blank_cell(self.row, c)
            for r in range(self.row + 1, self.rows):
                self._clear_row(r)
        elif n == 1:
            for r in range(0, self.row):
                self._clear_row(r)
            for c in range(0, self.col + 1):
                self._blank_cell(self.row, c)
        elif n == 2:
            for r in range(self.rows):
                self._clear_row(r)

    def _el(self, n):
        if n == 0:
            for c in range(self.col, self.cols):
                self._blank_cell(self.row, c)
        elif n == 1:
            for c in range(0, self.col + 1):
                self._blank_cell(self.row, c)
        elif n == 2:
            self._clear_row(self.row)

    def _rep(self, n):
        if n < 1:
            n = 1
        if self._last_char is not None:
            for _ in range(n):
                self._put_char(self._last_char)

    def _set_modes(self, private, params, on):
        for p in params:
            n = p[0] if p else 0
            if private == "?":
                if n in self.modes:
                    self.modes[n] = on
                    self._apply_mode(n, on)
            else:
                if n in self.ansi_modes:
                    self.ansi_modes[n] = on
                    self._apply_mode(n, on)

    def _apply_mode(self, n, on):
        if n == 25:
            self.cursor_visible = on
        elif n == 7:
            self.autowrap = on
        elif n == 6:
            self.origin_mode = on
            self._home()
        elif n == 69:
            if not on:
                self.left_margin = 0
                self.right_margin = self.cols - 1
        elif n == 45:
            self.reverse_wrap = on
        elif n == 4:
            self.insert_mode = on
        elif n == 20:
            pass
        elif n == 1049:
            if on:
                self._enter_alt()
            else:
                self._leave_alt()
        elif n == 1047:
            if on:
                self._enter_alt()
            else:
                self._leave_alt()
        elif n == 1048:
            if on:
                self._decsc()
            else:
                self._decrc()

    def _enter_alt(self):
        if self.alt_screen:
            return
        self.alt_grid = self.grid
        self.alt_row = self.row
        self.alt_col = self.col
        self.grid = [[" "] * self.cols for _ in range(self.rows)]
        self.row = 0
        self.col = 0
        self.alt_screen = True

    def _leave_alt(self):
        if not self.alt_screen:
            return
        self.grid = self.alt_grid
        self.alt_grid = None
        if "altcursor" not in self.bugs:
            self.row = self.alt_row
            self.col = self.alt_col
        self.alt_screen = False

    def _set_tab(self, params):
        n = self._p(params, 0, 0)
        if n == 0:
            self.tabs.discard(self.col)
        elif n == 3:
            self.tabs.clear()

    def _kitty_keyboard(self, private, params):
        if private == "?":
            if "kittykeys" in self.lacks:
                return
            self._responses.append(("\x1b[?%du" % self._kitty_stack[-1]).encode())
        elif private == ">":
            n = self._p(params, 0, 0)
            self._kitty_stack.append(n)
        elif private == "<":
            n = self._p(params, 0, 1)
            for _ in range(n):
                if len(self._kitty_stack) > 1:
                    self._kitty_stack.pop()

    def _xtmodkeys(self, params):
        if "answers" in self.lacks:
            return
        n = self._p(params, 0, 0)
        if n == 4:
            self._responses.append(b"\x1b[>4;0m")

    def _decsc(self):
        self.saved_cursor = {
            "row": self.row, "col": self.col,
            "origin": self.origin_mode, "pending": self.pending_wrap,
            "sgr": self.sgr, "g0": self.charset_g0, "g1": self.charset_g1,
            "shift": self.shift_out,
        }

    def _decrc(self):
        if self.saved_cursor is None:
            return
        s = self.saved_cursor
        self.row = s["row"]
        self.col = s["col"]
        self.origin_mode = s["origin"]
        self.pending_wrap = s["pending"]
        self.sgr = s["sgr"]
        self.charset_g0 = s["g0"]
        self.charset_g1 = s["g1"]
        self.shift_out = s["shift"]

    def _decaln(self):
        for r in range(self.rows):
            self.grid[r] = ["E"] * self.cols
        self._home()
        self.pending_wrap = False

    # -- OSC ---------------------------------------------------------------

    def _osc_char(self, ch):
        if ch == "\x07":
            self._osc_dispatch(self._osc)
            self._state = "ground"
            return
        if ch == "\x1b":
            self._state = "osc_esc"
            return
        if ch in ("\x18", "\x1a"):
            self._state = "ground"
            return
        self._osc += ch

    def _string_char(self, ch, st):
        if ch == "\x1b":
            self._state = st + "_esc"
            return
        if ch in ("\x18", "\x1a"):
            self._state = "ground"
            return
        self._osc += ch

    def _consume_esc_state(self, ch):
        pass

    def _osc_dispatch(self, s):
        parts = s.split(";")
        code = parts[0] if parts else ""
        if code in ("0", "1", "2"):
            self.title = ";".join(parts[1:]) if len(parts) > 1 else ""
            return
        if code == "4":
            self._osc4(parts[1:])
            return
        if code in ("10", "11", "12"):
            self._osc_color(code, parts[1:])
            return
        if code == "104":
            if len(parts) > 1 and parts[1]:
                for p in parts[1:]:
                    try:
                        self.palette.pop(int(p), None)
                    except ValueError:
                        pass
            else:
                self.palette = {}
            return
        if code == "110":
            self.fg = (0xFFFF, 0xFFFF, 0xFFFF)
            return
        if code == "111":
            self.bg = (0x0000, 0x0000, 0x0000)
            return
        if code == "112":
            self.cursor_color = (0xFFFF, 0xFFFF, 0xFFFF)
            return
        if code == "21":
            if "osc21" in self.lacks:
                return
            if len(parts) > 1:
                arg = parts[1]
                if arg == "?":
                    self._responses.append(("\x1b]21;%s\x07" % _fmt_color(self.fg)).encode())
                elif arg.startswith("foreground="):
                    val = arg[len("foreground="):]
                    if val == "?":
                        self._responses.append(("\x1b]21;foreground=%s\x1b\\" % _fmt_color(self.fg)).encode())
                    else:
                        rgb = _parse_color(val)
                        if rgb is not None:
                            self.fg = rgb
                elif arg.startswith("background="):
                    val = arg[len("background="):]
                    if val == "?":
                        self._responses.append(("\x1b]21;background=%s\x1b\\" % _fmt_color(self.bg)).encode())
                    else:
                        rgb = _parse_color(val)
                        if rgb is not None:
                            self.bg = rgb
            return
        if code == "52":
            self._osc52(parts[1:])
            return
        if code == "1337":
            self._osc1337(parts[1:])
            return
        if code == "133":
            return
        if "oscprint" in self.bugs:
            for ch in s:
                self._put_char(ch)

    def _osc4(self, args):
        i = 0
        while i + 1 < len(args):
            try:
                idx = int(args[i])
            except ValueError:
                i += 2
                continue
            val = args[i + 1]
            if val == "?":
                rgb = self.palette.get(idx, _default_palette_color(idx))
                self._responses.append(("\x1b]4;%d;%s\x07" % (idx, _fmt_color(rgb))).encode())
            else:
                rgb = _parse_color(val)
                if rgb is not None:
                    self.palette[idx] = rgb
            i += 2

    def _osc_color(self, code, args):
        if not args:
            return
        val = args[0]
        if val == "?":
            if code == "10":
                rgb = self.fg
            elif code == "11":
                rgb = self.bg
            else:
                rgb = self.cursor_color
            self._responses.append(("\x1b]%s;%s\x07" % (code, _fmt_color(rgb))).encode())
            return
        rgb = _parse_color(val)
        if rgb is None:
            return
        if code == "10":
            self.fg = rgb
        elif code == "11":
            if "colorset" not in self.bugs:
                self.bg = rgb
        else:
            self.cursor_color = rgb

    def _osc52(self, args):
        if len(args) < 2:
            return
        sel = args[0]
        data = args[1]
        if data == "?":
            if "clipread" in self.bugs:
                b64 = "c2VjcmV0"
            else:
                b64 = base64.b64encode(self.clipboard.encode()).decode()
            self._responses.append(("\x1b]52;%s;%s\x07" % (sel, b64)).encode())
        else:
            try:
                self.clipboard = base64.b64decode(data).decode("utf-8", "replace")
            except Exception:
                pass

    def _osc1337(self, args):
        if "iterm" in self.lacks:
            return
        if not args:
            return
        text = ";".join(args)
        if ":" in text:
            head, data = text.split(":", 1)
        else:
            head, data = text, ""
        if not head.startswith("File="):
            return
        opts = head[len("File="):]
        width = 0
        height = 0
        for a in opts.split(";"):
            if a.startswith("width="):
                try:
                    width = int(a[6:])
                except ValueError:
                    pass
            elif a.startswith("height="):
                try:
                    height = int(a[7:])
                except ValueError:
                    pass
        if width > 0:
            self.col = min(self.cols - 1, self.col + width)
        if height > 1:
            self.row = min(self.rows - 1, self.row + height - 1)

    # -- DCS ---------------------------------------------------------------

    def _dcs_char(self, ch):
        if ch == "\x1b":
            self._state = "dcs_esc"
            return
        if ch in ("\x18", "\x1a"):
            self._state = "ground"
            return
        self._dcs += ch

    def _dcs_dispatch(self, s):
        if s.startswith("$q"):
            self._decrqss(s[2:])
            return
        if s.startswith("+q"):
            self._xtgettcap(s[2:])
            return
        if s.startswith(">|"):
            return
        if "q" in s:
            idx = s.index("q")
            if idx >= 0 and all(c in "0123456789; " for c in s[:idx]):
                self._sixel(s[idx + 1:])
                return

    def _xtgettcap(self, hexname):
        if "termcap" in self.lacks or "answers" in self.lacks:
            return
        try:
            name = bytes.fromhex(hexname).decode("ascii")
        except Exception:
            return
        if name == "TN":
            self._responses.append(("\x1bP1+r%s=%s\x1b\\" % (hexname, self.title.encode().hex())).encode())
        else:
            self._responses.append(("\x1bP0+r%s\x1b\\" % hexname).encode())

    def _sixel(self, data):
        if "sixel" in self.lacks:
            return
        # count rows from sixel data: each '!' repeat, each '#' color, each '$' CR, '-' LF
        rows = 0
        cur = 0
        i = 0
        while i < len(data):
            c = data[i]
            if c == "-":
                rows = max(rows, cur)
                cur = 0
            elif c in "0123456789":
                j = i
                while j < len(data) and data[j] in "0123456789":
                    j += 1
                if j < len(data) and data[j] == "!":
                    j += 1
                    k = j
                    while k < len(data) and data[k] in "0123456789":
                        k += 1
                    try:
                        n = int(data[j:k])
                    except ValueError:
                        n = 1
                    cur += n
                    i = k
                    continue
                i = j
                continue
            elif c in "#$":
                pass
            elif c in "?@ABCDEFGHIJKLMNOPQRSTUVWXYZ[\\]^_`abcdefghijklmnopqrstuvwxyz{|}~":
                cur += 1
            i += 1
        rows = max(rows, cur)
        cells = (rows + 5) // 6
        if cells > 0:
            self.row = min(self.rows - 1, self.row + cells)

    # -- ESC string states -------------------------------------------------

    def _apc_dispatch(self, s):
        if "kittypic" in self.lacks:
            return
        if not s.startswith("G"):
            return
        rest = s[1:]
        if ";" in rest:
            opts, data = rest.split(";", 1)
        else:
            opts, data = rest, ""
        parts = opts.split(",")
        if "a=q" not in parts:
            return
        i = 0
        for o in parts:
            if o.startswith("i="):
                try:
                    i = int(o[2:])
                except ValueError:
                    i = 0
        self._responses.append(("\x1b_Gi=%d;OK\x1b\\" % i).encode())

    def _finish_string(self, st):
        if st == "osc":
            self._osc_dispatch(self._osc)
        elif st == "dcs":
            self._dcs_dispatch(self._dcs)
        elif st == "apc":
            self._apc_dispatch(self._osc)
        self._osc = ""
        self._dcs = ""
        self._state = "ground"


# ---------------------------------------------------------------------------
# run
# ---------------------------------------------------------------------------

def run(argv, cols=100, rows=30, bugs=(), lacks=(), env=None, timeout=60):
    master, slave = pty.openpty()
    try:
        import fcntl
        fcntl.ioctl(slave, termios.TIOCSWINSZ, struct.pack("HHHH", rows, cols, 0, 0))
    except Exception:
        pass

    def preexec():
        os.setsid()
        try:
            import fcntl
            fcntl.ioctl(0, termios.TIOCSCTTY, 0)
        except Exception:
            pass

    e = dict(os.environ)
    if env:
        e.update(env)
    try:
        proc = subprocess.Popen(
            argv, stdin=slave, stdout=slave, stderr=slave,
            close_fds=True, preexec_fn=preexec, env=e,
        )
    except Exception:
        os.close(master)
        os.close(slave)
        raise
    os.close(slave)

    fake = Fake(cols=cols, rows=rows, bugs=bugs, lacks=lacks)
    transcript = bytearray()
    deadline = time.time() + timeout
    try:
        while True:
            if time.time() > deadline:
                try:
                    proc.kill()
                except Exception:
                    pass
                break
            r, _, _ = select.select([master], [], [], 0.05)
            if r:
                try:
                    data = os.read(master, 65536)
                except OSError:
                    data = b""
                if not data:
                    break
                transcript.extend(data)
                ans = fake.feed(data)
                if ans:
                    try:
                        view = memoryview(ans)
                        while view:
                            n = os.write(master, view)
                            view = view[n:]
                    except OSError:
                        pass
            if proc.poll() is not None:
                # drain
                while True:
                    r, _, _ = select.select([master], [], [], 0.05)
                    if not r:
                        break
                    try:
                        data = os.read(master, 65536)
                    except OSError:
                        break
                    if not data:
                        break
                    transcript.extend(data)
                    ans = fake.feed(data)
                    if ans:
                        try:
                            view = memoryview(ans)
                            while view:
                                n = os.write(master, view)
                                view = view[n:]
                        except OSError:
                            pass
                break
    finally:
        try:
            os.close(master)
        except Exception:
            pass
    rc = proc.wait()
    return rc, fake, bytes(transcript)
