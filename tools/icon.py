#!/usr/bin/python3
"""Draws the icon of Vaanam: a dotted kolam in amber with the prompt in the middle.

Eight dots stand in a square. The line loops around each dot, and half way between two dots it crosses itself, over and
under in turn. Writes data/vaanam.svg and assets/vaanam.icns (for that one: python3-gi and gir1.2-rsvg-2.0).
"""
import math
import os
import struct

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
SIDES = ((1, 0), (0, 1), (-1, 0), (0, -1))
DOTS = [(x, y) for x in (-1, 0, 1) for y in (-1, 0, 1) if x or y]
STEP, BOW = 69, .42            # from dot to dot; how far a bow goes out, in steps
WIDTH, GAP = 13, 3             # the line, and the air where it goes under itself
AMBER = ("#ffe08a", "#ffc548", "#ffab2e", "#ff8f1f", "#f7741a")
CLOUDS = ((60, 64, 60, 42, "#b45309", .5), (200, 60, 56, 40, "#d97706", .3),
          (200, 200, 60, 44, "#9a3412", .5), (56, 204, 60, 36, "#7c2d12", .5), (128, 128, 60, 60, "#ff9d2e", .36))


def is_open(dot, side):
    return (dot[0] + SIDES[side % 4][0], dot[1] + SIDES[side % 4][1]) in DOTS


def quarter(dot, k):
    """The line around a dot from side k to side k + 1, as four Bezier points. Straight through an open side, else a bow."""
    a, b = SIDES[k], SIDES[(k + 1) % 4]
    one, two = is_open(dot, k), is_open(dot, k + 1)
    start = [v * (.5 if one else BOW) for v in a]
    end = [v * (.5 if two else BOW) for v in b]
    slope = [(b[i] - a[i]) / math.sqrt(2) for i in (0, 1)]
    go, come = slope if one else b, slope if two else [-v for v in a]
    pull = .235 if one and two else .30 if one or two else .5523 * BOW
    points = (start, [start[i] + go[i] * pull for i in (0, 1)], [end[i] - come[i] * pull for i in (0, 1)], end)
    return [tuple(128 + STEP * (dot[i] + p[i]) for i in (0, 1)) for p in points]


def curve(p):
    return "M%.1f %.1fC%.1f %.1f %.1f %.1f %.1f %.1f" % tuple(v for q in p for v in q)


def loops():
    """The closed lines, each as one path."""
    left, out = {(d, k) for d in DOTS for k in range(4)}, []
    while left:
        dot, k = first = min(left)
        forward, d = True, ""
        while True:
            left.discard((dot, k))
            p = quarter(dot, k)
            p = p if forward else p[::-1]
            d += curve(p) if not d else "C%.1f %.1f %.1f %.1f %.1f %.1f" % tuple(v for q in p[1:] for v in q)
            side = (k + 1) % 4 if forward else k
            if is_open(dot, side):
                dot, k, forward = (dot[0] + SIDES[side][0], dot[1] + SIDES[side][1]), (k + 2) % 4, not forward
            else:
                k = (k + (1 if forward else -1)) % 4
            if (dot, k) == first:
                break
        out.append(d + "Z")
    return "".join(out)


def beginning(p, length):
    """The first part of a Bezier curve, as long as this."""
    def part(t):
        rows = [list(p)]
        while len(rows[-1]) > 1:
            row = rows[-1]
            rows.append([tuple(a[i] + (b[i] - a[i]) * t for i in (0, 1)) for a, b in zip(row, row[1:])])
        return [row[0] for row in rows]
    return part(next(t / 200 for t in range(1, 201) if math.dist(p[0], part(t / 200)[3]) >= length))


def over(length):
    """A short piece of the upper line at each crossing: a half in one dot's room, a half in the other's."""
    d = ""
    for dot in DOTS:
        for side, k in ((0, 3), (1, 0)):            # the line \ between level neighbours, the line / between upright ones
            if is_open(dot, side):
                a, b = (beginning(quarter(at, q)[::-1], length / 2) for at, q in (
                    (dot, k), ((dot[0] + SIDES[side][0], dot[1] + SIDES[side][1]), (k + 2) % 4)))
                d += curve(a[::-1]) + "C%.1f %.1f %.1f %.1f %.1f %.1f" % tuple(v for q in b[1:] for v in q)
    return d


def white(colour, share):
    return "#" + "".join("%02x" % round(v + (255 - v) * share) for v in bytes.fromhex(colour[1:]))


def gradient(name, colours):
    stops = "".join('<stop offset="%g" stop-color="%s"/>' % (i / (len(colours) - 1), c) for i, c in enumerate(colours))
    return '<linearGradient id="%s" gradientUnits="userSpaceOnUse" x1="0" y1="28" x2="0" y2="228">%s</linearGradient>\n' % (name, stops)


def glow(what, near, far):
    return '<g filter="url(#far)" opacity="%g">%s</g><g filter="url(#near)" opacity="%g">%s</g>%s\n' % (far, what, near, what, what)


