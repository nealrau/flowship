/*
 * Flow in the hero (docs/design/motion.md, recipe 5, "a character speaks").
 *
 * A small brass deckhand, original pixel art in the art palette, stands on
 * the boat's bow in front of the sail and bobs with the boat (it reads the
 * scene's frame, so it rides the same 1 px swell). It blinks now and then.
 * Once the hero has been at least half visible for 1.5 s, Flow waves and a
 * small "..." bubble appears beside it: a beat, not a popup, since nothing
 * opens by itself in the first viewport (recipe 14).
 *
 * Clicking Flow (or pressing Enter or Space on it) opens a small window
 * titled "flow": four outlines travel from Flow to the window, which takes
 * focus. The greeting types at 30 characters per second with beats at
 * punctuation; a click on the text, or Enter or Space, shows it all. Then the
 * two choices appear, the second one frame after the first. "Not now", the
 * close control, or Esc closes it at once, returns focus to Flow, and the
 * hint stays away for the rest of the session. Without motion: no wave, no
 * outlines, the full text and both buttons at once.
 */
import { useEffect, useId, useLayoutEffect, useRef, useState, type CSSProperties } from 'react';
import { C, palettes } from '@art/palette.ts';
import type { Rect } from '@art/scene.ts';
import { cn } from '@ui/lib/utils';
import { useDarkTheme } from '@site/lib/media';
import { boxOf, motionAllowed, outlineFrames, session, useInView, useMotion, useTypewriter, zoomRects } from '@site/lib/motion';
import { useSound } from '@site/lib/sound';
import { Icon } from '@site/components/icon';
import { Tooltip } from '@site/components/tooltip';
import type { SceneLayout } from '@site/components/scene-view';

/* -------------------------------------------------------------- the art */

/** Palette keys: k ink, b brass, l brass light, g deep glass, e lamp-lit eyes, w raised paper. */
const KEYS: Record<string, number> = { k: C.ink, b: C.brass, l: C.brassLight, g: C.seaDeep, e: C.mark, w: C.paperRaised };

const IDLE = ['..kkkkk..', '.kblllbk.', 'kbbkkkbbk', 'kbkegekbk', 'kbkgggkbk', '.kbkkkbk.', '..kbbbk..', '.kbbbbbk.', '.kbkkkbk.', '.kk...kk.'];
const BLINK = ['..kkkkk..', '.kblllbk.', 'kbbkkkbbk', 'kbkgggkbk', 'kbkgggkbk', '.kbkkkbk.', '..kbbbk..', '.kbbbbbk.', '.kbkkkbk.', '.kk...kk.'];
const WAVE_UP = ['..kkkkk..k', '.kblllbk.k', 'kbbkkkbbkb', 'kbkegekbkk', 'kbkgggkbk.', '.kbkkkbkk.', '..kbbbkb..', '.kbbbbk...', '.kbkkkbk..', '.kk...kk..'];
const WAVE_MID = ['..kkkkk...', '.kblllbk..', 'kbbkkkbbk.', 'kbkegekbkk', 'kbkgggkbkb', '.kbkkkbkk.', '..kbbbkb..', '.kbbbbk...', '.kbkkkbk..', '.kk...kk..'];
const HINT = ['.kkkkkkk.', 'kwwwwwwwk', 'kwkwkwkwk', 'kwwwwwwwk', '.kkkkkkk.', '...kk....'];

/** Where Flow stands in the hero scene, in art pixels: left edge, and the row its feet rest on at rest. */
const FLOW_X = 268;
const FLOW_FEET = 173;
const SPRITE_H = IDLE.length;

function Sprite({ rows, scale, palette }: { rows: readonly string[]; scale: number; palette: readonly string[] }) {
  const w = Math.max(...rows.map((r) => r.length));
  return (
    <svg
      width={w * scale}
      height={rows.length * scale}
      viewBox={`0 0 ${w} ${rows.length}`}
      shapeRendering="crispEdges"
      aria-hidden="true"
      className="block"
    >
      {rows.flatMap((row, y) =>
        [...row].map((c, x) => {
          const idx = KEYS[c];
          return idx === undefined ? null : <rect key={`${x}-${y}`} x={x} y={y} width={1} height={1} fill={palette[idx]} />;
        }),
      )}
    </svg>
  );
}

/* ------------------------------------------------------------- the popup */

const MESSAGE = 'Hi, I’m Flow. Hold fn, talk, and let go: I’ll write it down wherever your cursor is, right here on your Mac.';
const STORE = 'flowship-flow-greeting';

interface Pos {
  left: number;
  top: number;
}

