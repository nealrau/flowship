'use client';

/**
 * useScrollParallax(ref, scene, scale): where each of a scene's parallax
 * layers should sit right now, in whole art pixels, as the page scrolls.
 *
 * `ref` is the element that shows the scene (its top edge is what scrolls),
 * `scale` is CSS px per art pixel. The result lines up with renderLayers()
 * and parallaxLayers(): one { x, y } per layer, back to front. Far layers lag
 * (y grows as the box scrolls up, up to LAYER_PAD), parting layers move
 * apart over the box's first DISPERSE_SPAN px of travel, and with a fine
 * pointer (a mouse or trackpad) layers that lean walk toward the pointer one
 * art pixel per frame of the scene, at most MAX_LEAN. The state only changes
 * when a layer crosses a whole art pixel, so it re-renders rarely.
 *
 * Every offset is zero whenever motion is off: `enabled` false, the page's
 * Motion switch off (html[data-motion="off"]), or the reader preferring
 * reduced motion without the page turning motion on (see motion.ts). Turned
 * back on, it starts again from the current scroll position. The moving
 * state lives in a ParallaxTracker (layers.ts) that outlasts effect restarts.
 */
import { useEffect, useRef, useState } from 'react';
import type { RefObject } from 'react';
import { ParallaxTracker, parallaxLayers, scrollTravel } from './layers.ts';
import type { LayerOffset, ParallaxLayer } from './layers.ts';
import { motionAllowed, watchMotion } from './motion.ts';
import { getScene } from './scenes/index.ts';
import type { SceneId } from './scenes/index.ts';

export interface ScrollParallaxOptions {
  /** False holds every layer at rest. Defaults to true. */
  enabled?: boolean;
}

export function useScrollParallax(
  ref: RefObject<Element | null>,
  scene: SceneId,
  scale: number,
  options: ScrollParallaxOptions = {},
): readonly LayerOffset[] {
  return useParallax(ref, parallaxLayers(scene), scale, { ...options, fps: getScene(scene).fps });
}

export interface ParallaxOptions extends ScrollParallaxOptions {
  /** Steps per second for the pointer lean's walk. Defaults to 6. */
  fps?: number;
}

/**
 * The same, for any list of layers (keep the list's identity stable, for
 * example with useMemo): what useScrollParallax runs for a scene, and what an
 * Ornament runs for its single layer.
 */
export function useParallax(
  ref: RefObject<Element | null>,
  layers: readonly ParallaxLayer[],
  scale: number,
  options: ParallaxOptions = {},
): readonly LayerOffset[] {
  const enabled = options.enabled ?? true;
  const fps = options.fps ?? 6;
  const trackerRef = useRef<ParallaxTracker | null>(null);
  if (!trackerRef.current || trackerRef.current.layers !== layers) trackerRef.current = new ParallaxTracker(layers);
  const tracker = trackerRef.current;
  const [offsets, setOffsets] = useState<readonly LayerOffset[]>(() => tracker.offsets);

  useEffect(() => {
    if (!enabled || !(scale > 0)) {
      setOffsets(tracker.update(false, 0, 0));
      return;
    }
    const fine = window.matchMedia('(pointer: fine)');
    let allowed = motionAllowed();
    let pointer = 0;
    let raf = 0;
    let walker = 0;

    const update = (): void => {
      raf = 0;
      const el = ref.current;
      const travel = el ? scrollTravel(el.getBoundingClientRect().top, window.scrollY, window.innerHeight) : 0;
      setOffsets(tracker.update(allowed && el !== null, travel, scale));
    };
    const schedule = (): void => {
      if (raf === 0) raf = window.requestAnimationFrame(update);
    };
    // lean walks one art pixel per scene frame toward the pointer
    const walk = (): void => {
      if (!tracker.walk(allowed && fine.matches ? pointer : 0)) {
        window.clearInterval(walker);
        walker = 0;
      }
      schedule();
    };
    const startWalk = (): void => {
      if (walker === 0 && tracker.layers.some((l) => l.lean > 0)) walker = window.setInterval(walk, 1000 / fps);
    };
    const onPointer = (e: PointerEvent): void => {
      if (!fine.matches || e.pointerType === 'touch') return;
      const w = window.innerWidth || 1;
      pointer = Math.max(-1, Math.min(1, (e.clientX / w) * 2 - 1));
      if (allowed) startWalk();
    };
    const onMotion = (): void => {
      allowed = motionAllowed();
      if (allowed) startWalk();
      // update now rather than on the next frame, so switching off never shows a stale frame
      if (raf !== 0) window.cancelAnimationFrame(raf);
      update();
    };
    const onFine = (): void => startWalk();

    window.addEventListener('scroll', schedule, { passive: true });
    window.addEventListener('resize', schedule);
    window.addEventListener('pointermove', onPointer, { passive: true });
    fine.addEventListener('change', onFine);
    const unwatch = watchMotion(onMotion);
    update();

    return () => {
      if (raf !== 0) window.cancelAnimationFrame(raf);
      if (walker !== 0) window.clearInterval(walker);
      window.removeEventListener('scroll', schedule);
      window.removeEventListener('resize', schedule);
      window.removeEventListener('pointermove', onPointer);
      fine.removeEventListener('change', onFine);
      unwatch();
    };
  }, [ref, fps, scale, enabled, tracker]);

  return enabled ? offsets : tracker.rest;
}