def icon():
    whole = 'x="0" y="0" width="256" height="256"'
    blur = "".join('<filter id="%s" filterUnits="userSpaceOnUse" %s><feGaussianBlur stdDeviation="%g"/></filter>\n' % (n, whole, s)
                   for n, s in (("near", 2.4), ("far", 8), ("cloud", 22)))
    dots = "".join('<circle cx="%d" cy="%d" r="9"/>' % (128 + STEP * x, 128 + STEP * y) for x, y in DOTS)
    sign = ('<path d="M102.2 102.3L128.3 126L102.2 149.7" stroke="#fff"/><path d="M137.2 149.4H155.8" stroke="#ffcf5c"/>')
    clouds = "".join('<ellipse cx="%d" cy="%d" rx="%d" ry="%d" fill="%s" opacity="%g"/>' % c for c in CLOUDS)
    return f'''<?xml version="1.0" encoding="UTF-8"?>
<!-- Drawn by tools/icon.py -->
<svg xmlns="http://www.w3.org/2000/svg" width="256" height="256" viewBox="0 0 256 256">
<title>Vaanam</title>
<defs>
<radialGradient id="night" gradientUnits="userSpaceOnUse" cx="128" cy="128" r="152"><stop offset="0" stop-color="#34190a"/><stop offset=".55" stop-color="#1b0c05"/><stop offset="1" stop-color="#080302"/></radialGradient>
<linearGradient id="rim" x1="0" y1="0" x2="0" y2="1"><stop offset="0" stop-color="#fff" stop-opacity=".38"/><stop offset=".5" stop-color="#fff" stop-opacity=".08"/><stop offset="1" stop-color="#fff" stop-opacity=".16"/></linearGradient>
{gradient("amber", AMBER)}{gradient("light", [white(c, .75) for c in AMBER])}{blur}<clipPath id="tile"><rect x="16" y="16" width="224" height="224" rx="52"/></clipPath>
<path id="line" d="{loops()}"/>
<path id="over" d="{over(WIDTH + 2 * GAP + 2)}"/>
<path id="open" d="{over(WIDTH + 2 * GAP)}" stroke-width="{WIDTH + 2 * GAP}"/>
<mask id="under" maskUnits="userSpaceOnUse" {whole}><rect width="256" height="256" fill="#fff"/><use href="#open" stroke="#000"/></mask>
<mask id="gap" maskUnits="userSpaceOnUse" {whole}><use href="#open" stroke="#fff"/></mask>
</defs>
<rect x="16" y="16" width="224" height="224" rx="52" fill="url(#night)"/>
<g clip-path="url(#tile)">
<g filter="url(#cloud)">{clouds}</g>
<g fill="none" stroke="url(#amber)" stroke-width="{WIDTH}">
<use href="#line" filter="url(#far)" opacity=".95"/><use href="#line" filter="url(#near)" opacity=".8"/>
<use href="#line" stroke="#1c0a02" stroke-opacity=".55" stroke-width="{WIDTH - .3:g}" mask="url(#gap)"/>
<g mask="url(#under)"><use href="#line"/><use href="#line" stroke="url(#light)" stroke-width="2.6"/></g>
<use href="#over"/><use href="#over" stroke="url(#light)" stroke-width="2.6"/>
</g>
<g fill="#fff6dc">{glow(dots, .9, 0)}</g>
<g fill="none" stroke-width="16" stroke-linecap="round" stroke-linejoin="round">{glow(sign, .7, .9)}</g>
</g>
<rect x="17" y="17" width="222" height="222" rx="51" fill="none" stroke="url(#rim)" stroke-width="2"/>
</svg>
'''


def png(svg, size, margin=0):
    """margin: empty room around the picture, in its own units."""
    import gi
    gi.require_version("Rsvg", "2.0")
    from gi.repository import Rsvg
    box = 'width="%d" height="%d" viewBox="%d %d %d %d"' % (size, size, -margin, -margin, 256 + 2 * margin, 256 + 2 * margin)
    svg = svg.replace('width="256" height="256" viewBox="0 0 256 256"', box, 1)
    ok, data = Rsvg.Handle.new_from_data(svg.encode()).get_pixbuf().save_to_bufferv("png", [], [])
    assert ok
    return bytes(data)


def icns(svg):
    """The icon file of macOS: PNG pictures one after the other. A tile on the Mac has more room around it."""
    out = b""
    for kind, size in ((b"ic11", 32), (b"ic12", 64), (b"ic07", 128), (b"ic13", 256), (b"ic08", 256), (b"ic14", 512), (b"ic09", 512), (b"ic10", 1024)):
        data = png(svg, size, 11)
        out += kind + struct.pack(">I", len(data) + 8) + data
    return b"icns" + struct.pack(">I", len(out) + 8) + out


if __name__ == "__main__":
    picture = icon()
    with open(os.path.join(ROOT, "data", "vaanam.svg"), "w", encoding="utf-8") as f:
        f.write(picture)
    os.makedirs(os.path.join(ROOT, "assets"), exist_ok=True)
    with open(os.path.join(ROOT, "assets", "vaanam.icns"), "wb") as f:
        f.write(icns(picture))
