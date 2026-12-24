<svg xmlns="http://www.w3.org/2000/svg" width="512" height="512" viewBox="0 0 512 512">
  <title>Vaanam</title>
  <desc>A kolam in a terminal window: one endless line around its dots, in the colors of the theme. Written by vaanam --omarchy on.</desc>
  <defs>
    <linearGradient id="main" gradientUnits="userSpaceOnUse" x1="120" y1="120" x2="392" y2="392">
      <stop stop-color="{{ icon_main }}"/>
      <stop offset="1" stop-color="{{ icon_main_end }}"/>
    </linearGradient>
    <path id="line" d="M256.0 112.0C279.7 112.0 313.4 131.2 327.2 149.4C341.1 167.7 342.5 202.1 339.1 221.6C335.8 241.0 316.4 256.1 306.8 266.1C297.2 276.1 288.2 274.7 281.5 281.5C274.7 288.2 276.1 297.2 266.1 306.8C256.1 316.4 241.0 335.8 221.6 339.1C202.1 342.5 167.7 341.1 149.4 327.2C131.2 313.4 112.0 279.7 112.0 256.0C112.0 232.3 131.2 198.6 149.4 184.8C167.7 170.9 202.1 169.5 221.6 172.9C241.0 176.2 256.1 195.6 266.1 205.2C276.1 214.8 274.7 223.8 281.5 230.5C288.2 237.3 297.2 235.9 306.8 245.9C316.4 255.9 335.8 271.0 339.1 290.4C342.5 309.9 341.1 344.3 327.2 362.6C313.4 380.8 279.7 400.0 256.0 400.0C232.3 400.0 198.6 380.8 184.8 362.6C170.9 344.3 169.5 309.9 172.9 290.4C176.2 271.0 195.6 255.9 205.2 245.9C214.8 235.9 223.8 237.3 230.5 230.5C237.3 223.8 235.9 214.8 245.9 205.2C255.9 195.6 271.0 176.2 290.4 172.9C309.9 169.5 344.3 170.9 362.6 184.8C380.8 198.6 400.0 232.3 400.0 256.0C400.0 279.7 380.8 313.4 362.6 327.2C344.3 341.1 309.9 342.5 290.4 339.1C271.0 335.8 255.9 316.4 245.9 306.8C235.9 297.2 237.3 288.2 230.5 281.5C223.8 274.7 214.8 276.1 205.2 266.1C195.6 256.1 176.2 241.0 172.9 221.6C169.5 202.1 170.9 167.7 184.8 149.4C198.6 131.2 232.3 112.0 256.0 112.0Z"/>
    <g id="dots"><circle cx="256.0" cy="136.0" r="9"/><circle cx="376.0" cy="256.0" r="9"/><circle cx="256.0" cy="376.0" r="9"/><circle cx="136.0" cy="256.0" r="9"/><circle cx="256" cy="256" r="9"/></g>
  </defs>
  <g transform="translate(256 256) scale(1.2) translate(-256 -256)">
    <rect x="84" y="92" width="344" height="344" rx="26" fill="{{ icon_shadow }}"/>
    <rect x="84" y="84" width="344" height="344" rx="26" fill="{{ icon_body }}" stroke="{{ icon_edge }}" stroke-width="3"/>
    <use href="#line" y="7" fill="none" stroke="{{ icon_shadow }}" stroke-width="16"/>
    <use href="#line" fill="none" stroke="url(#main)" stroke-width="16"/>
    <use href="#dots" fill="{{ icon_mark }}"/>
  </g>
</svg>
