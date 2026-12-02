/*
 * SceneView: one of the FlowShip pixel scenes from packages/art, drawn at an
 * integer scale so every art pixel is a whole number of CSS pixels, and
 * cropped around a focal point (like object-fit: cover, but never blurry).
 *
 * The scene is painted by the art package's pure renderer (render.ts) into a
 * canvas at native size. Motion is stepped at the scene's own fps, pauses off
 * screen and in hidden tabs, and shows the scene's `still` frame when the
 * visitor prefers reduced motion or switches motion off. The palette follows
 * the theme: day for light, dusk for dark.
 *
 * A scene that does not exist yet renders as a calm block of the expected
 * aspect ratio, so the page keeps its shape while the art is being drawn.
 */
import { useEffect, useLayoutEffect, useRef, useState, type CSSProperties, type ReactNode } from 'react';
import { indexedToRgba, renderIndexed } from '@art/render.ts';
import { Raster } from '@art/raster.ts';
import { scenes, type SceneId } from '@art/scenes/index.ts';
import type { Rect, Scene } from '@art/scene.ts';
import { cn } from '@ui/lib/utils';
import { useDarkTheme } from '@site/lib/media';
import { useMotion } from '@site/lib/motion';

export interface SceneMeta {
  width: number;
  height: number;
  alt: string;
  copySpace?: Rect;
}

const lookup = (id: string): Scene | undefined => (scenes as Record<string, Scene | undefined>)[id];

/** The scene's metadata, or null while the scene has not been drawn yet. */
export function sceneMeta(id: string): SceneMeta | null {
  const scene = lookup(id);
  return scene ? { width: scene.width, height: scene.height, alt: scene.alt, copySpace: scene.copySpace } : null;
}

export interface SceneLayout {
  /** CSS pixels per art pixel (a whole number of device pixels). */
  scale: number;
  /** Where the scene's top-left corner sits inside the container, in CSS px (zero or negative). */
  left: number;
  top: number;
  /** Container size in CSS px. */
  width: number;
  height: number;
}

export interface SceneViewProps {
  id: string;
  /** Art pixel to keep in view when the scene is cropped. Defaults to the centre. */
  focus?: readonly [number, number];
  /** Smallest scale to use, even if a smaller one would cover the container. */
  minScale?: number;
  /** Size used for the placeholder before the scene exists. */
  placeholderSize?: readonly [number, number];
  /** Hide from assistive technology when the same picture is described nearby. */
  decorative?: boolean;
  /**
   * How the container gets its height:
   * - 'aspect' (default): the scene's own aspect ratio;
   * - 'width': exactly one scaled scene tall, using the smallest integer scale
   *   that covers the width (a full-bleed band that only crops at the sides);
   * - 'cover': the className sizes the container, and the scene covers it.
   */
  fit?: 'aspect' | 'width' | 'cover';
  /** Called whenever the scale or crop changes (the hero uses it to place copy in the scene's calm space). */
  onLayout?: (layout: SceneLayout) => void;
  /** Called with each frame number as it is painted (overlays use it to move with the art). */
  onFrame?: (frame: number) => void;
  /** Overlays drawn over the scene, inside its box (not part of the image's description). */
  children?: ReactNode;
  className?: string;
  style?: CSSProperties;
}

const clamp = (v: number, lo: number, hi: number) => Math.min(hi, Math.max(lo, v));

