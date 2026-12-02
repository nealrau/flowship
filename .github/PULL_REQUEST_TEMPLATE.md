## What this changes

<!-- A short description, and why. Link the issue if there is one. -->

## Checklist

- [ ] Target branch is right: feature branches go into `dev`; only `dev` goes into `master`.
- [ ] Tests added or updated, and `pnpm test` passes.
- [ ] `pnpm check` passes (contrast, banned characters, brand).
- [ ] PRs into `master`: version bumped in `apps/desktop/package.json` (each merge ships a stable update).
- [ ] `CHANGELOG.md` has an entry for this change.
- [ ] Design rules followed: no em dashes, no emojis, no icon libraries, no gradients, no pills or badges above headings, no small eyebrow text, pixel fonts at integer sizes, WCAG AA contrast, reduced motion respected.
- [ ] No secrets, API keys, or model files committed.
