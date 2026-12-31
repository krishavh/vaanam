# The map at the right edge must stay narrow: stretched, it takes every click of the pane.
MP_o=$(R "$B" --theme aurora --script "ready;keys:seq 500;press:Enter;wait:900;sticky?;quit")
chk map-narrow "$MP_o" "map=1[0-9]$"
