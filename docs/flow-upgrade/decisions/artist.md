# Artist decisions

- App icons draw the idea of the app, never its logo: the owner's rule, and a trademark risk otherwise.
- Spotify is a disc with sound bars, not three arcs: the arcs are the logo.
- Gmail is an envelope with a solid flap, not the M envelope: the M is the logo.
- Claude and ChatGPT are speech bubbles (a C, lines of text): no starburst or knot, which the product bans.
- Web apps (Gmail) are matched by name before the browser's id, so a Gmail tab shows the Gmail icon.
- The ghost is solid with eyes knocked out: an outlined head read as a no-entry sign at 16 px.
- Added apps.png to the preview sheet so the ghost and app icons are reviewed at the indicator's real sizes.
- Round 2: appIconFor uses Maps and coerces inputs to strings, so object keys and non-strings cannot crash it or return a non-icon.
- Path ids match on the last segment only, and bundle ids on whole dot-separated parts: folder names are not app names.
- A known id always wins over the name. A web app's name (Gmail, Google Calendar, Google Maps) counts only under a browser id or no id, as the clarified contract says.
- Names match whole (with an optional Microsoft, Apple, Google or Mozilla prefix): loose substrings gave wrong icons ("Release Notes", "Word Count"). Cursor gets app-generic, not another product's icon.
- Ghost redrawn as a drifting sheet with a wavy tail and low round eyes, to avoid the arcade ghost's domed body and notched hem.
- WhatsApp is a bubble with check marks, Outlook an envelope with a calendar corner, Word a text page, PowerPoint a slide frame with thumbnails: each dropped a logo layout.
- Gmail, Excel, WhatsApp and Outlook simplified (bolder flap, fewer grid lines, larger ticks) to read at 1x.
- Round 3: a macOS path is read through its outermost .app folder; other folder names still mean nothing.
- A short list of helper executables (WebView2, crash handlers, updaters) always gives app-generic, whatever the name says.
- VS Code Insiders maps like the other preview builds. WhatsApp is a bubble with one bold check, Outlook an envelope with one solid corner block: both read at 1x.

## Google icon and install window (fu/install-art)

- `app-google` is a one-tone chunky G, 2 to 3 px strokes, open mouth above a bar: it reads as a G by shape alone, so it needs no color and copies no logo.
- The icon is found by id and by name `google`; "Google Chrome" still resolves to `app-chrome` because the whole-name match comes first.
- The install window art unit is 4 points: 165 by 100 art pixels, so 1x is 4 px per art pixel and 2x is 8, and the 2x file is the 1x file doubled exactly.
- The name plates are `#767676`: the one grey with at least 4.5:1 against both black (4.62) and white (4.54), the two colors Finder may write names in.
- The instruction line is set in capitals with 3 pixel word gaps: the wordmark font has no lowercase, and its own space made the line 161 of 165 art pixels wide.
- The background is the light page grey `#EDEDED`: FlowShip's icon is a black plate, which needs a light ground to show.

## Colored app icons (the release session)

- Each app icon has a palette of up to four colors, counting the ink: the owner's request, and color is found before shape at 16 px.
- Grids use the letters a to d for the icon's own colors and 1 for the ink; the palettes sit in icons.ts next to the grids, so the file still has no imports.
- The colors are fixed fills, the same on light and dark paper: one look per app, and no theme logic in PixelIcon.
- 21 swatches of our own, not brand values: the colors fit the app without copying its mark.
- Edge rule: three quarters of an icon's edge pixels stand out 3:1 from both papers. Yellow, white, sky, mint and black sit inside shapes.
- Outline drawings became filled shapes: a 1 px colored line is too thin to carry a color.
- Chrome is three rings (red, yellow, blue), Slack a plum hash with colored crossings, Figma a frame with four handles: brand colors, never the logo's layout.
- Google is a G in one blue: the letter in four colors would be the logo.
- ChatGPT, Codex, Notion and the generic icon keep the ink as their main color: those apps are black and white.
- FlowShip's logo, app icon and menu bar icons stay monochrome.
