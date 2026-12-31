"""Score, table, JSON line and compare for termscore. Pure functions, no terminal, no files."""

import datetime
import json
import os
import statistics
import unicodedata


STATUSES = ("pass", "fail", "not-supported", "not-measured")
# bad to good
WORST_ORDER = ("fail", "not-supported", "not-measured", "pass")
MARKS = {
    "pass": "pass",
    "fail": "FAIL",
    "not-supported": "none",
    "not-measured": " -- ",
}


def _clean(text):
    """Untrusted terminal text: control characters become '?'."""
    out = []
    for ch in str(text):
        if ch in "\n\r\t" or unicodedata.category(ch) == "Cc":
            out.append("?")
        else:
            out.append(ch)
    return "".join(out)


def cells(text):
    """Display width of text in terminal cells."""
    w = 0
    for ch in text:
        if unicodedata.combining(ch):
            continue
        cat = unicodedata.category(ch)
        if cat in ("Mn", "Me", "Cf"):
            continue
        if unicodedata.east_asian_width(ch) in ("W", "F"):
            w += 2
        else:
            w += 1
    return w


def _cut(text, width):
    """Cut text to at most width cells."""
    if width <= 0:
        return ""
    out = []
    w = 0
    for ch in text:
        if unicodedata.combining(ch):
            out.append(ch)
            continue
        cat = unicodedata.category(ch)
        if cat in ("Mn", "Me", "Cf"):
            out.append(ch)
            continue
        cw = 2 if unicodedata.east_asian_width(ch) in ("W", "F") else 1
        if w + cw > width:
            break
        out.append(ch)
        w += cw
    return "".join(out)


def _pad(text, width):
    return text + " " * max(0, width - cells(text))


def _sig3(value):
    """Round to 3 significant digits."""
    try:
        v = float(value)
    except (TypeError, ValueError):
        return None
    if v == 0.0:
        return 0.0
    return float("%.3g" % v)


def _fmt(value):
    if value is None:
        return "?"
    if isinstance(value, float) and value.is_integer():
        return str(int(value))
    return str(value)


def count(rows):
    """Count statuses and the percentage of counted rows that passed."""
    p = f = ns = nm = 0
    for r in rows:
        st = r.get("status")
        if st == "pass":
            p += 1
        elif st == "fail":
            f += 1
        elif st == "not-supported":
            ns += 1
        elif st == "not-measured":
            nm += 1
    denom = p + f + ns
    pct = round(100.0 * p / denom, 1) if denom else 0.0
    return {
        "pass": p,
        "fail": f,
        "not_supported": ns,
        "not_measured": nm,
        "percent": pct,
    }


def number(samples, unit):
    """A number dict from samples; None when there are no samples."""
    if not samples:
        return None
    vals = [float(s) for s in samples]
    med = statistics.median(vals)
    return {
        "value": _sig3(med),
        "unit": unit,
        "samples": [round(v, 3) for v in vals],
    }


def _row_dict(r):
    return {
        "id": r.get("id", ""),
        "group": r.get("group", ""),
        "title": r.get("title", ""),
        "status": r.get("status", "not-measured"),
        "raw": r.get("raw", ""),
    }


def result(terminal, term_version, size, rows, fact_rows, numbers, runs=1,
           unstable=(), date=None):
    """Build the one JSON object of the contract."""
    if date is None:
        date = datetime.date.today().isoformat()
    rows = [_row_dict(r) for r in rows]
    fact_rows = [_row_dict(r) for r in fact_rows]
    nums = {}
    for name, n in (numbers or {}).items():
        if n is None:
            continue
        nums[name] = n
    total = count(rows + fact_rows)
    try:
        load = round(os.getloadavg()[0] / (os.cpu_count() or 1), 2)
    except OSError:
        load = None
    return {
        "tool": "termscore",
        "version": 1,
        "terminal": terminal,
        "term_version": term_version,
        "size": [int(size[0]), int(size[1])],
        "date": date,
        "runs": int(runs),
        "load": load,
        "total": total,
        "protocol": count(rows),
        "facts": count(fact_rows),
        "rows": rows,
        "fact_rows": fact_rows,
        "numbers": nums,
        "unstable": list(unstable),
    }


