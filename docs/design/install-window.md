# The install window

The window a person sees when they open the downloaded FlowShip disk image on a Mac. FlowShip is on the left, the Applications folder on the right, a branded pixel background tells them to drag one onto the other. The art is code (`packages/art/src/install-window.ts`), so it can be regenerated and tested. Finder draws the two icons and their names on top of it.

## What it shows

- **The FlowShip badge** at the top: the real `drawBadge('lg', 'day', 'FLOWSHIP')` (the ship with its sails and the name on the bordered plate), drawn by the same code as everywhere else. Its plate pixels are 4 points, exactly one art pixel. Its face is centered across the window on whole art pixels, 8 points from the top; the badge keeps its own greys, and its ship has 2 point detail.
- One line under it in the same pixel font: **DRAG FLOWSHIP TO APPLICATIONS** (art rows 29 to 35, y 116 to 144; the font is capitals only; words are set 3 art pixels apart so the line leaves 20 points at each side).
- A chunky arrow between the two icon spots: a 16 point tall shaft and a stepped head, ink with a one pixel grey shadow, centered on the icons' middle line and on the gap between them.
- A plain grey plate under each icon where Finder writes the name.
- A calm pixel sea along the bottom edge (the logo's water, in greys).

Monochrome: five greys for the art, and the badge's own greys. No brand colors, no logo of another company.

| Name | Hex | Used for |
|---|---|---|
| page | `#EDEDED` | the ground, and the two icon spots (left clear) |
| waveLight | `#D6D6D6` | the water |
| waveMid | `#A3A3A3` | water crests, the name's and the arrow's shadow |
| plate | `#767676` | the area behind the two names |
| ink | `#1F1F1F` | the name, the line, the arrow, the plate borders |

## Sizes and the two spots

Everything below is in points (the window's own units).

| Thing | Value |
|---|---|
| Window size | 660 wide by 400 tall |
| Icon size | 128 by 128 |
| App icon center | (180, 220), so the icon covers x 116 to 244, y 156 to 284 |
| Applications folder center | (480, 220), so it covers x 416 to 544, y 156 to 284 |
| Name area under the app icon | x 100 to 260, y 292 to 332 (160 by 40, 8 below the icon) |
| Name area under the folder | x 400 to 560, y 292 to 332 |
| Art pixel | 4 points: 4 device pixels at 1x, 8 at 2x (a 165 by 100 art grid) |

The icon spots are the page grey and nothing else. Nothing is drawn within 8 points of them except the name plates (a 4 point ink border and a 4 point shadow around each name area, which sit under the icon on purpose). The text and the name come well above the icons (the line ends at y 144, the icons start at y 156).

**Why the names sit on grey.** Finder writes the names in black or in white depending on the system. The plate is `#767676`, the one grey that reads against both: black on it is 4.62:1 and white on it is 4.54:1 (`scripts/contrast.mjs`, section "install window", minimum 4.5).

## Files

| File | Size | What |
|---|---|---|
| `apps/desktop/src-tauri/dmg/background.png` | 660 by 400 | the 1x image |
| `apps/desktop/src-tauri/dmg/background@2x.png` | 1320 by 800 | the same art, every pixel doubled exactly |

Both are opaque 8 bit RGBA PNGs with no resolution metadata.

## For the bundle settings (builder-updates)

In `apps/desktop/src-tauri/tauri.conf.json`, `bundle.macOS.dmg`:

```json
"dmg": {
  "background": "dmg/background.png",
  "windowSize": { "width": 660, "height": 400 },
  "appPosition": { "x": 180, "y": 220 },
  "applicationFolderPosition": { "x": 480, "y": 220 }
}
```

The positions are the centers of the icons. The bundler takes one background file. For a sharp window on a Retina screen, build a two resolution image from the pair on a Mac and point `background` at it: `tiffutil -cathidpicheck background.png background@2x.png -out background.tiff` (the tool keeps the 2x image as the 144 dpi version). If the pair is not combined, use `background.png`.

## Regenerate

```
node packages/art/scripts/install-window.mjs      # or: pnpm --filter @flowship/art install-window
```

It writes both PNGs above and the review sheet `packages/art/preview/install-window.png` (gitignored): the window at 1x and 2x with stand-in squares where Finder draws the two icons and, in the plates, stand-in names in black and in white.

## Tests

`packages/art/test/install-window.test.mjs`: the images are 660 by 400 and 1320 by 800; they are exactly what the code draws; the 2x image is the 1x image doubled; every art pixel is a whole block of 4 and 8 device pixels; only the five greys appear outside the badge and the badge is greys; the two 128 point icon spots are all page grey; the two name areas are all plate grey with an ink border; no art within 8 points of an icon spot (except the plates); the title is the badge's own pixels (compared with `drawBadge`) on whole art pixels, and the line fits; the arrow is centered on the gap and points at the folder.

## To look at on a real Mac when the disk image is first built

Open the built `.dmg` on a Mac, in light and in dark appearance, on a Retina screen:

- The icon names sit inside their grey plates, and not across a plate's border.
- Nothing is cut off under the title bar: the badge's top edge and the window's edges are all visible.
- The Retina image is the one in use (the badge and the pixels are sharp, not doubled and soft).
- The app icon and the Applications folder sit on their spots, and the arrow points from one to the other.