function StoryPopup({
  anchor,
  box,
  avoid,
  onAccept,
  onDecline,
}: {
  /** Flow's box inside the scene container, in CSS px. */
  anchor: { left: number; top: number; width: number; height: number };
  /** The scene container's size. */
  box: { width: number; height: number };
  /** The headline's calm space, which the popup must not cover (CSS px), if the copy sits over the scene. */
  avoid: { left: number; top: number; width: number; height: number } | null;
  onAccept: () => void;
  onDecline: () => void;
}) {
  const titleId = useId();
  const textId = useId();
  const rootRef = useRef<HTMLDivElement>(null);
  const [pos, setPos] = useState<Pos | null>(null);
  const [shown, setShown] = useState(false);
  const [textRef, inView] = useInView<HTMLParagraphElement>(0.4);
  const typer = useTypewriter([{ text: MESSAGE, cps: 30 }], shown && inView);
  const [second, setSecond] = useState(false);
  const width = Math.min(320, box.width - 32) - (Math.min(320, box.width - 32) % 2);

  // Place it beside Flow: to the left, else above, inside the scene, clear of the headline's space.
  useLayoutEffect(() => {
    const el = rootRef.current;
    if (!el) return;
    const h = el.offsetHeight + (el.offsetHeight % 2);
    let left = anchor.left - 24 - width;
    let top = anchor.top + anchor.height - h;
    if (left < 16) {
      left = anchor.left + anchor.width / 2 - width / 2;
      top = anchor.top - 24 - h;
    }
    left = Math.round(Math.min(Math.max(16, left), box.width - 16 - width));
    top = Math.round(Math.min(Math.max(16, top), box.height - 16 - h));
    if (avoid && left < avoid.left + avoid.width && top < avoid.top + avoid.height) top = Math.round(avoid.top + avoid.height + 16);
    setPos((p) => (p && p.left === left && p.top === top ? p : { left, top }));
  }, [anchor.left, anchor.top, anchor.width, anchor.height, box.width, box.height, avoid, width]);

  // Outlines from Flow to the window, then the window, focused.
  useEffect(() => {
    if (!pos || shown) return;
    const el = rootRef.current;
    if (!el) return;
    let cancelled = false;
    const parent = el.offsetParent as HTMLElement | null;
    const origin = parent ? parent.getBoundingClientRect() : { left: 0, top: 0 };
    const from = { left: origin.left + anchor.left, top: origin.top + anchor.top, width: anchor.width, height: anchor.height };
    void outlineFrames(zoomRects(from, boxOf(el))).then(() => {
      if (cancelled) return;
      setShown(true);
      window.setTimeout(() => el.focus(), 0);
    });
    return () => {
      cancelled = true;
    };
    // run once, when the first position is known
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [pos === null]);

  // The second choice appears one frame after the first.
  useEffect(() => {
    if (!typer.done) return;
    if (!motionAllowed()) {
      setSecond(true);
      return;
    }
    const t = window.setTimeout(() => setSecond(true), 50);
    return () => window.clearTimeout(t);
  }, [typer.done]);

  const count = typer.done ? MESSAGE.length : typer.count;
  const style: CSSProperties = {
    left: pos?.left ?? 16,
    top: pos?.top ?? 16,
    width,
    visibility: shown ? 'visible' : 'hidden',
  };

  return (
    <div
      ref={rootRef}
      role="dialog"
      aria-modal="false"
      aria-labelledby={titleId}
      aria-describedby={textId}
      tabIndex={-1}
      className="absolute z-20 outline-none"
      style={style}
      onKeyDown={(e) => {
        if (e.key === 'Escape') {
          e.preventDefault();
          onDecline();
        } else if (!typer.done && (e.key === 'Enter' || e.key === ' ') && e.target === e.currentTarget) {
          e.preventDefault();
          typer.finish();
        }
      }}
    >
      <div className="px-shadow">
        <div className="px-frame-lg">
          <div className="flex h-6 items-stretch border-b border-ink">
            <div id={titleId} className="label-px flex items-center border-r border-ink px-2 text-ink">
              flow
            </div>
            <div aria-hidden="true" className="site-stripes min-w-0 flex-1" />
            <Tooltip label="Close">
              <button
                type="button"
                aria-label="Close flow"
                onClick={onDecline}
                className="grid h-6 w-6 place-items-center border-l border-ink text-ink hover:bg-paper-sunken focus-visible:outline-offset-[-4px] active:bg-rule"
              >
                <Icon name="close" />
              </button>
            </Tooltip>
          </div>
          <div className="grid gap-4 p-3">
            <p ref={textRef} id={textId} className="relative cursor-default text-[16px] leading-6 text-ink" onClick={() => typer.finish()}>
              <span className="sr-only">{MESSAGE}</span>
              <span aria-hidden="true">
                {MESSAGE.slice(0, count)}
                <span className="relative inline-block w-0 align-baseline">
                  <span className={cn('absolute bottom-[-3px] left-px block h-4 w-2 bg-ink', typer.done && 'site-caret-rest')} />
                </span>
                <span className="invisible">{MESSAGE.slice(count)}</span>
              </span>
            </p>
            <div className="flex flex-wrap gap-3">
              <span className="px-btn-wrap px-btn-wrap--shadow" style={{ visibility: typer.done ? 'visible' : 'hidden' }}>
                <button type="button" onClick={onAccept} className="px-frame px-btn px-btn--primary px-btn--sm gap-2">
                  Show me Scribe
                  <span className="site-nudge">
                    <Icon name="arrow-right" />
                  </span>
                </button>
              </span>
              <span className="px-btn-wrap" style={{ visibility: second ? 'visible' : 'hidden' }}>
                <button type="button" onClick={onDecline} className="px-frame px-btn px-btn--secondary px-btn--sm">
                  Not now
                </button>
              </span>
            </div>
          </div>
        </div>
      </div>
    </div>
  );
}

/* ---------------------------------------------------------------- Flow */

export function HeroFlow({ layout, frame, copySpace, copyOver }: { layout: SceneLayout | null; frame: number; copySpace?: Rect; copyOver: boolean }) {
  const dark = useDarkTheme();
  const motion = useMotion();
  const { play } = useSound();
  const palette = palettes[dark ? 'dusk' : 'day'];
  const buttonRef = useRef<HTMLButtonElement>(null);
  const [open, setOpen] = useState(false);
  const [beat, setBeat] = useState<'waiting' | 'waving' | 'hint' | 'done'>(() => (session.get(STORE) ? 'done' : 'waiting'));
  const waveStart = useRef<number | null>(null);
  const [heroRef, heroVisible] = useInView<HTMLDivElement>(0.5);

  // The beat: half visible for 1.5 s, then a wave (with motion), then the hint.
  useEffect(() => {
    if (beat !== 'waiting' || !heroVisible) return;
    const t = window.setTimeout(() => setBeat(motionAllowed() ? 'waving' : 'hint'), 1500);
    return () => window.clearTimeout(t);
  }, [beat, heroVisible]);

  useEffect(() => {
    if (beat !== 'waving') {
      waveStart.current = null;
      return;
    }
    if (!motion) {
      setBeat('hint');
      return;
    }
    if (waveStart.current === null) waveStart.current = frame;
    if (frame - waveStart.current >= 6) setBeat('hint');
  }, [beat, frame, motion]);

  if (!layout) return null;
  const s = layout.scale;
  const bob = Math.floor(frame % 16) < 8 ? 0 : 1;

  let rows: readonly string[] = IDLE;
  if (beat === 'waving' && waveStart.current !== null) rows = (frame - waveStart.current) % 2 === 0 ? WAVE_UP : WAVE_MID;
  else if (motion && frame % 23 === 0) rows = BLINK;

  const spriteTop = layout.top + (FLOW_FEET - SPRITE_H + 1 + bob) * s;
  const spriteLeft = layout.left + FLOW_X * s;
  const anchor = { left: Math.round(spriteLeft), top: Math.round(spriteTop), width: Math.round(9 * s), height: Math.round(SPRITE_H * s) };
  const avoid =
    copyOver && copySpace
      ? { left: layout.left + copySpace.x * s, top: layout.top + copySpace.y * s, width: copySpace.w * s, height: copySpace.h * s }
      : null;
  // A comfortable target: at least 32 x 32 CSS px around the sprite.
  const hit = Math.max(32, anchor.width + 8);
  const hitH = Math.max(32, anchor.height + 8);

  const close = (remember: 'declined' | 'accepted') => {
    setOpen(false);
    setBeat('done');
    session.set(STORE, remember);
  };

  return (
    <div ref={heroRef} className="pointer-events-none absolute inset-0">
      <Tooltip
        label="Say hi to Flow"
        className="pointer-events-auto absolute"
        style={{
          left: Math.round(anchor.left + anchor.width / 2 - hit / 2),
          top: Math.round(anchor.top + anchor.height - hitH),
          width: hit,
          height: hitH,
        }}
      >
        <button
          ref={buttonRef}
          type="button"
          aria-haspopup="dialog"
          aria-expanded={open}
          aria-label="Flow, the assistant. Open a greeting."
          onClick={() => {
            if (open) return;
            play('open');
            setOpen(true);
          }}
          className="grid size-full cursor-pointer place-items-end justify-items-center focus-visible:outline-offset-0"
        >
          <Sprite rows={rows} scale={s} palette={palette} />
        </button>
      </Tooltip>
      {beat === 'hint' && !open && (
        <div aria-hidden="true" className="absolute" style={{ left: Math.round(spriteLeft + 12 * s), top: Math.round(spriteTop - 3 * s) }}>
          <Sprite rows={HINT} scale={s} palette={palette} />
        </div>
      )}
      {open && (
        <div className="pointer-events-auto">
          <StoryPopup
            anchor={anchor}
            box={{ width: layout.width, height: layout.height }}
            avoid={avoid}
            onAccept={() => {
              close('accepted');
              // The modes section opens the Scribe tab for #scribe and scrolls to it.
              if (window.location.hash === '#scribe') document.getElementById('scribe')?.scrollIntoView({ block: 'start' });
              else window.location.hash = 'scribe';
            }}
            onDecline={() => {
              close('declined');
              buttonRef.current?.focus();
            }}
          />
        </div>
      )}
    </div>
  );
}
