/*
 * /flow-preview (browser preview only): every one of Flow's action animations
 * side by side, so they can be seen and checked (components/flow-action.tsx,
 * packages/ui/src/icons/cursor-actions.ts and flow-actions.ts).
 *
 * Each card shows the action's cursor as it plays on the overlay (Watch
 * mode's 2x, here 3x for a close look), the still it shows on its way there,
 * every frame in a strip, its timing, and its 16 px icon beside a sample of
 * the notch's step line and the companion's bubble. One-shots replay every
 * 1.2 s on this page only. `?reduced` shows what Reduce Motion shows (stills),
 * `?scale=2` the overlay's own size.
 */
import { useEffect, useState } from 'react';
import { cn } from '@ui/components/cn';
import { FrameLayer } from '@ui/components/pixel';
import { FlowActionSprite, flowActionHotspot } from '@ui/icons/FlowCursor';
import { PixelIcon } from '@ui/icons/PixelIcon';
import { FLOW_ACTION_LOOP_MS, flowActionSpriteMs, flowActionSprites, type FlowActionSpriteName } from '@ui/icons/cursor-actions';
import { FLOW_ACTION_KINDS, flowActions, type FlowActionKind } from '@ui/icons/flow-actions';
import { useActionFrame } from '@/components/flow-action';
import { Keycap } from '@ui/components/keycap';

const REPLAY_MS = 1200;

function query(): URLSearchParams {
  const hash = typeof location === 'undefined' ? '' : location.hash;
  const q = hash.split('?')[1] ?? (typeof location === 'undefined' ? '' : location.search.slice(1));
  return new URLSearchParams(q);
}

/** A sprite playing as on the overlay, replayed every REPLAY_MS (preview only), with its hotspot marked. */
function Playing({ sprite, scale, reduced, still }: { sprite: FlowActionSpriteName; scale: number; reduced: boolean; still?: number }) {
  const [round, setRound] = useState(0);
  const s = flowActionSprites[sprite];
  useEffect(() => {
    if (reduced || still !== undefined) return;
    const id = window.setInterval(() => setRound((r) => r + 1), s.loop ? FLOW_ACTION_LOOP_MS + 400 : REPLAY_MS);
    return () => window.clearInterval(id);
  }, [reduced, still, s.loop]);
  const frame = useActionFrame(sprite, round, reduced || still !== undefined);
  const hot = flowActionHotspot(sprite, scale);
  const size = 24 * scale;
  return (
    <div className="relative" style={{ width: size, height: size }}>
      <FlowActionSprite sprite={sprite} frame={still ?? frame} scale={scale} />
      {/* The point Flow acts on. */}
      <span aria-hidden className="absolute size-[3px] bg-live" style={{ left: hot.x - 1, top: hot.y - 1 }} data-hotspot />
    </div>
  );
}

function Card({ kind, scale, reduced }: { kind: FlowActionKind; scale: number; reduced: boolean }) {
  const action = flowActions[kind];
  const sprite = flowActionSprites[action.sprite];
  const glide = action.glide;
  const ms = flowActionSpriteMs(action.sprite);
  return (
    <section className="relative isolate flex flex-col gap-3 p-3 text-ink" data-flow-preview={kind}>
      <FrameLayer className="[--frame-fill:var(--paper-raised)]" />
      <header className="flex items-center gap-2">
        <PixelIcon name={action.icon} className="text-moss" />
        <h2 className="text-[14px] leading-5 font-medium">{kind}</h2>
        <span className="ml-auto font-pixel text-[11px] text-ink-muted">
          {sprite.loop ? `loop, ${sprite.fps} fps` : `once, ${ms} ms`}
        </span>
      </header>
      <div className="flex items-end gap-4">
        <figure className="flex flex-col items-center gap-1">
          <div className="bg-paper p-1">
            <Playing sprite={action.sprite} scale={scale} reduced={reduced} />
          </div>
          <figcaption className="text-[11px] text-ink-muted">lands</figcaption>
        </figure>
        <figure className="flex flex-col items-center gap-1">
          <div className="bg-paper p-1">
            <Playing sprite={glide.sprite} scale={Math.max(1, scale - 1)} reduced still={glide.frame} />
          </div>
          <figcaption className="text-[11px] text-ink-muted">on the way</figcaption>
        </figure>
        <figure className="flex flex-col items-center gap-1">
          <div className="bg-ink p-1">
            <Playing sprite={action.sprite} scale={2} reduced={reduced} />
          </div>
          <figcaption className="text-[11px] text-ink-muted">on ink</figcaption>
        </figure>
      </div>
      <div className="flex flex-wrap gap-1" aria-label="Every frame">
        {sprite.frames.map((_, i) => (
          <div key={i} className="bg-paper">
            <FlowActionSprite sprite={action.sprite} frame={i} scale={1} />
          </div>
        ))}
      </div>
      {/* The notch's step line and the companion's bubble, as they show this action. */}
      <p className="flex min-w-0 items-center gap-1.5 bg-black px-2 py-1 text-[12px] leading-4 text-white/70">
        <PixelIcon name={action.icon} className="shrink-0 text-white/85" />
        <span className="truncate">{action.word}</span>
      </p>
      <div className="relative isolate flex w-max items-start gap-1.5 px-2 py-1 text-[13px] leading-5">
        <FrameLayer shadow className="[--frame-fill:var(--paper)]" />
        <PixelIcon name={action.icon} className="mt-0.5 shrink-0 text-moss" />
        <span>{action.word}</span>
        <PixelIcon name={action.icon} size={32} className="ml-2 text-ink" />
      </div>
      {kind === 'keys' && (
        <div className="flex items-center gap-1" aria-label="The shortcut beside the cursor">
          <Keycap k="cmd" size="sm" />
          <Keycap k="s" size="sm" />
        </div>
      )}
    </section>
  );
}

export function FlowPreview() {
  const q = query();
  const [reduced, setReduced] = useState(q.has('reduced'));
  const scale = Math.max(1, Math.min(4, Number(q.get('scale')) || 3));
  return (
    <main className="min-h-screen bg-paper p-6 text-ink" data-flow-preview-page>
      <header className="mb-4 flex flex-wrap items-center gap-3">
        <h1 className="text-[18px] leading-6 font-medium">Flow's actions</h1>
        <p className="text-[13px] text-ink-muted">
          {FLOW_ACTION_KINDS.length} kinds. The red dot is where the action lands. Loops hold still after {FLOW_ACTION_LOOP_MS / 1000} s.
        </p>
        <label className="ml-auto flex items-center gap-2 text-[13px]">
          <input type="checkbox" checked={reduced} onChange={(e) => setReduced(e.target.checked)} />
          Reduce Motion
        </label>
      </header>
      <div className={cn('grid gap-4')} style={{ gridTemplateColumns: 'repeat(auto-fill, minmax(320px, 1fr))' }}>
        {FLOW_ACTION_KINDS.map((kind) => (
          <Card key={kind} kind={kind} scale={scale} reduced={reduced} />
        ))}
      </div>
    </main>
  );
}