def _merge_rows(lists):
    """Merge row lists of several runs. Returns (rows, unstable_ids)."""
    order = []
    seen = {}
    for rows in lists:
        for r in rows:
            rid = r.get("id")
            if rid not in seen:
                seen[rid] = []
                order.append(rid)
            seen[rid].append(r)
    out = []
    unstable = []
    for rid in order:
        variants = seen[rid]
        statuses = [v.get("status") for v in variants]
        first = variants[0]
        if all(s == statuses[0] for s in statuses):
            status = statuses[0]
            raw = first.get("raw", "")
        else:
            status = min(statuses, key=lambda s: WORST_ORDER.index(s)
                         if s in WORST_ORDER else 0)
            raw = "unstable: " + ", ".join(str(s) for s in statuses)
            unstable.append(rid)
        out.append({
            "id": rid,
            "group": first.get("group", ""),
            "title": first.get("title", ""),
            "status": status,
            "raw": raw,
        })
    return out, unstable


def merge(results):
    """Merge several runs of the same terminal."""
    results = list(results)
    if not results:
        return {}
    first = results[0]
    rows, u1 = _merge_rows([r.get("rows", []) for r in results])
    fact_rows, u2 = _merge_rows([r.get("fact_rows", []) for r in results])
    unstable = u1 + [u for u in u2 if u not in u1]

    names = []
    for r in results:
        for name in (r.get("numbers") or {}):
            if name not in names:
                names.append(name)
    numbers = {}
    for name in names:
        samples = []
        values = []
        unit = ""
        for r in results:
            n = (r.get("numbers") or {}).get(name)
            if not n:
                continue
            if not unit:
                unit = n.get("unit", "")
            samples.extend(n.get("samples") or [])
            v = n.get("value")
            if v is not None:
                values.append(float(v))
        if not values:
            continue
        entry = {
            "value": _sig3(statistics.median(values)),
            "unit": unit,
            "samples": [round(float(s), 3) for s in samples],
            "min": _sig3(min(values)),
            "max": _sig3(max(values)),
        }
        numbers[name] = entry

    loads = [r.get("load") for r in results if r.get("load") is not None]
    load = max(loads) if loads else None

    date = first.get("date") or datetime.date.today().isoformat()
    merged = result(
        first.get("terminal", ""),
        first.get("term_version", ""),
        first.get("size", [80, 24]),
        rows,
        fact_rows,
        numbers,
        runs=len(results),
        unstable=unstable,
        date=date,
    )
    merged["load"] = load
    return merged


