# Copy mode and search.
o=$(R "$B" --theme aurora --script "wait:1500;keys:echo alpha beta-one;press:Enter;wait:500;act:copy-mode;copy?;copy:k;copy:0;copy:v;copy:e;copy:y;wait:300;clip?;copy?;quit")
chk copy-word-open "$o" "COPYMODE open=true"
chk copy-word-clip "$o" 'CLIP "alpha"'
chk copy-word-closed "$(echo "$o" | grep 'COPYMODE' | tail -1)" "COPYMODE open=false"
o=$(R "$B" --theme aurora --script "wait:1500;act:copy-mode;copy:Esc;copy?;quit")
chk copy-esc "$o" "COPYMODE open=false"
o=$(R "$B" --theme aurora --script "wait:1500;act:copy-mode;copy:j;copy:k;copy:Esc;wait:200;text?;quit")
nochk copy-keys-stay "$o" "jk$"
o=$(R "$B" --theme aurora --script "wait:1500;keys:seq 1 200;press:Enter;wait:500;act:copy-mode;wait:100;copy?;feed:new1\nnew2\nnew3\nnew4\n;wait:400;copy?;quit")
t=$(echo "$o" | grep -o 'top=[0-9]*' | sort -u | wc -l)
chk copy-hold "tops=$t" "tops=1$"
r=$(echo "$o" | grep -o ' row=[0-9]*' | sort -u | wc -l)
chk copy-hold-cursor "rows=$r" "rows=1$"
chk copy-hold-new "$(echo "$o" | grep 'COPYMODE' | tail -1)" "NEW OUTPUT"
o=$(R "$B" --theme aurora --script "wait:1500;feed:\nகோலம் aa 11\n漢字 bbb 22\nxyz cc 33\n;wait:300;act:copy-mode;copy:k;copy:0;copy:ctrl+v;copy:k;copy:k;copy:l;copy?;copy:y;wait:300;clip?;wait:200;quit")
chk copy-block-tamil-sel "$o" "sel=block"
chk copy-block-tamil-clip "$o" 'CLIP "க'
o=$(R "$B" --theme aurora --script "wait:1500;keys:seq 1 300;press:Enter;wait:600;act:copy-mode;copy:g;copy:/;find:^25$;findopt:r;wait:200;find?;press:Enter;wait:200;copy?;copy:Esc;quit")
chk copy-search-status "$o" 'status="1 of 1"'
chk copy-search-cell "$(echo "$o" | grep 'COPYMODE' | tail -1)" 'cell="2"'
o=$(R "$B" --theme aurora --script "wait:1500;feed:needle x\nneedle y\n;wait:300;act:copy-mode;copy:k;copy:0;copy:*;copy?;quit")
chk copy-star "$o" "marks=2,"
o=$(R "$B" --theme aurora --script "wait:1500;feed:needle\nneedle\nneedle\n;wait:300;find:needle;wait:200;find?;press:Up;find?;quit")
chk find-count "$o" 'status="3 of 3"'
chk find-count-up "$o" 'status="2 of 3"'
o=$(R "$B" --theme aurora --script "wait:1500;feed:needle\n;wait:300;find:ne+dle;findopt:r;find?;find:(;find?;quit")
chk find-regex-opts "$o" "opts=r"
last=$(echo "$o" | grep 'FIND' | tail -1)
nochk find-regex-empty "$last" 'status=""'
nochk find-regex-nomatch "$last" 'status="no match"'
o=$(R "$B" --theme aurora --script "wait:1500;feed:cat concat cat\n;wait:300;find:cat;wait:200;find?;findopt:w;find?;quit")
chk find-word "$o" 'status="3 of 3"'
chk find-word-w "$o" 'status="2 of 2"'
o=$(R "$B" --theme aurora --script "wait:1500;feed:needle\n;wait:300;newtab;wait:800;feed:needle\n;wait:300;find:needle;findopt:a;wait:300;find?;press:Up;wait:300;state;quit")
chk find-tabs "$o" 'status="1 of 1, 1 in other tabs"'
chk find-tabs-active "$o" "active=1"
o=$(R "$B" --theme aurora --script "wait:1500;feed:\n$(printf 'a%.0s' $(seq 300))\n;wait:300;act:copy-mode;copy:k;copy:y;wait:300;clip?;wait:200;quit")
chk copy-wrapped "$o" 'CLIP "a\{300\}"'

# Motion keys: H, M, L, PageUp, PageDown, Home, End.
cm_num(){ echo "$1" | grep '^COPYMODE' | sed -n "$2p" | grep -o " $3=[0-9]*" | cut -d= -f2; }
o=$(R "$B" --theme aurora --script "ready;keys:seq 1 300;press:Enter;until:300;ready;act:copy-mode;copy:H;copy?;copy:M;copy?;copy:L;copy?;copy:PageUp;copy?;copy:PageDown;copy?;copy:Home;copy?;copy:End;copy?;copy:Esc;quit")
cm_r1=$(cm_num "$o" 1 row); cm_t1=$(cm_num "$o" 1 top)
cm_r2=$(cm_num "$o" 2 row); cm_r3=$(cm_num "$o" 3 row)
cm_t3=$(cm_num "$o" 3 top); cm_t4=$(cm_num "$o" 4 top); cm_t5=$(cm_num "$o" 5 top)
cm_c6=$(cm_num "$o" 6 col)
chk copy-H "ok=$(( ${cm_r1:-0} == ${cm_t1:-0} ))" "ok=1"
chk copy-L "ok=$(( ${cm_r3:-0} > ${cm_r2:-0} && ${cm_r2:-0} > ${cm_r1:-0} ))" "ok=1"
cm_d1=$(( ${cm_r2:-0} - ${cm_r1:-0} ))
cm_d2=$(( ${cm_r3:-0} - ${cm_r2:-0} ))
cm_dd=$(( cm_d2 - cm_d1 ))
[ "$cm_dd" -lt 0 ] && cm_dd=$(( -cm_dd ))
chk copy-M "ok=$(( cm_dd <= 2 ))" "ok=1"
chk copy-pageup "ok=$(( ${cm_t4:-0} < ${cm_t3:-0} ))" "ok=1"
chk copy-pagedown "ok=$(( ${cm_t5:-0} > ${cm_t4:-0} ))" "ok=1"
chk copy-home "ok=$(( ${cm_c6:-0} == 0 ))" "ok=1"

# Prompt jumps: { goes up, } goes down.
o=$(R "$B" --theme aurora --script "ready;keys:echo aaa;press:Enter;until:aaa;ready;keys:echo bbb;press:Enter;ready;keys:echo ccc;press:Enter;ready;act:copy-mode;copy:{;copy?;copy:{;copy?;copy:};copy?;copy:Esc;quit")
cm_p1=$(cm_num "$o" 1 row); cm_p2=$(cm_num "$o" 2 row); cm_p3=$(cm_num "$o" 3 row)
chk copy-prompt-up "ok=$(( ${cm_p2:-0} < ${cm_p1:-0} ))" "ok=1"
chk copy-prompt-down "ok=$(( ${cm_p3:-0} == ${cm_p1:-0} ))" "ok=1"
