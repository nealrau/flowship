/*
 * /fade-preview (browser preview only): the Agent-mode entrance (Step 4)
 * frozen at a time, on a sample desktop the size of the owner's 14-inch
 * MacBook Pro (1512 by 982 points, a notch 185 by 32). `?t=` in milliseconds
 * (0 to the whole entrance) freezes it there; the slider moves it. Below,
 * a strip of 8 evenly spaced frames side by side. `&exit` shows the exit
 * instead, `&reduced` the Reduce Motion cross-fade.
 *
 * Every opacity here comes from components/agent-fade.ts, the same functions
 * the real overlay and notch play, and the elements are the real ones: the
 * ring, the notch's listening wings, and Flow beside the pointer. The notch's
 * shape follows its own spring (Step 2), drawn at the same time.
 */
import { type CSSProperties, type ReactNode } from 'react';
import { SAMPLE_NOTCH_SCREEN } from '@/bridge/areas/ghost';
import { ENTER, ENTER_TOTAL, EXIT, EXIT_TOTAL, REDUCED_ENTER, REDUCED_EXIT, STAGGER, entranceOpacity, exitOpacity, type FadePart } from '@/components/agent-fade';
import { Ring } from '@/components/agent-overlay';
import { COMPANION_OFFSET, CompanionMark } from '@/components/notch/companion';
import { emptyFeed } from '@/components/notch/feed';
import { layoutFor, outlineOf, surfaceFrame, type NotchLayout } from '@/components/notch/geometry';
import { outlineAt } from '@/components/notch/motion';
import { NotchView } from '@/components/notch/notch-view';

const SCREEN = SAMPLE_NOTCH_SCREEN;
const W = SCREEN.width;
const H = SCREEN.height;
/** Where the sample pointer rests. */
const POINTER = { x: 1010, y: 540 };
const STRIP = 8;
const STRIP_SCALE = 0.235;

export interface FadeFrameOptions {
  exit: boolean;
  reduced: boolean;
}

/** Each element's opacity at `t`, from the shared timing. */
export function opacitiesAt(t: number, { exit, reduced }: FadeFrameOptions): Record<FadePart, number> {
  const of = (p: FadePart) => (exit ? exitOpacity(p, t, reduced) : entranceOpacity(p, t, reduced));
  return { ring: of('ring'), notch: of('notch'), companion: of('companion'), cursor: of('cursor') };
}

/** The whole entrance or exit, in ms. */
export function totalOf({ exit, reduced }: FadeFrameOptions): number {
  if (reduced) return exit ? REDUCED_EXIT.duration : REDUCED_ENTER.duration;
  return exit ? EXIT_TOTAL : ENTER_TOTAL;
}

/** The notch's shape at `t`: its spring from idle to listening (or back), the one the page plays (motion.ts). */
function notchAt(t: number, { exit, reduced }: FadeFrameOptions): NotchLayout {
  const idle = outlineOf(layoutFor(SCREEN, { activity: 'idle', open: false }).shape);
  const wings = layoutFor(SCREEN, { activity: 'listening', open: false });
  const to = outlineOf(wings.shape);
  const o = reduced ? (exit ? idle : to) : exit ? outlineAt(to, idle, t) : outlineAt(idle, to, t);
  return { ...wings, shape: { ...wings.shape, ...o } };
}

/** The notch window: fixed, as the app makes it. */
const WINDOW = surfaceFrame(SCREEN);

/** A plain desktop: a menu bar, the camera housing, two windows. */
function Desktop({ children }: { children: ReactNode }) {
  const n = SCREEN.notch!;
  return (
    <div className="relative overflow-hidden bg-[#8d8a85]" style={{ width: W, height: H, transform: 'translateZ(0)' }} data-fade-desktop>
      <div className="absolute inset-x-0 top-0 flex items-center gap-5 bg-[#ecebe8]/85 px-5 text-[13px] text-[#1d1a16]" style={{ height: SCREEN.menuBar }}>
        <span className="font-semibold">Finder</span>
        <span>File</span>
        <span>Edit</span>
        <span>View</span>
        <span>Go</span>
        <span>Window</span>
      </div>
      <div aria-hidden className="absolute top-0 bg-black" style={{ left: n.x, width: n.width, height: n.height, borderBottomLeftRadius: 8, borderBottomRightRadius: 8 }} />
      <SampleWindow x={140} y={130} w={620} h={420} title="Downloads" />
      <SampleWindow x={700} y={300} w={640} h={460} title="Notes" lines />
      {children}
    </div>
  );
}

