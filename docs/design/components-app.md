# Interface components (app)

FlowShip's app interface components, sourced from 21st.dev where a good source existed and restyled to the pixel system. Code lives in `packages/ui/src/components/` and is exported from `packages/ui/src/components/index.ts`. Every component is shown in every state at `/gallery` (one section each, after Sound).

Sources were retrieved on 2026-12-02 with the 21st.dev MCP `get_component` tool. Licenses are quoted from the "License" field on each component's 21st.dev page, or from the source file where the file states one.

## Rules every component follows

- **The frame is a layer.** `.px-frame` and `.px-frame-lg` cut their corners with `clip-path`, which also clips anything outside the box, including the theme's 2 px focus outline and any popover. So components draw the frame on a decorative layer behind their content (`FrameLayer` in `pixel.tsx`, host `relative isolate`, layer `absolute inset-0 -z-10`). The focusable element itself carries no clip-path, and the outline from `theme.css` always shows.
- **Hard shadows** come from a `.px-shadow` wrapper around that layer. Raised controls press into their shadow: the control moves 2 px right and down and the shadow switches off.
- **Motion is stepped.** CSS transitions use `steps()` timing; JavaScript motion (the spinner, the progress runner, the dialog drop, toast swipe-out) checks `prefers-reduced-motion` and stops. The theme's global reduced-motion rule neutralizes every CSS transition and animation. No easing curves, springs, blur or scale transforms (scaling would put edges between pixels).
- **Type:** labels, keys, times and terminal text are Inkstep Mono at 16 px (`font-pixel text-px-1`); body copy and text entry are the system font at 13 to 15 px.
- **Color is tokens only.** `live` never appears: it means the microphone is open. Errors, warnings and the destructive button use `mark` as a highlighter with `on-mark` text, always next to a glyph or a word, never as the only signal. Mode pigments (sepia, moss, slate) mark the three modes; see the terminal and diff note below for the one place they also color text.
- **Icons** come from the shared set (`PixelIcon`, `packages/ui/src/icons`). Five small glyphs are drawn inline in `pixel.tsx` because the set has no equivalent or the spot needs something smaller than its 16 px grid: the 4 px active-row caret, wrap, clear (a ban circle), a bare "!" for markers that draw their own frame, and the unread dot. No icon libraries.
- **No new dependencies.** Everything Radix, Base UI, framer-motion, gsap, lucide and react-icons did in the sources is reimplemented with React 19 and WAI-ARIA patterns: switch, slider, tablist and radiogroup, select-only combobox, combobox with listbox, dialog and alertdialog with a focus trap, roving tabindex, live regions.
- **Class merging:** components use `components/cn.ts`, a tailwind-merge taught the pixel type sizes. The stock `cn` in `lib/utils.ts` reads `text-px-1` as a text color and silently drops it when a color such as `text-ink` follows (see "Findings" below).
- **Gallery pins:** `demoState` props on Button, Switch, Slider, Input, Textarea and Select pin hover, press, focus or dragging so the gallery and screenshots can show those states without a pointer.

## Components

### Button

