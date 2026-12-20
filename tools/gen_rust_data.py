#!/usr/bin/env python3
"""Write the data tables the Rust window compiles in, from the Python tables (one source of truth).

    python3 tools/gen_rust_data.py          # rewrite rust/app/data/*.json
    python3 tools/gen_rust_data.py --check  # exit 1 when a file is stale

Run it after a change in vaanam/cmdtable.py, vaanam/keymap.py or vaanam/recipes.py. tools/unit.py runs --check.
"""
import json
import os
import sys

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
sys.path.insert(0, ROOT)
OUT = os.path.join(ROOT, "rust", "app", "data")


def tables():
    from vaanam.cmdtable import COMMANDS
    from vaanam import keymap
    rows = [dict(id=s.id, group=s.group, label=s.label, keys=s.keys, mac_keys=s.mac_keys, note=s.note)
            for s in keymap.SHORTCUTS]
    from vaanam import recipes
    pats = []
    for pat in recipes.PATTERNS:
        d = dict(pat)
        rx = d.get("re")
        d["re"] = rx.pattern if hasattr(rx, "pattern") else rx
        pats.append(d)
    rec = json.dumps({"recipes": recipes.RECIPES, "patterns": pats}, indent=1, ensure_ascii=False) + "\n"
    return {
        "recipes.json": rec,
        "cmdtable.json": json.dumps(COMMANDS, indent=0, sort_keys=True, ensure_ascii=False) + "\n",
        "keymap.json": json.dumps({"groups": list(keymap.GROUPS), "shortcuts": rows},
                                  indent=1, ensure_ascii=False) + "\n",
    }


def main(argv):
    check = "--check" in argv
    stale = []
    for name, text in tables().items():
        path = os.path.join(OUT, name)
        try:
            old = open(path, encoding="utf-8").read()
        except OSError:
            old = None
        if old != text:
            stale.append(name)
            if not check:
                os.makedirs(OUT, exist_ok=True)
                with open(path, "w", encoding="utf-8") as fh:
                    fh.write(text)
    if check:
        print("rust data: " + ("STALE " + ", ".join(stale) if stale else "OK"))
        return 1 if stale else 0
    print("rust data: wrote " + (", ".join(stale) if stale else "nothing (up to date)"))
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
