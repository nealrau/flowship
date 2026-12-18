/*
 * The "click away while typing" check for /notch-preview: the real
 * NotchController, opened and typed into on a stand-in for the app, then
 * clicked away from in each of the ways the owner hit. The stand-in decides
 * a click the way the app does (src-tauri notch.rs `click_away`: a mouse-down
 * off the visible shape, the transparent rest of the window included, closes
 * the panel while it is open or the field has the keyboard) and answers the
 * field's request after a short delay, as the app's round trip does.
 *
 * `wait` is the clock: real time in the preview, fake timers in the tests.
 * Nothing here runs until it is called.
 */
import { NotchController, type NotchPorts, type WorkNow } from './controller';
import { CLOSE_DELAY_MS, OPEN_DELAY_MS } from './machine';

export interface ShapeRegion {
  x: number;
  y: number;
  width: number;
  height: number;
  /** The lower corners' radius. */
  radius: number;
}

/** On the drawn shape: inside its bounds and not in the rounded-off space at its two lower corners. The same rule as notch.rs `on_shape`. */
export function onShape(r: ShapeRegion, x: number, y: number): boolean {
  if (x < r.x || x > r.x + r.width || y < r.y || y > r.y + r.height) return false;
  const radius = Math.min(Math.max(r.radius, 0), r.width / 2, r.height);
  const bottom = r.y + r.height;
  if (y <= bottom - radius) return true;
  let cx: number;
  if (x < r.x + radius) cx = r.x + radius;
  else if (x > r.x + r.width - radius) cx = r.x + r.width - radius;
  else return true;
  const dx = x - cx;
  const dy = y - (bottom - radius);
  return dx * dx + dy * dy <= radius * radius;
}

/** The open panel on the 14-inch MacBook Pro (the preview's screen), in points from the screen's top-left. */
export const OPEN_REGION: ShapeRegion = { x: 516, y: 0, width: 480, height: 228, radius: 28 };
/** Where each click lands: on the panel, on the window's transparent part beside it, on another app. */
export const CLICKS = { panel: { x: 756, y: 100 }, transparent: { x: 500, y: 120 }, elsewhere: { x: 300, y: 500 } } as const;
/** How long the stand-in takes to give the field the keyboard. */
export const ANSWER_MS = 40;

export const CLICK_AWAY_STEPS = [
  { id: 'held', label: 'Typing holds the panel open after the pointer leaves' },
  { id: 'inside', label: 'A click on the panel keeps it open and typing' },
  { id: 'transparent', label: 'A click on the clear part of the window closes it and gives the keyboard back' },
  { id: 'draft', label: 'The unsent words are still in the field' },
  { id: 'hover', label: 'A new hover opens the panel as usual' },
  { id: 'elsewhere', label: 'A click on another app closes it and gives the keyboard back' },
  { id: 'pending', label: 'A click away while the field still asks for the keyboard holds nothing' },
  { id: 'lost', label: 'The panel losing the keyboard ends typing, then it closes' },
  { id: 'esc', label: 'Esc gives the keyboard back and closes it at once' },
] as const;

export type ClickAwayStep = { id: (typeof CLICK_AWAY_STEPS)[number]['id']; label: string; ok: boolean };

const IDLE: WorkNow = { own: false, client: false, planId: null };
const DRAFT = 'Put my screenshots in a folder';

/** Runs every step in order; each one says whether it held. */
export async function runClickAwayCheck(wait: (ms: number) => Promise<unknown>): Promise<ClickAwayStep[]> {
  // The stand-in for the app: who has the keyboard, and the click decision.
  let keyboard = false;
  const ports: NotchPorts = {
    typing: async (on) => {
      if (on) await new Promise((r) => setTimeout(r, ANSWER_MS));
      keyboard = on;
      return true;
    },
    noteBegin: async () => false,
    noteEnd: async () => {
      keyboard = false;
    },
    ask: async () => {},
    note: async (planId) => planId ?? '',
  };
  const c = new NotchController(ports, () => {});
  const click = (at: { x: number; y: number }) => {
    if ((c.hover.open || c.field !== 'none') && !onShape(OPEN_REGION, at.x, at.y)) {
      // notch-hover false and notch-dismiss, as the app sends them.
      c.pointer(false);
      c.dismiss();
    }
  };
  const open = async () => {
    c.pointer(true);
    await wait(OPEN_DELAY_MS);
  };
  const type = async () => {
    const down = c.fieldDown(IDLE);
    await wait(ANSWER_MS);
    return down;
  };
  const steps: ClickAwayStep[] = [];
  const say = (id: ClickAwayStep['id'], ok: boolean) => steps.push({ id, label: CLICK_AWAY_STEPS.find((s) => s.id === id)!.label, ok });

  await open();
  const typing = await type();
  c.setDraft(DRAFT);
  c.pointer(false);
  await wait(CLOSE_DELAY_MS * 3);
  say('held', typing && c.hover.open && keyboard && c.field === 'ask');

  click(CLICKS.panel);
  await wait(10);
  say('inside', c.hover.open && keyboard && c.field === 'ask');

  click(CLICKS.transparent);
  await wait(10);
  say('transparent', !c.hover.open && !keyboard && c.field === 'none');
  say('draft', c.draft === DRAFT);

  await open();
  say('hover', c.hover.open);

  await type();
  click(CLICKS.elsewhere);
  await wait(10);
  say('elsewhere', !c.hover.open && !keyboard && c.field === 'none');

  await open();
  const pending = c.fieldDown(IDLE);
  click(CLICKS.elsewhere);
  await wait(ANSWER_MS * 2);
  const held = await pending;
  await wait(CLOSE_DELAY_MS * 2);
  say('pending', !held && !c.hover.open && !keyboard && c.field === 'none');

  await open();
  await type();
  c.pointer(false);
  // The app took the keyboard back itself (another window became key) and says so.
  keyboard = false;
  c.released();
  const releasedOk = c.field === 'none' && c.hover.open;
  await wait(CLOSE_DELAY_MS + 10);
  say('lost', releasedOk && !c.hover.open);

  await open();
  await type();
  c.escape();
  await wait(10);
  say('esc', !c.hover.open && !keyboard && c.field === 'none');

  c.dispose();
  return steps;
}
