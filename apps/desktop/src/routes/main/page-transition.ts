/*
 * Page changes dissolve through an ordered dither. The outgoing page breaks up
 * through a 4 x 4 Bayer pattern while the incoming page fills in through the
 * same pattern, the two masks exact complements, in three steps of 60 ms
 * (about 180 ms). The outgoing page is a still copy laid over the new one, so
 * nothing moves. Under reduced motion, or with the motion switch off, pages
 * swap at once.
 */
import { motionAllowed } from '@ui/components/motion';

/** The 4 x 4 Bayer matrix, row by row. */
const BAYER = [0, 8, 2, 10, 12, 4, 14, 6, 3, 11, 1, 9, 15, 7, 13, 5];
const STEP_MS = 60;
/** How much of the new page shows at each step: 25, 50, 75 percent, then all of it. */
const THRESHOLDS = [4, 8, 12];
/** Each matrix cell is 2 x 2 screen pixels, the size of the interface's own pixels. */
const CELL = 2;

function maskUrl(show: (cell: number) => boolean): string {
  let body = '';
  BAYER.forEach((cell, i) => {
    if (show(cell)) body += `<rect x='${i % 4}' y='${Math.floor(i / 4)}' width='1' height='1'/>`;
  });
  const svg = `<svg xmlns='http://www.w3.org/2000/svg' width='4' height='4' shape-rendering='crispEdges'>${body}</svg>`;
  return `url("data:image/svg+xml,${encodeURIComponent(svg)}")`;
}

const IN = THRESHOLDS.map((t) => maskUrl((cell) => cell < t));
const OUT = THRESHOLDS.map((t) => maskUrl((cell) => cell >= t));

function setMask(el: HTMLElement, image: string | null) {
  const props: [string, string][] = [
    ['mask-image', image ?? ''],
    ['-webkit-mask-image', image ?? ''],
    ['mask-size', image ? `${4 * CELL}px ${4 * CELL}px` : ''],
    ['-webkit-mask-size', image ? `${4 * CELL}px ${4 * CELL}px` : ''],
    ['mask-repeat', image ? 'repeat' : ''],
    ['-webkit-mask-repeat', image ? 'repeat' : ''],
  ];
  for (const [name, value] of props) {
    if (value) el.style.setProperty(name, value);
    else el.style.removeProperty(name);
  }
}

const ROOT = '[data-transition-root]';

interface Snapshot {
  route: string;
  node: HTMLElement;
  /** Where the page sat in the scrolling area when it was copied. */
  top: number;
}

let snapshot: Snapshot | null = null;

/** Keeps a still copy of the page that is about to be replaced. Call it just before the route changes. */
export function capturePage(route: string): void {
  snapshot = null;
  if (!motionAllowed()) return;
  const root = document.querySelector<HTMLElement>(ROOT);
  const area = document.getElementById('main-content');
  if (!root || !area) return;
  const copy = root.cloneNode(true) as HTMLElement;
  // The copy is a picture: no ids, no hooks for the live page's code, nothing to focus or read.
  copy.removeAttribute('data-transition-root');
  for (const el of copy.querySelectorAll('[id]')) el.removeAttribute('id');
  for (const el of copy.querySelectorAll('[data-page-root]')) el.removeAttribute('data-page-root');
  copy.setAttribute('aria-hidden', 'true');
  copy.setAttribute('inert', '');
  snapshot = { route, node: copy, top: root.offsetTop - area.scrollTop };
}

/**
 * Dissolves from the page captured for `from` to the page now on screen, then
 * calls `done`. Returns a function that ends it early, or null when there is
 * nothing to show (done has already run).
 */
export function dissolveFrom(from: string, done: () => void): (() => void) | null {
  const shot = snapshot;
  snapshot = null;
  const root = document.querySelector<HTMLElement>(ROOT);
  const area = document.getElementById('main-content');
  if (!shot || shot.route !== from || !root || !area || !motionAllowed()) {
    done();
    return null;
  }
  const ghost = shot.node;
  Object.assign(ghost.style, { position: 'absolute', left: '0', right: '0', top: `${shot.top}px`, pointerEvents: 'none' });
  area.append(ghost);
  let step = 0;
  setMask(root, IN[0] ?? null);
  setMask(ghost, OUT[0] ?? null);
  let over = false;
  const finish = () => {
    if (over) return;
    over = true;
    window.clearInterval(timer);
    ghost.remove();
    setMask(root, null);
    done();
  };
  const timer = window.setInterval(() => {
    step += 1;
    if (step >= IN.length) {
      finish();
      return;
    }
    setMask(root, IN[step] ?? null);
    setMask(ghost, OUT[step] ?? null);
  }, STEP_MS);
  return finish;
}