function SampleWindow({ x, y, w, h, title, lines = false }: { x: number; y: number; w: number; h: number; title: string; lines?: boolean }) {
  return (
    <div className="absolute overflow-hidden rounded-[10px] border border-black/20 bg-[#f6f5f2] shadow-[0_10px_30px_rgba(0,0,0,0.25)]" style={{ left: x, top: y, width: w, height: h }}>
      <div className="flex h-8 items-center gap-2 border-b border-black/10 bg-[#e4e2de] px-3">
        <span className="h-3 w-3 rounded-full bg-[#bdbab4]" />
        <span className="h-3 w-3 rounded-full bg-[#bdbab4]" />
        <span className="h-3 w-3 rounded-full bg-[#bdbab4]" />
        <span className="ml-3 text-[13px] text-[#3a3631]">{title}</span>
      </div>
      <div className="flex flex-col gap-3 p-5">
        {Array.from({ length: lines ? 9 : 6 }, (_, i) => (
          <span key={i} className="block h-3 rounded-sm bg-[#d8d5cf]" style={{ width: `${88 - ((i * 23) % 40)}%` }} />
        ))}
      </div>
    </div>
  );
}

/** The screen at `t` ms into the entrance (or exit): the real elements at the shared opacities. */
export function FadeFrame({ t, options }: { t: number; options: FadeFrameOptions }) {
  const o = opacitiesAt(t, options);
  const notch = notchAt(t, options);
  const compact = layoutFor(SCREEN, { activity: 'listening', open: false });
  const panel = layoutFor(SCREEN, { activity: 'listening', open: true });
  const noop = () => {};
  const level = () => 0.55;
  const layer = (part: FadePart, style?: CSSProperties): CSSProperties => ({ opacity: o[part], ...style });
  return (
    <Desktop>
      <div className="pointer-events-none absolute inset-0" style={layer('ring', { transform: 'translateZ(0)' })} data-fade-frame="ring" data-opacity={o.ring.toFixed(3)}>
        <Ring w={W} h={H} reduced={options.reduced} notch={SCREEN.notch} rainbow={false} calm breathe={false} />
      </div>
      <div className="absolute" style={{ left: WINDOW.x, top: WINDOW.y, width: WINDOW.width, height: WINDOW.height }} data-fade-frame="notch" data-opacity={o.notch.toFixed(3)}>
        <NotchView
          layout={notch}
          box={{ width: WINDOW.width, height: WINDOW.height }}
          still
          compact={compact}
          panel={panel}
          feed={{ ...emptyFeed, bubble: 'listening' }}
          activity="listening"
          open={false}
          micLevel={level}
          voiceLevel={level}
          display="wings"
          onSettings={noop}
          onStop={noop}
          onUseNow={noop}
          onQuiet={noop}
          reduced={options.reduced}
          frozenOpacity={o.notch}
          field={{ mode: 'ask', draft: '', onDraft: noop, onDown: noop, onSubmit: noop, onKeyDown: noop, onBlur: noop }}
        />
      </div>
      <svg className="absolute" style={{ left: POINTER.x, top: POINTER.y }} width="14" height="20" viewBox="0 0 14 20" aria-hidden>
        <path d="M1 1 L1 16 L5 12 L8 19 L10 18 L7 11 L12 11 Z" fill="#fff" stroke="#1d1a16" />
      </svg>
      <div className="absolute inset-0" style={layer('companion')} data-fade-frame="companion" data-opacity={o.companion.toFixed(3)}>
        <CompanionMark at={{ x: POINTER.x + COMPANION_OFFSET.x, y: POINTER.y + COMPANION_OFFSET.y }} bubble={null} pointing={false} flying={false} reduced fixed={false} />
      </div>
    </Desktop>
  );
}