def _group_blocks(rows, width):
    """Render rows grouped by group. Returns list of lines."""
    lines = []
    groups = []
    by_group = {}
    for r in rows:
        g = r.get("group", "")
        if g not in by_group:
            by_group[g] = []
            groups.append(g)
        by_group[g].append(r)
    title_w = 0
    for r in rows:
        title_w = max(title_w, cells(_clean(r.get("title", ""))))
    title_w = min(title_w, max(10, width // 3))
    for g in groups:
        grp = by_group[g]
        passed = sum(1 for r in grp if r.get("status") == "pass")
        counted = sum(1 for r in grp
                      if r.get("status") in ("pass", "fail", "not-supported"))
        lines.append("%s  %d/%d" % (_clean(g), passed, counted))
        for r in grp:
            mark = MARKS.get(r.get("status"), " -- ")
            title = _cut(_clean(r.get("title", "")), title_w)
            prefix = "%s %s  " % (mark, _pad(title, title_w))
            raw_w = max(0, width - cells(prefix))
            raw = _cut(_clean(r.get("raw", "")), raw_w)
            lines.append(prefix + raw)
    return lines


def _total_line(res):
    t = res.get("total") or {}
    return "TOTAL %.1f %%  (%d pass, %d fail, %d not supported, %d not measured)" % (
        t.get("percent", 0.0),
        t.get("pass", 0),
        t.get("fail", 0),
        t.get("not_supported", 0),
        t.get("not_measured", 0),
    )


def table(res, width=110):
    """The readable text of a result."""
    size = res.get("size") or [0, 0]
    tv = res.get("term_version", "")
    if tv:
        head = "TERMSCORE %s (%s) %dx%d" % (
            res.get("terminal", ""), tv, size[0], size[1])
    else:
        head = "TERMSCORE %s %dx%d" % (res.get("terminal", ""), size[0], size[1])
    lines = [head, ""]
    lines.append("ASKED BY ESCAPE CODES")
    lines.extend(_group_blocks(res.get("rows") or [], width))
    fact_rows = res.get("fact_rows") or []
    if fact_rows:
        lines.append("")
        lines.append("PROVED FROM OUTSIDE")
        lines.extend(_group_blocks(fact_rows, width))
    numbers = res.get("numbers") or {}
    if numbers:
        lines.append("")
        load = res.get("load")
        if load is None:
            lines.append("NUMBERS")
        elif load > 1.0:
            lines.append("NUMBERS (load per core %.2f: the computer was busy, times are too long)" % load)
        else:
            lines.append("NUMBERS (load per core %.2f)" % load)
        for name, n in numbers.items():
            if not n:
                continue
            val = n.get("value")
            unit = n.get("unit", "")
            line = "%s  %s %s" % (name, _fmt(val), unit)
            if "min" in n and "max" in n:
                line += "  %s..%s" % (_fmt(n["min"]), _fmt(n["max"]))
            lines.append(line.rstrip())
    lines.append("")
    lines.append(_total_line(res))
    unstable = res.get("unstable") or []
    if unstable:
        lines.append("UNSTABLE " + ", ".join(str(u) for u in unstable))
    return "\n".join(lines)


def json_line(res):
    """One line of JSON, ASCII only, no spaces."""
    return json.dumps(res, ensure_ascii=True, separators=(",", ":"))


def _all_rows(res):
    out = {}
    for r in (res.get("rows") or []) + (res.get("fact_rows") or []):
        rid = r.get("id")
        if rid is not None and rid not in out:
            out[rid] = r
    return out


def _change_tag(name, old, new):
    """SLOWER/FASTER/BIGGER/SMALLER when changed by more than 25 percent."""
    if name.endswith("_pct"):
        if new > old * 1.25 and new > old + 0.5:
            return " SLOWER"
        if old > new * 1.25 and old > new + 0.5:
            return " FASTER"
        return ""
    if old == 0:
        if new == 0:
            return ""
        changed = True
    else:
        changed = abs(new - old) / abs(old) > 0.25
    if not changed:
        return ""
    if name.endswith("_mbs"):
        return " FASTER" if new > old else " SLOWER"
    if name.endswith("_ms"):
        return " FASTER" if new < old else " SLOWER"
    if name.endswith("_mb"):
        return " BIGGER" if new > old else " SMALLER"
    return ""


def compare(old, new):
    """What was won, what was lost. Returns (text, lost_ids)."""
    old_rows = _all_rows(old)
    new_rows = _all_rows(new)
    lines = []
    lines.append("OLD " + _total_line(old))
    lines.append("NEW " + _total_line(new))

    for rid, r in new_rows.items():
        o = old_rows.get(rid)
        if r.get("status") == "pass" and (o is None or o.get("status") != "pass"):
            lines.append("WON %s %s" % (rid, _clean(r.get("title", ""))))

    lost = []
    parts = new.get("parts")
    no_facts = "parts" in new and "facts" not in (parts or ())
    for rid, o in old_rows.items():
        if o.get("status") != "pass":
            continue
        r = new_rows.get(rid)
        if r is None or r.get("status") == "not-measured":
            lines.append("NOT MEASURED %s %s: not measured now" % (
                rid, _clean(o.get("title", ""))))
        elif r.get("status") != "pass":
            if no_facts and str(o.get("raw", "")).startswith("seen from outside: "):
                lines.append("NOT MEASURED %s %s: not measured now" % (
                    rid, _clean(o.get("title", ""))))
            else:
                lost.append(rid)
                lines.append("LOST %s %s: %s" % (
                    rid, _clean(o.get("title", "")), _clean(r.get("raw", ""))))

    on = old.get("numbers") or {}
    nn = new.get("numbers") or {}
    old_load = old.get("load")
    new_load = new.get("load")
    old_load = 0.0 if old_load is None else float(old_load)
    new_load = 0.0 if new_load is None else float(new_load)
    if old_load > 1.0 or new_load > 1.0:
        lines.append("NUMBERS NOT COMPARED: the computer was busy (load per core %.2f, %.2f)" % (
            old_load, new_load))
    else:
        for name, o in on.items():
            if name not in nn:
                continue
            ov = o.get("value") if o else None
            nv = nn[name].get("value") if nn[name] else None
            if ov is None or nv is None:
                continue
            unit = nn[name].get("unit") or o.get("unit") or ""
            tag = _change_tag(name, float(ov), float(nv))
            lines.append("%s %s -> %s %s%s" % (
                name, _fmt(ov), _fmt(nv), unit, tag))

    return "\n".join(lines), lost
