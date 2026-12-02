/*
 * Inkstep (Display and Mono), built by packages/font into dist/ (the site's
 * dev and build scripts run that build first). Imported from App so it loads
 * wherever the site renders, including the shared preview that mounts App
 * without this app's main.tsx. A JS import lets Vite rebase the font URLs;
 * the glob matches nothing until the build exists, so a fresh checkout still
 * runs on the theme's fallback stacks instead of failing on a missing file.
 */
import.meta.glob('../../../packages/font/dist/inkstep.css', { eager: true });