export function SceneView({
  id,
  focus,
  minScale = 1,
  placeholderSize = [256, 160],
  decorative,
  fit = 'aspect',
  onLayout,
  onFrame,
  children,
  className,
  style,
}: SceneViewProps) {
  const scene = lookup(id);
  const boxRef = useRef<HTMLDivElement>(null);
  const canvasRef = useRef<HTMLCanvasElement>(null);
  const [layout, setLayout] = useState<SceneLayout | null>(null);
  const layoutRef = useRef<SceneLayout | null>(null);
  const [failed, setFailed] = useState(false);
  const dark = useDarkTheme();
  // The site's motion switch, which also follows the OS reduced-motion setting.
  const animate = useMotion();
  const onLayoutRef = useRef(onLayout);
  onLayoutRef.current = onLayout;
  const onFrameRef = useRef(onFrame);
  onFrameRef.current = onFrame;

  const width = scene?.width ?? placeholderSize[0];
  const height = scene?.height ?? placeholderSize[1];
  const fx = focus?.[0] ?? width / 2;
  const fy = focus?.[1] ?? height / 2;

  // Scale and crop, recomputed whenever the container or the screen density
  // changes. The scale steps by whole device pixels per art pixel (as
  // PixelScene does), so art pixels stay square on Retina and 1x screens alike.
  useLayoutEffect(() => {
    const box = boxRef.current;
    if (!box) return;
    const measure = () => {
      const dpr = window.devicePixelRatio || 1;
      const snap = (v: number) => Math.round(v * dpr) / dpr;
      const w = box.clientWidth;
      if (!w) return;
      const kWidth = Math.max(Math.ceil(minScale * dpr), Math.ceil((w * dpr) / width));
      const h = fit === 'width' ? (height * kWidth) / dpr : box.clientHeight;
      if (!h) return;
      if (fit === 'width' && box.style.height !== `${h}px`) box.style.height = `${h}px`;
      const k = Math.max(kWidth, Math.ceil((h * dpr) / height));
      const scale = k / dpr;
      const left = snap(clamp(w / 2 - fx * scale, w - width * scale, 0));
      const top = snap(clamp(h / 2 - fy * scale, h - height * scale, 0));
      const prev = layoutRef.current;
      if (prev && prev.scale === scale && prev.left === left && prev.top === top && prev.width === w && prev.height === h) return;
      const next = { scale, left, top, width: w, height: h };
      layoutRef.current = next;
      setLayout(next);
      // Same tick as the measurement, so a parent can place copy before the first paint.
      onLayoutRef.current?.(next);
    };
    measure();
    const ro = new ResizeObserver(measure);
    ro.observe(box);
    let dprQuery: MediaQueryList | undefined;
    const watchDpr = () => {
      dprQuery?.removeEventListener('change', onDpr);
      dprQuery = window.matchMedia(`(resolution: ${window.devicePixelRatio || 1}dppx)`);
      dprQuery.addEventListener('change', onDpr);
    };
    const onDpr = () => {
      measure();
      watchDpr();
    };
    watchDpr();
    return () => {
      ro.disconnect();
      dprQuery?.removeEventListener('change', onDpr);
    };
  }, [width, height, fx, fy, minScale, fit]);

  // Stepped playback.
  useEffect(() => {
    const canvas = canvasRef.current;
    if (!scene || !canvas || failed) return;
    const ctx = canvas.getContext('2d');
    if (!ctx) return;
    const raster = new Raster(scene.width, scene.height);
    const image = ctx.createImageData(scene.width, scene.height);
    const palette = dark ? 'dusk' : 'day';
    let raf = 0;
    let visible = true;
    let lastFrame = -1;
    let start = performance.now();

    const paint = (frame: number) => {
      try {
        renderIndexed(id as SceneId, frame, raster);
        indexedToRgba(raster.data, palette, image.data);
        ctx.putImageData(image, 0, 0);
        onFrameRef.current?.(frame);
      } catch (err) {
        console.warn(`[site] scene "${id}" failed to draw; showing a placeholder.`, err);
        setFailed(true);
        return false;
      }
      return true;
    };

    if (!animate) {
      paint(scene.still);
      return;
    }

    const tick = (now: number) => {
      raf = 0;
      const frame = scene.still + Math.floor(((now - start) / 1000) * scene.fps);
      if (frame !== lastFrame) {
        lastFrame = frame;
        if (!paint(frame)) return;
      }
      if (visible) raf = requestAnimationFrame(tick);
    };
    // The still frame shows on the first paint; playback starts about 100 ms after mount.
    let ready = false;
    const resume = () => {
      if (ready && !raf && visible) {
        // Continue from the last frame shown instead of jumping ahead.
        start = performance.now() - (Math.max(0, lastFrame - scene.still) / scene.fps) * 1000;
        raf = requestAnimationFrame(tick);
      }
    };
    const pause = () => {
      if (raf) cancelAnimationFrame(raf);
      raf = 0;
    };

    paint(scene.still);
    lastFrame = scene.still;
    const startTimer = window.setTimeout(() => {
      ready = true;
      resume();
    }, 100);
    const io = new IntersectionObserver((entries) => {
      const e = entries[entries.length - 1];
      visible = Boolean(e?.isIntersecting) && !document.hidden;
      if (visible) resume();
      else pause();
    });
    io.observe(canvas);
    const onVis = () => {
      visible = !document.hidden;
      if (visible) resume();
      else pause();
    };
    document.addEventListener('visibilitychange', onVis);
    return () => {
      window.clearTimeout(startTimer);
      pause();
      io.disconnect();
      document.removeEventListener('visibilitychange', onVis);
    };
  }, [id, scene, dark, animate, failed]);

  const showArt = Boolean(scene) && !failed;
  return (
    <div
      ref={boxRef}
      className={cn('relative overflow-hidden', className)}
      style={{ ...(fit === 'aspect' ? { aspectRatio: `${width} / ${height}` } : null), ...style }}
    >
      {showArt ? (
        <canvas
          ref={canvasRef}
          width={width}
          height={height}
          {...(decorative ? { 'aria-hidden': true } : { role: 'img', 'aria-label': scene?.alt })}
          className="px-crisp absolute block max-w-none"
          style={
            layout
              ? { left: layout.left, top: layout.top, width: width * layout.scale, height: height * layout.scale }
              : { left: 0, top: 0, width: '100%', height: '100%', visibility: 'hidden' }
          }
        />
      ) : (
        <div aria-hidden="true" className="absolute inset-0 bg-paper-sunken" />
      )}
      {children}
    </div>
  );
}
