import type { ComposeCanvasCommand } from '../../../../../types/v200/compose-dsl';

const beacons = [[0.13, 0.32], [0.38, 0.14], [0.81, 0.61], [0.68, 0.28], [0.24, 0.73]];

/** Draws a stable night landscape in the requested aspect, keeping stars round on portrait jobs. */
export function nightSky(ratio: number): string {
  const width = Math.min(240, 140 * ratio), height = width / ratio;
  const stars: string[] = [];
  let seed = 71;
  /** Repeats the same star positions when a chat message returns to the viewport. */
  function sample(): number {
    seed = seed * 16807 % 2147483647;
    return seed / 2147483647;
  }
  for (let index = 0; index < width * height / 160; index++) {
    const horizontal = sample() * width, vertical = sample() * height * 0.89;
    const distance = Math.hypot((horizontal - width / 2) / 40, (vertical - height / 2) / 19);
    const opacity = Math.min(1, distance * distance) * (0.24 + sample() * 0.68);
    stars.push(`<circle cx="${horizontal.toFixed(1)}" cy="${vertical.toFixed(1)}" r="${(0.26 + sample() ** 3 * 0.56).toFixed(2)}" opacity="${opacity.toFixed(2)}"/>`);
  }
  for (const [horizontal, vertical] of beacons) {
    stars.push(`<g transform="translate(${horizontal * width} ${vertical * height})"><circle r="7" fill="url(#halo)"/><path d="M0 -3 Q.2 -.2 2.5 0 Q.2 .2 0 3 Q-.2 .2 -2.5 0 Q-.2 -.2 0 -3"/></g>`);
  }
  return `<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 ${width} ${height}">
    <defs>
      <linearGradient id="sky" x2="0" y2="1"><stop stop-color="#090F25"/><stop offset=".55" stop-color="#192C50"/><stop offset=".85" stop-color="#3C5681"/><stop offset="1" stop-color="#8690B0"/></linearGradient>
      <radialGradient id="halo"><stop stop-color="#A4D8FF" stop-opacity=".55"/><stop offset="1" stop-color="#82ADFF" stop-opacity="0"/></radialGradient>
      <linearGradient id="trail" x2="1" y2="0"><stop stop-color="#D2EDFF"/><stop offset="1" stop-color="#8EBEFF" stop-opacity="0"/></linearGradient>
    </defs>
    <rect width="${width}" height="${height}" fill="url(#sky)"/>
    <g fill="#E2F0FF">${stars.join('')}</g>
    <g transform="translate(${width * 0.68} ${height * 0.28}) scale(${Math.min(width / 200, height / 120)})">
      <path d="M0 -.52 L47 -22 L0 .52 Z" fill="url(#trail)"/>
    </g>
    <g transform="scale(${width / 240} ${height / 140})">
      <path fill="#283B60" d="M0 112 L25 118 42 113 53 115 65 109 72 112 86 106 91 110 96 109 117 120 128 117 138 119 152 113 157 114 179 103 192 110 198 109 216 115 240 108 V140 H0Z"/>
      <path fill="#101D39" d="M0 101 L17 109 24 108 48 119 57 118 74 122 86 120 118 129 140 126 163 128 181 122 195 121 215 111 222 112 240 100 V140 H0Z"/>
    </g>
  </svg>`;
}

/** Updates only five pinpoints; the host retains the illustrated background between ticks. */
export function twinkles(elapsed: number): ComposeCanvasCommand[] {
  return beacons.map(([horizontal, vertical], index) => ({
    type: 'Circle', cx: { unit: 'fraction', value: horizontal }, cy: { unit: 'fraction', value: vertical },
    radius: 0.86 + 0.56 * Math.cos(elapsed / 860 + index * 2.4), color: '#FFFFFF',
  }));
}