function readOptions(): { t: number; options: FadeFrameOptions } {
  const q = new URLSearchParams(typeof location === 'undefined' ? '' : location.search);
  const options = { exit: q.has('exit'), reduced: q.has('reduced') };
  const total = totalOf(options);
  const raw = Number(q.get('t'));
  const t = Number.isFinite(raw) ? Math.min(total, Math.max(0, raw)) : total;
  return { t, options };
}

function setT(t: number, options: FadeFrameOptions) {
  const q = new URLSearchParams();
  q.set('t', String(Math.round(t)));
  if (options.exit) q.set('exit', '');
  if (options.reduced) q.set('reduced', '');
  // Replaced, not pushed: dragging the slider leaves one entry in the history.
  window.history.replaceState(null, '', `/fade-preview?${q.toString().replace(/=(&|$)/g, '$1')}`);
  window.dispatchEvent(new Event('flowship:navigate'));
}

export function FadePreview() {
  const { t, options } = readOptions();
  const total = totalOf(options);
  const o = opacitiesAt(t, options);
  const timing = options.reduced ? null : options.exit ? EXIT : ENTER;
  return (
    <main className="flex min-h-screen flex-col gap-6 bg-paper py-6" style={{ width: Math.max(W + 32, 1544) }}>
      <header className="flex flex-col gap-2 px-4">
        <h1 className="font-display text-[28px] text-ink">Agent mode, {options.exit ? 'the exit' : 'the entrance'}{options.reduced ? ' with Reduce Motion' : ''}</h1>
        <p className="text-[14px] text-ink-muted">
          {timing
            ? STAGGER.map((p) => `${p} from ${timing[p].delay} ms for ${timing[p].duration} ms`).join(', ')
            : `every element at once for ${total} ms, a plain cross-fade`}
          . {total} ms in all, ease-out. Opacity from components/agent-fade.ts, the same timing the overlay and the notch play.
        </p>
        <label className="flex items-center gap-3 text-[14px] text-ink">
          <span className="w-[64px] font-pixel" data-fade-t={Math.round(t)}>
            {Math.round(t)} ms
          </span>
          <input type="range" min={0} max={total} step={1} value={Math.round(t)} onChange={(e) => setT(Number(e.target.value), options)} className="w-[480px]" aria-label="Time into the fade, in milliseconds" />
          <span className="text-ink-muted" data-fade-opacities>
            ring {o.ring.toFixed(2)}, notch {o.notch.toFixed(2)}, companion {o.companion.toFixed(2)}
          </span>
        </label>
      </header>
      <section className="px-4">
        <FadeFrame t={t} options={options} />
      </section>
      <section className="flex flex-col gap-2 px-4">
        <h2 className="font-display text-[20px] text-ink">{STRIP} frames, evenly spaced</h2>
        <div className="flex gap-2" data-fade-strip>
          {Array.from({ length: STRIP }, (_, k) => {
            const at = (total * k) / (STRIP - 1);
            const f = opacitiesAt(at, options);
            return (
              <figure key={k} className="flex flex-col gap-1">
                <div className="overflow-hidden border border-rule" style={{ width: W * STRIP_SCALE, height: H * STRIP_SCALE }}>
                  <div style={{ transform: `scale(${STRIP_SCALE})`, transformOrigin: '0 0', width: W, height: H }}>
                    <FadeFrame t={at} options={options} />
                  </div>
                </div>
                <figcaption className="font-pixel text-[12px] text-ink">
                  {Math.round(at)} ms
                  <span className="ml-2 text-ink-muted">
                    {f.ring.toFixed(2)} / {f.notch.toFixed(2)} / {f.companion.toFixed(2)}
                  </span>
                </figcaption>
              </figure>
            );
          })}
        </div>
        <p className="text-[13px] text-ink-muted">Under each frame: the opacity of the ring, the notch's content and the companion.</p>
      </section>
    </main>
  );
}
