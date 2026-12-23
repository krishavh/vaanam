#!/usr/bin/env python3
"""Tests for tools/dsedit.py loose_match. No request is started: dsedit reads args only in main."""
import importlib.util
import os

_spec = importlib.util.spec_from_file_location(
    "dsedit", os.path.join(os.path.dirname(os.path.abspath(__file__)), "dsedit.py"))
_dsedit = importlib.util.module_from_spec(_spec)
_spec.loader.exec_module(_dsedit)
loose_match = _dsedit.loose_match


def test_exact_match_still_wins():
    cur = "a1\nb1\n"
    s = "a1\nb1"
    r = "a1\nc1"
    got = loose_match(cur, s, r)
    assert got is not None
    exact, repl = got
    assert exact == "a1\nb1"
    assert repl == "a1\nc1"


def test_indent_4_deeper_in_file():
    cur = "    if x {\n        y();\n    }\nz\n"
    s = "if x {\n    y();\n}"
    r = "if x {\n    q();\n}"
    got = loose_match(cur, s, r)
    assert got is not None
    exact, repl = got
    assert exact == "    if x {\n        y();\n    }"
    assert repl == "    if x {\n        q();\n    }"


def test_indent_4_less():
    cur = "a:\n  b\n  c\n"
    s = "      b\n      c"
    r = "      b\n      d"
    got = loose_match(cur, s, r)
    assert got is not None
    exact, repl = got
    assert exact == "  b\n  c"
    assert repl == "  b\n  d"


def test_two_possible_places_none():
    cur = "def f():\n    return 1\n\ndef f():\n    return 1\n"
    s = "def f():\n    return 1"
    r = "def f():\n    return 2"
    assert loose_match(cur, s, r) is None


def test_mixed_difference_none():
    cur = "def f():\n        return 1\n"
    s = "def f():\n    return 1"
    r = "def f():\n    return 2"
    # second line has 8 spaces in file vs 4 in search (diff 4), first has 0 vs 0 (diff 0)
    # make first line indented differently in search to force mixed diff
    s2 = "    def f():\n    return 1"
    assert loose_match(cur, s2, r) is None


def test_one_short_line_none():
    cur = "x = 1\n"
    s = "x = 1"
    r = "x = 2"
    assert loose_match(cur, s, r) is None


def test_blank_line_at_end_of_search():
    cur = "def f():\n    return 1\n"
    s = "def f():\n    return 1\n\n"
    r = "def f():\n    return 2"
    got = loose_match(cur, s, r)
    assert got is not None
    exact, repl = got
    assert exact == "def f():\n    return 1"
    assert repl == "def f():\n    return 2"


if __name__ == "__main__":
    n = 0
    for name in sorted(dir()):
        if name.startswith("test_") and callable(globals()[name]):
            globals()[name]()
            n += 1
    print("OK", n)
