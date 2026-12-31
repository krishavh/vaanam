# Termscore: no row that passed in the saved score may be lost. The full run: docs/TESTING.md.
TSC_OUT=$(mktemp -d)
/usr/bin/python3 -B "$REPO/tools/termscore.py" --drive "$REPO/tools/termscore/vaanam.json" --runs 1 --only inside,cells --out "$TSC_OUT/now.json" >"$TSC_OUT/log" 2>&1
TSC_CMP=$(/usr/bin/python3 -B "$REPO/tools/termscore.py" --compare "$REPO/tools/termscore/baseline.json" "$TSC_OUT/now.json" 2>&1)
chk termscore-ran "$TSC_CMP" "NEW TOTAL [1-9]"
nochk termscore-lost "$TSC_CMP" "^LOST "
rm -rf "$TSC_OUT"