- **Source:** the shadcn/ui Button pattern (https://ui.shadcn.com/docs/components/button). Not a 21st.dev retrieval; the pattern also ships inside the 8bitcn and corr sources.
- **License:** MIT (shadcn/ui).
- **File:** `button.tsx` (`Button`, `buttonVariants`).
- **FlowShip uses it:** everywhere: onboarding, settings, prompts, toasts, the terminal header, the history row actions.
- **Changed:** four roles: primary (ink fill on a hard shadow), secondary (framed paper), ghost (frame appears as a sunken fill on hover), danger (a quiet `mark` highlighter behind the label; hover fills the frame with mark). Sizes sm 24, md 32, lg 40, plus 24 and 32 px icon-only. `loading` shows the stepped spinner and sets aria-busy and aria-disabled while keeping focus. No asChild (no Radix Slot), no rounded corners or rings.

### Keycap and Shortcut

- **Source:** the shadcn/ui Kbd and KbdGroup pattern (https://ui.shadcn.com/docs/components/kbd).
- **License:** MIT (shadcn/ui).
- **File:** `keycap.tsx` (`Keycap`, `Shortcut`, `describeKey`).
- **FlowShip uses it:** shortcut rows in settings, the Fn practice step in onboarding (`pressed`), key hints in the palette and the approval prompt, the Command K trigger.
- **Changed:** a stepped frame with a 2 px bottom lip for depth; `pressed` drops the lip and sinks the cap one pixel. Named keys map to Mac symbols in Inkstep Mono (fn, esc, the command, option, shift and control symbols, return, tab, delete, arrows) with the spoken name in a visually hidden span. A combination is one `<kbd>` around a `<kbd>` per key.

### Switch

- **Source:** Switch by halaska-studio, https://21st.dev/@halaska-studio/components/switch (21st.dev id 34782).
- **License:** MIT (21st.dev page; the Halaska UI kit header in the same author's Segmented Control also states MIT).
- **File:** `switch.tsx` (`Switch`).
- **FlowShip uses it:** settings rows (launch at login, interface sounds, smart formatting).
- **Kept:** native button with role="switch" and aria-checked, the wrapping label so the text toggles it, aria-label for label-less rows, the SpringToggle press feedback where the thumb widens while held.
- **Changed:** square track on a stepped frame, square thumb moving in four 4 px steps (no spring curve, no soft shadow); on inverts the track to ink so state reads from position and fill; description wired with aria-describedby; controlled or uncontrolled; hidden input for forms; two sizes; Halaska theme context removed.

### Slider

- **Source:** Slider by originui, https://21st.dev/@originui/components/slider (id 301), an enhanced shadcn/ui slider.
- **License:** MIT (21st.dev page, library Origin UI).
- **File:** `slider.tsx` (`Slider`).
- **FlowShip uses it:** settings (silence timeout, microphone sensitivity).
- **Kept:** the value bubble that shows only while dragging, the value formatter, controlled or uncontrolled value, and the Radix behavior: role="slider" with min, max, now and valuetext, arrows by step, Page Up and Down by a big step, Home and End, pointer capture, onValueCommit on release.
- **Changed:** Radix Slider and Radix Tooltip replaced by our own pointer and keyboard code; stepped track with an inset ink range; square thumb with a grip on a hard shadow; positions measured and rounded to whole pixels; optional pixel ticks; one thumb only (FlowShip has no range sliders).

### Segmented control and mode switcher

- **Source:** Segmented Control by halaska-studio, https://21st.dev/@halaska-studio/components/segmented-control (id 34763).
- **License:** MIT (21st.dev page; the file header reads "(c) Halaska, https://ui.halaska.com, MIT License").
- **File:** `segmented-control.tsx` (`SegmentedControl`, `ModeSwitcher`, `modeTabIds`).
- **FlowShip uses it:** the Scribe / Agent / Code switcher in the main window; small settings choices (after dictation: insert, copy or both; theme).
- **Kept:** the sliding indicator measured from the selected option and re-measured on resize, roving tabindex, arrow keys that wrap, Home and End, selection that follows focus.
- **Changed:** a choice of tablist (tab, aria-selected, aria-controls; the mode switcher) or radiogroup; disabled options are skipped; the frosted, blurred, rounded track becomes a paper-sunken stepped frame and the indicator a raised paper tile with an ink frame and hard shadow, stepping in four moves only after first placement. Each mode tab carries its mark from the icon set (`scribe` nib, `agent` star, `code` prompt) in its pigment (sepia, moss, slate). The tile is paper, not ink, because slate measures 2.46:1 against light ink.

### Field, Input, Textarea, Select

- **Source:** the pixel border idea from 8-bit Input by theorcdev (8bitcn), https://21st.dev/@theorcdev/components/8bit-input (id 12961).
- **License:** MIT (21st.dev page, library 8bitcn). The 8bitcn GitHub repository's own license file was not read (the fetch failed).
- **File:** `input.tsx` (`Field`, `Input`, `Textarea`, `Select`, `useField`).
- **FlowShip uses it:** settings (custom words, snippets, keys, the speech model and microphone pickers), history search and rename, corrections.
- **Kept:** a wrapper draws the frame while the native control stays plain, borderless and transparent with every native prop passed through.
- **Changed:** 6 px borders become the 1 px stepped frame on a paper-sunken well; the focus outline wraps the whole well; Field wires label, hint and error with ids; errors add a mark underline inside the well plus a highlighted message with the warning icon; read-only and disabled states; Textarea can grow with its text; Select is new: a select-only combobox (WAI-ARIA APG) with arrows, Home, End, Page Up and Down, type-ahead, Escape, Tab, Alt+Up, outside press to close, list-only scrolling, a check for the chosen option, quiet hints such as model sizes, and a hidden input for forms.

### Stepper

- **Source:** Steps by adit-firdaus, https://21st.dev/@adit-firdaus/components/steps (id 43784).
- **License:** MIT (21st.dev page).
- **File:** `stepper.tsx` (`Stepper`).
- **FlowShip uses it:** onboarding (microphone, accessibility, hold fn, model, done).
- **Kept:** items with title, description, an optional status override and icon; status derived from `current`, with error the one status a caller declares; horizontal and vertical layouts; clickable mode where finished steps go back and upcoming steps stay disabled; ordered list with aria-current="step"; spoken status words; connectors that fill in as steps complete.
- **Changed:** react-icons replaced by the check icon and a drawn "!"; markers become 24 px stepped frames whose shape carries the state (solid ink, double frame, sunken well, mark); the connector is a dotted pixel rule that an ink bar fills in six steps; the sliding thumb and spring press are dropped for a 1 px press.

### Progress bar and download row

- **Source:** the stepped fill from 8-bit XP Bar by theorcdev (8bitcn), https://21st.dev/@theorcdev/components/8bit-xp-bar (id 13075).
- **License:** MIT (21st.dev page, library 8bitcn).
- **File:** `progress.tsx` (`ProgressBar`, `DownloadProgress`, `formatBytes`).
- **FlowShip uses it:** model downloads in onboarding and in Models settings.
- **Kept:** role="progressbar" semantics from Radix Progress (min, max, now, valuetext), indeterminate when the value is null, a filled-in-whole-blocks fill, a distinct finished state.
- **Changed:** no Radix; the block count comes from the measured width (4 px blocks, 2 px gaps) so blocks land on whole pixels; the fill rounds down, so the bar reads full only when done; the flashing LEVEL UP banner becomes "Ready" with a check; indeterminate is a three-block runner that moves one block per step (static under reduced motion). The download row (name, detail, percent, size, speed, time left, actions) and its states (queued, downloading, paused, checking, complete, failed) are new.

### Dialog

- **Source:** the open and close behavior of px-command by lumesec (below), generalized.
- **License:** MIT (see Command palette).
- **File:** `dialog.tsx` (`Dialog`).
- **FlowShip uses it:** the command palette, Agent and Code permission prompts, confirmations.
- **Kept:** focus moves in on open and returns on close unless a command moved it on purpose; Escape closes; a press that starts and ends on the backdrop closes; the page does not scroll underneath.
- **Changed:** reusable, role dialog or alertdialog, a Tab trap, focus that escapes is pulled back; the dark scrim becomes a 1-in-4 ink dither (a masked token color, no alpha, no blur); the panel is `.px-frame-lg` on a hard shadow; a two-step drop instead of a spring; an `inline` mode for previews.

### Command palette

- **Source:** Command Palette (px-command) by lumesec, https://21st.dev/@lumesec/components/px-command (id 44961).
- **License:** MIT (21st.dev page, library LumeSec Elements).
- **File:** `command-palette.tsx` (`CommandPalette`, `CommandPanel`).
- **FlowShip uses it:** Command K in the main window: start dictation, switch modes, go to history or settings, models, help.
- **Kept:** the trigger (aria-haspopup, aria-expanded, aria-keyshortcuts), Command K or Control K anywhere without Shift or Alt and ignoring key repeat, controlled or uncontrolled open, the status line naming the command that ran, grouped commands whose headings hide while searching, fuzzy search with matched letters emphasized, a combobox input with aria-activedescendant over a listbox with labelled groups, wrapping arrows, Enter, Escape, Tab kept in the input, IME safety, hover moves the highlight, the empty line, the key-hint footer.
- **Changed:** the spring-animated canvas highlight becomes an inverted ink row with a 4 px caret that jumps; matched letters are underlined instead of colored; shortcuts render with the Keycap symbols; the search glyph is the pixel search icon; the fuzzy matcher is our own (`fuzzy.tsx`, written from the matcher's description, no code copied); `CommandPanel` renders inline for previews.

### Toasts

- **Source:** Notification Stack by emiralbayrak038, https://21st.dev/@emiralbayrak038/components/notification-stack (id 48094).
- **License:** MIT (21st.dev page).
- **File:** `toast.tsx` (`ToastStack`, `useToasts`).
- **FlowShip uses it:** notices in the main window: inserted, copied, model ready, microphone busy, accessibility off, an Undo after deleting history.
- **Kept:** newest-first stack showing three cards collapsed and spreading out on hover or keyboard focus, a pinned Expand or Collapse (aria-pressed), Clear all, a named dismiss button per card, swipe to dismiss by distance or speed with snap back, relative times refreshed every 15 s, a cap, the empty state, a polite live region.
- **Changed:** no framer-motion or lucide; cards move on stepped transitions and the swipe snaps to 4 px; collapsed cards narrow by whole pixels instead of scaling; success, error and info become success, info and warning, told apart by icons, with warning on mark; the dotted radial-gradient backdrop is removed; one optional action per card; `useToasts` adds timers that pause while the stack is hovered or focused.

### History list

- **Source:** Thread List by aadixc0de (chatcn), https://21st.dev/@aadixc0de/components/thread-list (id 46442).
- **License:** MIT (21st.dev page, library chatcn). chatcn.dev says its free components are "Free for personal and commercial use" and asks that they not be repackaged as a kit of your own.
- **File:** `history-list.tsx` (`HistoryList`, `groupHistoryByDay`, `HistoryListSkeleton`, `HistoryStatusMark`).
- **FlowShip uses it:** the History view: dictations, Agent tasks and Code sessions.
- **Kept:** grouping by last activity with Pinned first and a fixed `now` for stable demos, labelled groups, a roving list (one row in the tab order; arrows, Home, End; a MutationObserver keeps the tab stop valid), F2 and double-click rename in place (Enter, Escape, blur, IME safe, focus returns to the row), Delete and Command Backspace, aria-current, per-row status with spoken labels, match emphasis, a static skeleton.
- **Changed:** groups are calendar days (Today, Yesterday, then the date) instead of 7 and 30 day buckets; a search field filters by fuzzy title match or transcript text, with a live count, Escape to clear, Down to jump into the list, and slash to jump back; rows show the mode mark and time; the Base UI menu becomes copy, rename and delete buttons that appear on hover or focus and share the row's tab stop; the gradient fade on long titles becomes an ellipsis; the current row gets a 2 px ink bar.

### Action log

- **Source:** Audit Log by corr, https://21st.dev/@corr/components/audit-log (id 25163).
- **License:** the 21st.dev page reads "no-license". FlowShip's ActionLog therefore copies no code: it is a rewrite that keeps only the pattern (see "License follow-ups").
- **File:** `action-log.tsx` (`ActionLog`).
- **FlowShip uses it:** the Agent view: what the Agent did, newest first, with undo.
- **Kept (pattern):** item fields (title, detail, time, actor, status, icon), a timeline with a connector between markers, filters built from the values present plus a text search across fields, a "nothing matches" state, per-item actions.
- **Changed:** the actor is the app the Agent touched; the context menu becomes visible Undo or Redo buttons per reversible action plus an optional Undo last; statuses are done, running, waiting for you, failed and undone, each with an icon and a word (failed on mark, undone struck through); filters use our Input and Select.

### Terminal

- **Source:** Terminal by aadixc0de (chatcn), https://21st.dev/@aadixc0de/components/terminal (id 45482).
- **License:** MIT (21st.dev page, library chatcn); chatcn terms as under History list.
- **File:** `terminal.tsx` (`Terminal`, `AnsiParser`).
- **FlowShip uses it:** Code mode: command output, test runs, an optional input line.
- **Kept, nearly line for line:** the incremental ANSI parser (SGR styles, 16, 256 and truecolor, erase in line, carriage-return rewind, backspace, OSC 8 links, split escape sequences), parsing only appended text, follow mode (any upward wheel, touch, key or scrollbar drag stops it; the bottom resumes it; a ResizeObserver keeps the pin), the header (command, cwd, running, elapsed, duration, exit code), wrap, follow, clear and copy, "show earlier lines", the jump to latest output with an unseen count, Control C to interrupt, the input line with history, Control C and Control L, the end-of-command announcement.
- **Changed:** ANSI hues map to tokens: red becomes a mark highlight, green moss, yellow sepia, blue, magenta and cyan slate, grays the ink tones; text is Inkstep Mono 16 px on 20 px rows; bold is ink and italic is dropped (pixel fonts are not synthesized); output sits on paper, not paper-sunken, because sepia and moss text measure 4.18 and 4.44 on paper-sunken in light but 4.62 and 4.90 on paper; tooltips become title attributes; the caret is a square block that blinks on steps once output pauses; the exit code is a word plus an icon.

### Approval card and dialog

- **Source:** none; new for FlowShip, on the Dialog above.
- **License:** FlowShip's own.
- **File:** `approval-card.tsx` (`ApprovalCard`, `ApprovalDialog`, `ApprovalDetail`).
- **FlowShip uses it:** Agent and Code permission prompts.
- **Design:** names who asks (mode mark and word), says what will happen in plain words, shows the exact command or diff, calls out risk on a mark highlight with the warning icon, then Allow once, Always allow (scoped, such as "in this folder") and Deny. As an alertdialog it focuses Deny first (the least destructive answer) and treats Escape as Deny. Answered prompts collapse to one line: Allowed once, Always allowed, Denied.

### Diff view

- **Source:** none; new for FlowShip.
- **License:** FlowShip's own.
- **File:** `diff-view.tsx` (`DiffView`, `parseUnifiedDiff`).
- **FlowShip uses it:** inside Code approval prompts and change review.
- **Design:** old and new line gutters, a marker column, Inkstep Mono rows. Added and removed lines never rely on color: each has a + or - marker, a spoken "added" or "removed", a background step (added raised, removed sunken) and a 2 px pigment bar (moss added, sepia removed); hunk headers are slate; the header counts +n and -n. Optional wrap.

### Update button

- **Source:** none; new for FlowShip, after Claude Desktop's relaunch-to-update control.
- **License:** FlowShip's own.
- **File:** `update-button.tsx` (`UpdateButton`).
- **FlowShip uses it:** the main window's title bar.
- **Design:** renders nothing until there is news. Ready shows the `download` icon (an arrow into a tray) and a square ink ready dot; pressing it relaunches. Checking and downloading are quiet text with a stepped progress line; relaunching is busy; failed is a mark highlight and pressing it retries. The dot is ink, never red.

## Adapted earlier

These four were restyled before this pass and are re-exported from `index.ts` unchanged.

### Status orb

- **Source:** Orb by halaska-studio, https://21st.dev/@halaska-studio/components/orb.
- **License:** MIT (21st.dev page).
- **File:** `orb/status-orb.tsx` (`StatusOrb`).
- **FlowShip uses it:** small "what is it doing" glyphs: thinking, searching, writing, planning, waiting.
- **Changed:** square cells on whole pixels, stepped keyframes, a drawn pixel star, a stepped frame instead of the rounded pill, no purple accent, no theme context (see the file header).

### Voice orb

- **Source:** Bloop Orb by adrielzimbril, https://21st.dev/@adrielzimbril/components/orb-bloop.
- **License:** the 21st.dev page reads "no-license" (see "License follow-ups").
- **File:** `orb/voice-orb.tsx` (`VoiceOrb`).
- **FlowShip uses it:** the speech bubble's audio-reactive orb.
- **Changed:** the WebGPU watercolor shader is replaced by a palette-quantized pixel field drawn on a 2D canvas at grid resolution and scaled by a whole number, because the shader files are not served without an API key; stepped motion at 12 fps; a silhouette per mode; tokens only, with `live` only while listening; an error state. Kept: the four conversation states, the 0.55 level smoothing, the cumulative-audio phase, the ambient sine.

### Dot matrix

- **Source:** Dot Flow by paceui, https://21st.dev/@paceui/components/dot-flow.
- **License:** the 21st.dev page reads "unknown" (see "License follow-ups").
- **File:** `dot-flow.tsx` (`DotLoader`, `DotFlow`, `DOT_FRAMES`).
- **FlowShip uses it:** pipeline stages in the speech bubble (transcribing, polishing, inserting, downloading).
- **Changed:** square 3 px cells with 1 px gaps, token colors, the GSAP blur and slide text transition replaced by a stepped width change, a stepped frame, reduced-motion support, FlowShip frame sets.

### Waveform

- **Source:** Waveform by aadixc0de (chatcn), https://21st.dev/@aadixc0de/components/waveform.
- **License:** MIT (21st.dev page, library chatcn).
- **File:** `waveform.tsx` (`Waveform`).
- **FlowShip uses it:** live microphone level in the speech bubble; recorded clips.
- **Changed:** square bars on whole device pixels, heights snapped to 2 px, one whole bar per sample, two stepped tones instead of a gradient fade, no curved line variant, tokens instead of chatcn variables.

## License follow-ups

- **corr / Audit Log: "no-license".** No open-source license is stated, so FlowShip's ActionLog keeps none of its code, only the general pattern of a filtered timeline. Nothing to do unless the code is ever compared line by line.
- **adrielzimbril / Bloop Orb: "no-license".** VoiceOrb replaced the renderer entirely but kept a few behavior constants (states, 0.55 smoothing, cumulative phase). Ask the author for permission, or treat those constants as independently chosen and say so in the file header.
- **paceui / Dot Flow: "unknown".** DotFlow kept the frame model and the interval player. Confirm the license with Pace UI before release.
- **chatcn (Thread List, Terminal, Waveform):** MIT on 21st.dev; chatcn.dev adds that components should not be repackaged as a kit of your own. Fine for FlowShip's app; revisit if `@flowship/ui` is ever published as a public component kit.
- **8bitcn:** MIT on 21st.dev; the GitHub repository's license file could not be read during this pass.

## Evaluation: Dither Orb and Thinking Orb

### Dither Orb (aadixc0de, chatcn, id 44795)

- **License:** MIT on its 21st.dev page, but the effect runtime inside the file calls itself "chatcn Pro" and imports from `chatcn-pro-*` helpers, so confirm with chatcn before copying any of the runtime.
- **What it is (read in full, 2,531 lines):** a lit 3D sphere distorted by simplex noise, rendered through one shared WebGL2 context for every effect on the page (each orb copies from a hidden canvas), with a canvas 2D fallback that matches the shader pixel for pixel. Output is binary per cell: ink where the tone beats a 4 x 4 Bayer threshold, transparent elsewhere, with blue-noise grain mixed in while the agent speaks. Eight states (idle, connecting, listening, thinking, speaking, interrupted, muted, error). One shared requestAnimationFrame clock with a per-effect fps cap (30 by default), paused off screen and in hidden tabs. Still frames per state for reduced motion and screenshots (thinking shows a lit crescent).
- **Pixel suitability:** the output is genuinely pixel art: hard cells, two tones, ordered dither. The motion is not: forms glide between states on exponential approach and the sphere turns smoothly. Its silhouette is always a circle, while FlowShip tells modes apart by silhouette (nib, star, cursor). And a WebGL2 runtime, noise and a blue-noise texture are a lot to carry for a 24 to 72 px orb.
- **Verdict:** do not adopt the component. Three ideas are worth bringing into VoiceOrb (its owner decides): a shared frame clock for every orb with a per-orb fps cap that pauses off screen (VoiceOrb runs one requestAnimationFrame loop per instance, also while scrolled out of view; the gallery mounts fifteen); authored still frames per state for reduced motion (VoiceOrb drops its wobble under reduced motion but keeps the speaking swell and the thinking sweep moving); and generating Bayer matrices (2, 4, 8) from the bit-interleave formula instead of hard-coding the 4 x 4. A "muted" state is also worth a look for when the microphone is off.

### Thinking Orb (adrielzimbril, id 32127)

- **License:** MIT on its 21st.dev page (library @spaceui).
- **What could be read:** the registry returned only the index file and a demo; the base renderer and the nine per-mode files under `thinking-orb-utils` were not included in the retrieval, so the drawing code itself was not available. From the index: a canvas particle orb in a 240 x 240 frame with nine procedural modes (orbits, a globe with a scan band, Rubik-style quarter-turn slices, breathing latitude rings, a node web, a three-strand braid, a ribbon, a pulsing ring, a circle-triangle-square morph) and size, speed, scale and playback props.
- **Pixel suitability:** low. These are projected 3D point clouds turning continuously; at FlowShip's 24 to 48 px sizes, snapping them to a pixel grid would leave a few cells that no longer read as a braid, ribbon or globe.
- **Verdict:** adopt nothing. Two ideas could become StatusOrb variants: "solving" as a 3 x 3 lattice that turns a slice in 90 degree steps (for Code running tests or a build), and "shaping" as a three-frame stepped morph from circle to triangle to square.

## Findings for other owners

- **`cn` in `lib/utils.ts` drops pixel type sizes.** tailwind-merge does not know `text-px-*` or `text-disp-*`, reads them as text colors, and removes them when a color class follows: `cn('font-pixel text-px-1 text-ink')` returns `font-pixel text-ink`. The components here use `components/cn.ts`, which extends tailwind-merge's `text` theme with the pixel sizes; `lib/utils.ts` could do the same.
- **`.px-frame` on a focusable element hides its focus ring.** `clip-path` clips the outline. The gallery's theme switch and sound buttons and the speech bubble's key buttons put the frame on the button itself, so their focus outline is invisible. Drawing the frame as a layer (as here) fixes it.
- **Pigment text in Code surfaces.** color.md reserves sepia, moss and slate for the orbs and the switcher ticks. The terminal (ANSI green, yellow, blue) and the diff (+ and - markers, bars, counts) also use them, because the brief asks for ANSI-like token colors and the palette has no other hues. Where they color text they meet 4.5:1 in both themes: terminal text sits on paper, ANSI background fills on paper-raised, and diff markers on raised rows. If the color owner prefers, the terminal can fall back to ink tones only.
