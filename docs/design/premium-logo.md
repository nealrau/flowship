# The Premium logo

FLOWSHIP PREMIUM is the FlowShip badge with the word PREMIUM set beside or below the name, as one logo. Only the idea of extending a product logo with a plan name is borrowed. Every shape is FlowShip's own: the ship, the pixel wordmark, the raised plate, the pixel letters.

**The rule: it replaces the normal logo only for Premium members.** A Free user keeps `LogoBadge`. The Premium logo never appears next to a Free account, in a signed out state, or in marketing for the Free plan.

## What it is made of

| Piece | Source |
|---|---|
| Plate, bevel, extrusion, shadow | `drawPlate` in `packages/art/src/badge.ts` (the badge's own, with an optional colors argument; the dark plate passes its own grey border) |
| Ship | the live `ShipLogo`, the same 32 px ship as the badge at `md` |
| Letters | the wordmark's 5 by 7 pixel alphabet, `packages/art/src/wordmark.ts`, at the badge's unit (3 CSS px at `md`) |
| Rainbow | the seven hues of `PlanBadge` (`packages/ui/src/PlanBadge.tsx`) on its dark fill `#16130F`, one hue per letter, stepped, never a gradient |
| Grey step (variant C) | `#6B6B6B` by day, `#A3A3A3` at dusk, on the plate's face |

Everything is pure code in `packages/art/src/premium.ts`: `premiumLayout`, `drawPremiumLogo` (RGBA at one image pixel per CSS pixel, whole plate pixels only, no resampling), and `PremiumLogo` (`packages/art/src/PremiumLogo.tsx`), which draws it and lays the live ship over it. The review sheet comes from `node packages/art/scripts/premium.mjs` (`packages/art/preview/premium-logo.png`, gitignored).

```tsx
import { PremiumLogo } from '@flowship/art'; // or '@art/PremiumLogo.tsx' in the desktop app

<PremiumLogo />                      // variant A, size md
<PremiumLogo variant="B" size="md" /> // stacked, for the sidebar
```

Props: `variant` (`A` default, `B`, `C`; any other value throws, like an unknown size), `size` (`md`, `lg`, `xl`), `theme`, `animated`, `className`. The same sizing as `LogoBadge`. Nothing moves; `animated` only animates the ship, which follows the reduced motion setting as it does in the badge.

## The three variants

| Variant | Layout | md size | Use |
|---|---|---|---|
| A (default) | The normal badge, then PREMIUM in its own bordered plate with rainbow letters, centered on the badge's face. | 351 by 54 | Wide places: the top nav bar, the Account screen, the site. |
| B | One plate: FLOWSHIP, and below it PREMIUM in rainbow letters on a dark bordered strip. | 201 by 78 | Narrow places: the sidebar. |
| C | One plate: FLOWSHIP, and below it PREMIUM in a grey step, spaced to the name's width. No color. | 201 by 66 | Places that allow no color. |

The sidebar is 270 px wide with 12 px padding on each side and 4 px around the logo, so 238 px for the logo (`apps/desktop/src/routes/main/sidebar.tsx`; the width is Tailwind classes there, so the test reads them from that file instead of sharing a constant). The normal badge is 201 px wide there. Variant A cannot fit that width without shrinking FLOWSHIP, so the sidebar uses B (or C); A is for places 351 px wide or more. FLOWSHIP and the ship keep the badge's size in every variant, and the tests check it.

## Color and contrast

- The rainbow letters sit on the dark fill in both themes, so each hue passes 4.5:1 whatever the theme (`scripts/contrast.mjs`, section "premium logo").
- The border of the rainbow plate and of the strip is one mid grey, `#767676`, in both themes. A near-black border vanishes on the dark fill by day (1.1:1) and a near-white one vanishes on a light page, so the grey is chosen to show against the fill (4.0:1) and against every surface the plate or strip sits on: the page, the sidebar and the badge's own face, by day and at dusk (3.3:1 or more). The plate keeps the badge's depth: the same bevel, extrusion, slab greys and hard shadow.
- Variant C's grey is 4.76:1 on the day face and 6.0:1 on the dusk face, and visibly a step from the name's ink.
- The nav and sidebar badge for Free stays monochrome. The rainbow belongs to Premium only.

## Tests

`packages/art/test/premium.test.mjs`: the sources are valid and match `PlanBadge`'s rainbow, the logo spells FLOWSHIP PREMIUM from the wordmark's letters, every variant at `md`, `lg` and `xl` lands on whole plate pixels with each letter pixel a whole block of its color, only the allowed colors appear, variant A leaves the normal badge pixel for pixel intact, and the contrast pairs pass.
