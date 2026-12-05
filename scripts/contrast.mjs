import { PREMIUM_BORDER, PREMIUM_COLORS, PREMIUM_FILL, PREMIUM_GREY } from '../packages/art/src/premium.ts';
import { PLATE_COLORS } from '../packages/art/src/badge.ts';
import { INSTALL_COLORS } from '../packages/art/src/install-window.ts';
const hex = h => h.replace('#','').match(/../g).map(x => parseInt(x,16)/255);
const lin = c => c <= 0.03928 ? c/12.92 : ((c+0.055)/1.055)**2.4;
const L = h => { const [r,g,b] = hex(h).map(lin); return 0.2126*r + 0.7152*g + 0.0722*b; };
const cr = (a,b) => { const [x,y] = [L(a),L(b)].sort((m,n)=>n-m); return (x+0.05)/(y+0.05); };
const themes = {
  light: { paper:'#F5F0E6', raised:'#FBF8F1', sunken:'#ECE5D6', ink:'#1D1A16', muted:'#5B5246', faint:'#6A6053', rule:'#D8CDB9', live:'#C4331B', mark:'#F2D257', sepia:'#87663F', moss:'#55703D', slate:'#4C5B63', ember:'#C06A1A' },
  dark:  { paper:'#171512', raised:'#211E19', sunken:'#100E0C', ink:'#F2EADB', muted:'#B9AE9B', faint:'#968B79', rule:'#3A342B', live:'#FF5F45', mark:'#E4C24E', sepia:'#C9A06C', moss:'#97B27D', slate:'#9DAEB7', ember:'#C86D1E' },
};
let failed = 0;
for (const [name,t] of Object.entries(themes)) {
  console.log(`== ${name}`);
  const rows = [
    ['ink on paper', t.ink, t.paper, 4.5], ['ink on raised', t.ink, t.raised, 4.5], ['ink on sunken', t.ink, t.sunken, 4.5],
    ['muted on paper', t.muted, t.paper, 4.5], ['muted on raised', t.muted, t.raised, 4.5], ['muted on sunken', t.muted, t.sunken, 4.5],
    ['faint on paper', t.faint, t.paper, 4.5], ['faint on sunken', t.faint, t.sunken, 4.5],
    ['live vs paper (graphic)', t.live, t.paper, 3], ['live vs raised (graphic)', t.live, t.raised, 3],
    ['ink(light) on mark', themes.light.ink, t.mark, 4.5], ['mark vs paper (graphic)', t.mark, t.paper, 1],
    ['sepia vs paper (graphic)', t.sepia, t.paper, 3], ['moss vs paper (graphic)', t.moss, t.paper, 3], ['slate vs paper (graphic)', t.slate, t.paper, 3],
    // Where-it-runs markers on cards: moss (runs-local) and slate (runs-cloud) as tone 2.
    ['moss vs raised (graphic)', t.moss, t.raised, 3], ['slate vs raised (graphic)', t.slate, t.raised, 3],
    ['rule vs paper', t.rule, t.paper, 1],
    // Connection marks: an ember tone 2 fill with knocked-out shapes, outlined in ink.
    ['ember vs paper (graphic)', t.ember, t.paper, 3], ['ember vs raised (graphic)', t.ember, t.raised, 3],
    ['ink outline on ember fill (graphic)', t.ink, t.ember, 3],
  ];
  for (const [label,a,b,min] of rows) { const r = cr(a,b); if (r < min) failed++; console.log(`${(r>=min?'ok  ':'FAIL')} ${r.toFixed(2).padStart(6)}  (min ${min})  ${label}`); }
}
// The FLOWSHIP PREMIUM logo (docs/design/premium-logo.md): rainbow letters on their dark fill in both
// themes, and variant C's grey step on the plate's face.
console.log('== premium logo');
const premiumRows = [
  ...PREMIUM_COLORS.map((c, i) => [`premium letter ${i + 1} on the fill`, c, PREMIUM_FILL, 4.5]),
  ['premium grey (day) on the day plate', PREMIUM_GREY.day, PLATE_COLORS.day.face, 4.5],
  ['premium grey (dusk) on the dusk plate', PREMIUM_GREY.dusk, PLATE_COLORS.dusk.face, 4.5],
  // The dark plate's and strip's border, against the fill and every surface they sit on, by day and at dusk.
  ['premium border on the fill', PREMIUM_BORDER, PREMIUM_FILL, 3],
  ...Object.entries(themes).flatMap(([name, t]) => [
    [`premium border on paper (${name})`, PREMIUM_BORDER, t.paper, 3],
    [`premium border on raised (${name})`, PREMIUM_BORDER, t.raised, 3],
    [`premium border on sunken (${name})`, PREMIUM_BORDER, t.sunken, 3],
  ]),
  ['premium border on the day badge face', PREMIUM_BORDER, PLATE_COLORS.day.face, 3],
  ['premium border on the dusk badge face', PREMIUM_BORDER, PLATE_COLORS.dusk.face, 3],
];
for (const [label,a,b,min] of premiumRows) { const r = cr(a,b); if (r < min) failed++; console.log(`${(r>=min?'ok  ':'FAIL')} ${r.toFixed(2).padStart(6)}  (min ${min})  ${label}`); }
// The install window (docs/design/install-window.md): Finder writes the two icon names in black or in
// white depending on the system, over the grey plate; both must read. The art's own ink and plates must show on the page.
console.log('== install window');
const installRows = [
  ['Finder black name on the plate', '#000000', INSTALL_COLORS.plate, 4.5],
  ['Finder white name on the plate', '#FFFFFF', INSTALL_COLORS.plate, 4.5],
  ['ink text on the page', INSTALL_COLORS.ink, INSTALL_COLORS.page, 4.5],
  ['plate vs page (graphic)', INSTALL_COLORS.plate, INSTALL_COLORS.page, 3],
  ['plate border (ink) vs plate (graphic)', INSTALL_COLORS.ink, INSTALL_COLORS.plate, 3],
  ['arrow shadow vs page (graphic)', INSTALL_COLORS.waveMid, INSTALL_COLORS.page, 1.5],
];
for (const [label,a,b,min] of installRows) { const r = cr(a,b); if (r < min) failed++; console.log(`${(r>=min?'ok  ':'FAIL')} ${r.toFixed(2).padStart(6)}  (min ${min})  ${label}`); }
// Exit non-zero if any required pair fails, so CI can guard the palette.
if (failed) process.exitCode = 1;
