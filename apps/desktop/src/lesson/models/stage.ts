/*
 * One WebGL renderer for every model in the window (WebKit allows only a few
 * contexts). Each model is drawn here and copied to its own canvas at once. The
 * renderer is made on first use and freed, context and all, with the last model.
 *
 * Frames are drawn only while a model asks for them: no animation callback is
 * pending when everything is still.
 */
import { type Camera, Color, type Scene, WebGLRenderer } from 'three';

export interface Drawable {
  readonly scene: Scene;
  readonly camera: Camera;
  /** Moves on to `now` (ms) and draws. Returns whether it is still moving. */
  frame(now: number): boolean;
}

/** The part of WebGLRenderer the stage uses, so tests can stand one in. */
export interface Renderer {
  readonly domElement: HTMLCanvasElement;
  setSize(width: number, height: number, style: boolean): void;
  setViewport(x: number, y: number, width: number, height: number): void;
  setScissor(x: number, y: number, width: number, height: number): void;
  setScissorTest(on: boolean): void;
  render(scene: Scene, camera: Camera): void;
  /** Prepares every shader in the scene, shown yet or not. */
  compile?(scene: Scene, camera: Camera): unknown;
  dispose(): void;
  forceContextLoss(): void;
}

export interface StageOptions {
  makeRenderer?: () => Renderer;
  raf?: (cb: (now: number) => void) => number;
  caf?: (id: number) => void;
}

/** The largest side of one drawing, in device pixels. */
const MAX_SIDE = 4096;
/** How long a lost context gets to come back before a new renderer is made. */
const PATIENCE = 1000;

function webgl(): Renderer {
  const canvas = document.createElement('canvas');
  let r: WebGLRenderer;
  try {
    r = new WebGLRenderer({ canvas, antialias: true, alpha: true, stencil: false });
  } catch {
    throw new Error('3D drawing could not start on this Mac.');
  }
  r.setPixelRatio(1);
  r.setClearColor(new Color(0), 0);
  r.shadowMap.enabled = false;
  // Compile errors are for the preview; checking them makes the first frame wait.
  r.debug.checkShaderErrors = Boolean(import.meta.env?.DEV);
  return r;
}

export class Stage {
  private renderer: Renderer | null = null;
  private readonly views = new Set<Drawable>();
  private readonly waiting = new Set<Drawable>();
  private tick = 0;
  private width = 0;
  private height = 0;
  private lost = false;
  private timer: ReturnType<typeof setTimeout> | undefined;
  private readonly makeRenderer: () => Renderer;
  private readonly raf: (cb: (now: number) => void) => number;
  private readonly caf: (id: number) => void;

  constructor(o: StageOptions = {}) {
    this.makeRenderer = o.makeRenderer ?? webgl;
    this.raf = o.raf ?? ((cb) => requestAnimationFrame(cb));
    this.caf = o.caf ?? ((id) => cancelAnimationFrame(id));
  }

  /** Whether a frame is due, for measuring that a still lesson costs nothing. */
  get busy(): boolean {
    return this.tick !== 0;
  }
  get live(): boolean {
    return this.renderer !== null;
  }

  add(view: Drawable): void {
    // Fails here, before anything is kept, when the Mac cannot draw in 3D.
    if (!this.renderer) this.start();
    this.views.add(view);
    // Now, while nothing moves, and not when a hidden piece first appears in the middle of being built.
    if (!this.lost) this.renderer!.compile?.(view.scene, view.camera);
  }

  remove(view: Drawable): void {
    this.views.delete(view);
    this.rest(view);
    if (!this.views.size) this.stop();
  }

  /** Asks for frames until the view says it is still. */
  request(view: Drawable): void {
    if (!this.views.has(view)) return;
    this.waiting.add(view);
    if (!this.tick && !this.lost) this.tick = this.raf(this.loop);
  }

  rest(view: Drawable): void {
    this.waiting.delete(view);
    if (!this.waiting.size && this.tick) {
      this.caf(this.tick);
      this.tick = 0;
    }
  }

  private readonly loop = (now: number): void => {
    this.tick = 0;
    for (const view of [...this.waiting]) {
      if (this.lost) break;
      let more = false;
      try {
        more = view.frame(now);
      } catch (e) {
        // One bad model must not stop the others.
        console.error(e);
      }
      if (!more) this.waiting.delete(view);
    }
    if (this.waiting.size && !this.tick && !this.lost) this.tick = this.raf(this.loop);
  };

  /** Draws the view and copies it onto `to`, which is `width` by `height` device pixels. */
  draw(view: Drawable, to: CanvasRenderingContext2D, width: number, height: number): void {
    const r = this.renderer;
    if (!r || this.lost) return;
    const w = Math.min(MAX_SIDE, width), h = Math.min(MAX_SIDE, height);
    if (w > this.width || h > this.height) {
      // Only ever grows, in steps, so models of many sizes do not keep remaking the buffer.
      this.width = Math.max(this.width, Math.ceil(w / 128) * 128);
      this.height = Math.max(this.height, Math.ceil(h / 128) * 128);
      r.setSize(this.width, this.height, false);
    }
    r.setViewport(0, 0, w, h);
    r.setScissor(0, 0, w, h);
    r.setScissorTest(true);
    r.render(view.scene, view.camera);
    to.clearRect(0, 0, width, height);
    to.drawImage(r.domElement, 0, this.height - h, w, h, 0, 0, width, height);
  }

  private start(): void {
    const r = this.makeRenderer();
    this.renderer = r;
    this.width = this.height = 0;
    this.lost = false;
    r.domElement.addEventListener('webglcontextlost', this.onLost);
    r.domElement.addEventListener('webglcontextrestored', this.onRestored);
  }

  private stop(): void {
    const r = this.renderer;
    clearTimeout(this.timer);
    if (this.tick) this.caf(this.tick);
    this.tick = 0;
    this.waiting.clear();
    if (!r) return;
    const gone = this.lost;
    this.renderer = null;
    this.lost = false;
    r.domElement.removeEventListener('webglcontextlost', this.onLost);
    r.domElement.removeEventListener('webglcontextrestored', this.onRestored);
    r.dispose();
    if (!gone) r.forceContextLoss();
    r.domElement.width = r.domElement.height = 0;
  }

  private readonly onLost = (e: Event): void => {
    e.preventDefault();
    this.lost = true;
    if (this.tick) this.caf(this.tick);
    this.tick = 0;
    clearTimeout(this.timer);
    this.timer = setTimeout(() => {
      if (!this.lost || !this.views.size) return;
      this.stop();
      try {
        this.start();
      } catch {
        return; // The last picture stays on every canvas.
      }
      this.redraw();
    }, PATIENCE);
  };

  private readonly onRestored = (): void => {
    clearTimeout(this.timer);
    this.lost = false;
    this.redraw();
  };

  private redraw(): void {
    for (const v of this.views) this.request(v);
  }
}

export const stage = new Stage();
