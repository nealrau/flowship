# Interface components (app)

FlowShip's app interface components, sourced from 21st.dev where a good source existed and restyled to the pixel system. Code lives in `packages/ui/src/components/` and is exported from `packages/ui/src/components/index.ts`. Every component is shown in every state at `/gallery` (one section each, after Sound).

Sources were retrieved on 2026-12-02 with the 21st.dev MCP `get_component` tool. Licenses are quoted from the "License" field on each component's 21st.dev page, or from the source file where the file states one.

## Rules every component follows

- **The frame is a layer.** `theme.css` now draws `.px-frame` and `.px-frame-lg` on a `::before` layer, so an element carrying the class keeps its focus outline. Components still draw frames through `FrameLayer` (`pixel.tsx`), which adds the `.px-shadow` wrapper and recolors through `--frame-fill` and `--frame-color`. Custom rings on a frame (the keycap's bottom lip, the invalid input's mark underline, the stepper's current double frame) target `::before` (`before:[box-shadow:...]`), because a box-shadow on the element itself would paint under the frame's fill.
- **Hard shadows** come from a `.px-shadow` wrapper around that layer. Raised controls press into their shadow: the control moves 2 px right and down and the shadow switches off.
- **Motion follows `docs/design/motion.md`.** One interface frame is 50 ms, offsets are whole pixels, timing is `steps()`, and nothing eases, springs, blurs or scales. Openings get a small stepped flourish; closings are instant. Every JavaScript motion asks `motionAllowed()` (in `hooks.ts`, re-exported by `motion.tsx`): false when the OS asks for reduced motion or the page's motion switch sets `<html data-motion="off">`, read live. CSS transitions and animations stop under both: the theme's reduced-motion rule, plus a matching `data-motion="off"` rule that `motion.tsx` injects. Each recipe's fallback is its finished state.
- **Type:** labels, keys, times and terminal text are Inkstep Mono at 16 px (`font-pixel text-px-1`); body copy and text entry are the system font at 13 to 15 px.
- **Color is tokens only.** `live` never appears: it means the microphone is open. Errors, warnings and the destructive button use `mark` as a highlighter with `on-mark` text, always next to a glyph or a word, never as the only signal. Mode pigments (sepia, moss, slate) mark the three modes; see the terminal and diff note below for the one place they also color text.
- **Icons** come from the shared set (`PixelIcon`, `packages/ui/src/icons`). Five small glyphs are drawn inline in `pixel.tsx` because the set has no equivalent or the spot needs something smaller than its 16 px grid: the 4 px active-row caret, wrap, clear (a ban circle), a bare "!" for markers that draw their own frame, and the unread dot. No icon libraries.
- **No new dependencies.** Everything Radix, Base UI, framer-motion, gsap, lucide and react-icons did in the sources is reimplemented with React 19 and WAI-ARIA patterns: switch, slider, tablist and radiogroup, select-only combobox, combobox with listbox, dialog and alertdialog with a focus trap, roving tabindex, live regions.
- **Class merging:** components use `components/cn.ts`, a tailwind-merge taught the pixel type sizes. The stock `cn` in `lib/utils.ts` reads `text-px-1` as a text color and silently drops it when a color such as `text-ink` follows (see "Findings" below).
- **Gallery pins:** `demoState` props on Button, Switch, Slider, Input, Textarea and Select, `demo` on SegmentedControl and `open` on Tooltip pin hover, press, focus, dragging or open so the gallery and screenshots can show those states without a pointer.

## Motion helpers

`motion.tsx` holds the shared pieces the motion spec names (C1, C2, C5), for the app and the site:

| Helper | What it does |
|---|---|
| `FRAME_MS` | The interface frame, 50 ms. |
| `motionAllowed()`, `useMotionAllowed()` | False under reduced motion or with the motion switch off; read live. |
| `useDitherFade(visible, { inLevels, outLevels })` | Appear through 25, 50, 75 percent dithers and leave through 50, 25, one frame each (defaults as in the spec's `px-dither-in` and `px-dither-out`); returns `mounted` and a mask `style`. Driven by timers writing inline masks, so WebKit never cross-fades between masks. |
| `ditherStyle(level)`, `DITHER_75` (in `pixel.tsx`) | One dither level as a mask; the 75 percent tile only adds pixels to the 50. |
| `DitherVeil` | The dithered backdrop: 25 percent ink in light, 75 percent paper-sunken in dark (two theme tokens, `--px-veil-color` and `--px-veil-mask`, injected once). Used by Dialog and by PixelWindow's maximize. |
| `outlineFrames(rects)`, `zoomRects(from, to)`, `rectOf(source)` | The zoom effect: 1 px ink outlines, one per frame, newest three kept, between two rectangles. Resolves at once when motion is not allowed. |
| `dropIn(el)`, `riseIn(el)` | The 2-frame drop (-4, -2, 0 px over 100 ms) and the 4-frame rise (8, 6, 4, 2, 0 px over 200 ms), as stepped Web Animations on `transform`. |

The spec suggests putting tokens and keyframes in `theme.css`. They live in `motion.tsx` instead, so this pass did not edit the shared stylesheet while the site was implementing the same spec; they can move into `theme.css` later without changing any component.

## Components

### Button

- **Source:** the shadcn/ui Button pattern (https://ui.shadcn.com/docs/components/button). Not a 21st.dev retrieval; the pattern also ships inside the 8bitcn and corr sources.
- **License:** MIT (shadcn/ui).
- **File:** `button.tsx` (`Button`, `buttonVariants`).
- **FlowShip uses it:** everywhere: onboarding, settings, prompts, toasts, the terminal header, the history row actions.
- **Changed:** four roles: primary (ink fill on a hard shadow), secondary (framed paper), ghost (frame appears as a sunken fill on hover), danger (a quiet `mark` highlighter behind the label; hover fills the frame with mark). Raised buttons lift 1 px up and left on hover while the shadow wrapper's offset grows to 3 px, so the shadow holds still; pressing moves the face 2 px onto the shadow and drops it; press and disabled win over hover; all instant, and hover applies only where the pointer can hover (motion.md recipe 7). Sizes sm 24, md 32, lg 40, plus 24 and 32 px icon-only. `loading` shows the stepped spinner and sets aria-busy and aria-disabled while keeping focus. No asChild (no Radix Slot), no rounded corners or rings.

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
- **Changed:** square track on a stepped frame, square thumb moving in four 4 px steps over 200 ms (no spring curve, no soft shadow); on inverts the track to ink so state reads from position and fill; description wired with aria-describedby; controlled or uncontrolled; hidden input for forms; two sizes; Halaska theme context removed.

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
- **Kept:** roving tabindex, arrow keys that wrap, Home and End, selection that follows focus; and, in the `raised` look, the sliding indicator measured from the selected option and re-measured on resize.
- **Changed:** a choice of tablist (tab, aria-selected, aria-controls; the mode switcher) or radiogroup; disabled options are skipped; the frosted, blurred, rounded track becomes a stepped frame. Two looks, chosen with `appearance`. `indented` (the default, at the user's request): unselected segments sit flat on a paper-raised track; the selected one is pressed in, a paper-sunken well with a classic pressed bevel (2 px ink edge on top, 1 px ink on the left, 1 px paper-raised on the bottom and right) and its label and mark nudged 1 px down and right; hovering a flat segment lifts it 1 px (an ink edge under and right of it, the label up and left) and pressing shows the indent on the same frame. Because the press and the selection are the same state, there is no travelling thumb in this look (a thumb would leave the pressed segment blank between release and arrival). `raised`: the earlier look, a raised paper tile with an ink frame and hard shadow sliding in four steps over a paper-sunken track. Each mode tab carries its mark from the icon set (`scribe` nib, `agent` star, `code` prompt) in its pigment (sepia, moss, slate). Contrast: selected label ink on paper-sunken 13.82:1 light, 16.11:1 dark; unselected ink-muted on paper-raised 7.23:1 and 7.59:1; marks at least 4.18:1 against the well.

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
- **Changed:** reusable, role dialog or alertdialog, a Tab trap, focus that escapes is pulled back; the dark scrim becomes the dithered veil (`DitherVeil`: no alpha, no blur); the panel is `.px-frame-lg` on a hard shadow; an `inline` mode for previews. `useFocusTrap` and `useScrollLock` are exported for other modal surfaces (PixelWindow's maximize uses them).
- **Motion (recipe 2):** given an `origin` (the trigger element, a ref to it, or a rectangle), four 1 px outlines travel from it to the panel, one per frame, the panel shows whole at 200 ms and then takes focus. Without an origin it drops in over two frames (-4, -2, 0 px in 100 ms). Closing is instant and focus returns. Reduced motion or the motion switch off: it simply appears.

### Command palette

- **Source:** Command Palette (px-command) by lumesec, https://21st.dev/@lumesec/components/px-command (id 44961).
- **License:** MIT (21st.dev page, library LumeSec Elements).
- **File:** `command-palette.tsx` (`CommandPalette`, `CommandPanel`).
- **FlowShip uses it:** Command K in the main window: start dictation, switch modes, go to history or settings, models, help.
- **Kept:** the trigger (aria-haspopup, aria-expanded, aria-keyshortcuts), Command K or Control K anywhere without Shift or Alt and ignoring key repeat, controlled or uncontrolled open, the status line naming the command that ran, grouped commands whose headings hide while searching, fuzzy search with matched letters emphasized, a combobox input with aria-activedescendant over a listbox with labelled groups, wrapping arrows, Enter, Escape, Tab kept in the input, IME safety, hover moves the highlight, the empty line, the key-hint footer.
- **Changed:** the spring-animated canvas highlight becomes an inverted ink row with a 4 px caret that jumps; matched letters are underlined instead of colored; shortcuts render with the Keycap symbols; the search glyph is the pixel search icon; the fuzzy matcher is our own (`fuzzy.tsx`, written from the matcher's description, no code copied); `CommandPanel` renders inline for previews. Opened by clicking its trigger, outlines grow from the trigger; opened with Command K, it drops in (there is no source to grow from).

### Toasts

- **Source:** Notification Stack by emiralbayrak038, https://21st.dev/@emiralbayrak038/components/notification-stack (id 48094).
- **License:** MIT (21st.dev page).
- **File:** `toast.tsx` (`ToastStack`, `useToasts`).
- **FlowShip uses it:** notices in the main window: inserted, copied, model ready, microphone busy, accessibility off, an Undo after deleting history.
- **Kept:** newest-first stack showing three cards collapsed and spreading out on hover or keyboard focus, a pinned Expand or Collapse (aria-pressed), Clear all, a named dismiss button per card, swipe to dismiss by distance or speed with snap back, relative times refreshed every 15 s, a cap, the empty state, a polite live region.
- **Changed:** no framer-motion or lucide; cards move on stepped transitions and the swipe snaps to 4 px; collapsed cards narrow by whole pixels instead of scaling; success, error and info become success, info and warning, told apart by icons, with warning on mark; the dotted radial-gradient backdrop is removed; one optional action per card; `useToasts` adds timers that pause while the stack is hovered or focused. Motion (recipe 12): a card that arrives after the stack first rendered rises 8 px in four 2 px steps; cards behind shift in four steps, now 8 px apart; Escape on a focused card dismisses it; removal is instant and the gap closes in four steps; at rest nothing moves, and the relative-time clock ticks only while there are cards and the page is visible. Reduced motion or the motion switch off: cards appear and leave at once.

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
- **Changed:** ANSI hues map to tokens: red becomes a mark highlight, green moss, yellow sepia, blue, magenta and cyan slate, grays the ink tones; text is Inkstep Mono 16 px on 20 px rows; bold is ink and italic is dropped (pixel fonts are not synthesized); output sits on paper, not paper-sunken, because sepia and moss text measure 4.18 and 4.44 on paper-sunken in light but 4.62 and 4.90 on paper; tooltips become title attributes; the caret is a square block, solid while output flows, that blinks five times on hard steps once output pauses and then rests solid (recipe 6); the exit code is a word plus an icon.

### Approval card and dialog

- **Source:** none; new for FlowShip, on the Dialog above.
- **License:** FlowShip's own.
- **File:** `approval-card.tsx` (`ApprovalCard`, `ApprovalDialog`, `ApprovalDetail`).
- **FlowShip uses it:** Agent and Code permission prompts.
- **Design:** names who asks (the mode mark in the title, then an "Agent asks before it acts" or "Code asks before it acts" line under it, never above), says what will happen in plain words, shows the exact command or diff, calls out risk on a mark highlight with the warning icon, then Allow once, Always allow (scoped, such as "in this folder") and Deny. As an alertdialog it focuses Deny first (the least destructive answer) and treats Escape as Deny. Answered prompts collapse to one line: Allowed once, Always allowed, Denied. `ApprovalDialog` takes an optional `origin`, passed to Dialog.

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

### Tooltip

- **Source:** none; new for FlowShip (motion.md recipe 11; vega.io has no custom tooltips).
- **License:** FlowShip's own.
- **File:** `tooltip.tsx` (`Tooltip`).
- **FlowShip uses it:** icon-only controls and truncated labels. Never essential instructions.
- **Design:** wraps one focusable element and gives it `aria-describedby` pointing at a `role="tooltip"` element that stays in the document (hidden when closed). Shows after 400 ms of hover, at once if another tooltip closed less than 800 ms ago, and at once on keyboard focus (`:focus-visible`). Hoverable: it hides 100 ms after the pointer leaves both the target and the tooltip. Escape (the first press only closes the tooltip), blur, a press and scrolling hide it at once (WCAG 1.4.13). A stepped frame on paper-raised, Inkstep Mono 16 px, 24 px tall, 8 px from the target with a 3-step pixel notch toward it; prefers the top, flips below near the edge, stays inside the viewport on whole pixels. It arrives in two frames, the 50 percent dither then solid. Touch input never opens it. `open` pins it for screenshots. Reduced motion or motion off: it appears and hides at once.

### Pixel window

- **Source:** none; new for FlowShip, after the retro windows measured on vega.io (motion.md A4, recipes 1 to 4). No code from vega.
- **License:** FlowShip's own.
- **File:** `pixel-window.tsx` (`PixelWindow`, `PixelWindowStack`).
- **FlowShip uses it:** popups and windows on the app and the site: decorative compositions, story popups, demo windows, a placed notice.
- **Anatomy:** `.px-frame-lg` on paper-raised; a 24 px title bar with the title in Inkstep Mono and a rule after it, 1 px `ink-muted` stripes every 2 px (12 px tall) while focused, and 24 px controls from the icon set (`minus` to collapse, `app-window` to maximize, `close`), each named after the window ("Close deckhand.txt"). Focused: hard shadow, stripes, ink title. Unfocused: no shadow, no stripes, ink-muted title, ink-faint controls; the body is never dimmed. `role="dialog"` for windows the person opens, `group` for decorative ones, labelled by the title. Widths and heights round to even numbers.
- **Focus and stacking:** a press (capture phase) or focus entering a window raises it in the same frame. Inside a `PixelWindowStack`, z-order follows how recently each was focused and the front window carries the focused look; a lone window goes quiet when the person presses or focuses elsewhere.
- **Shade:** the collapse control or a double-click on the title clips the window from the bottom in four steps (75, 50, 25, 0 percent of the body) over 200 ms, then shows only the bar; expanding runs the steps back. The control carries `aria-expanded`; the hidden body is `inert`.
- **Drag (opt-in):** by the title bar minus its controls; pointer capture; moves only after 4 px of travel; whole pixels; at least 48 px of the bar stays inside the container and the bar never leaves its top; `grabbing` is set on the page while dragging; Escape snaps back. The title is focusable and the arrow keys move the window 8 px (Shift 32 px), with the hint in `aria-describedby`.
- **Maximize (opt-in):** the veil appears, four outlines travel from the window toward the maximized box, then the window shows fixed (inset 16 px below 768 px wide, 48 px above, at most 1,280 px wide, centered) while a placeholder keeps its old space. Focus is trapped and the page does not scroll (Dialog's `useFocusTrap` and `useScrollLock`). Escape, a click on the veil or the same control (now "Restore") restores it at once; focus stays on the control.
- **Open and close:** with `openFrom`, outlines travel from the source and the window shows and takes focus at 200 ms; with `pop`, the system opened it, so it drops in over two frames and leaves focus alone. Closing is the parent removing it, at once; if focus was inside, it returns to the opener. Escape inside a window restores it if maximized, otherwise calls `onClose`.
- **Reduced motion or motion off:** the same states with no outlines, drops or clip steps. Note that a maximized window is fixed to the viewport only if no ancestor has a transform or filter.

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
- **`.px-frame` on a focusable element used to hide its focus ring.** `clip-path` clipped the outline. `theme.css` has since moved the frame onto a `::before` layer, which fixes it for every element that carries the class.
- **Pigment text in Code surfaces.** color.md reserves sepia, moss and slate for the orbs and the switcher ticks. The terminal (ANSI green, yellow, blue) and the diff (+ and - markers, bars, counts) also use them, because the brief asks for ANSI-like token colors and the palette has no other hues. Where they color text they meet 4.5:1 in both themes: terminal text sits on paper, ANSI background fills on paper-raised, and diff markers on raised rows. If the color owner prefers, the terminal can fall back to ink tones only.
