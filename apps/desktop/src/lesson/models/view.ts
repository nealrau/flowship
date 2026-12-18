/*
 * One model on one canvas: turning it, lighting a part, building it up, and
 * saying where a part is. What the model looks like comes from a builder
 * (build/*.ts) as a Built.
 */
import { Group, Mesh, type Object3D, PerspectiveCamera, Quaternion, Raycaster, Scene, Vector2, Vector3 } from 'three';
import type { ModelOptions, ModelPart, ModelView } from './types';
import { type Frame, aim, project } from './camera';
import { type Ink, Kit, uniform } from './kit';
import { matchParts, type Named } from './match';
import { INK, PAPER, css } from './paint';
import { Shadows } from './shadow';
import type { Drawable, Stage } from './stage';

export interface Part extends Named {
  /** The part's middle: a point in this object's space (its origin when left out). */
  anchor: Object3D;
  offset?: Vector3;
  radius: number;
  /** The materials that are this part, lit while the rest dims. */
  inks: Ink[];
  /** Left out of the list the board shows, but still found by name. */
  quiet?: boolean;
}

/** One step of building the model: `set` gets 0 to 1. `at`: when it begins, 0 to 1. */
export interface Step {
  at: number;
  set(amount: number): void;
}

/** A word beside a part. */
export interface Tag {
  text: string;
  anchor: Object3D;
  offset?: Vector3;
  /** The part's radius, so the word starts outside it. */
  radius: number;
  /** Dims with this part. */
  part?: string;
  /** `out`: away from the middle of the picture; `at`: centred on the point; `up`, `down`: above, below; `call`: in the margin, with a line to the part. */
  side?: 'out' | 'at' | 'up' | 'down' | 'call';
  small?: boolean;
  /** When it appears as the model is built. */
  step?: number;
  /** Only while its part is lit. */
  asked?: boolean;
}

export interface Built {
  root: Object3D;
  parts: Part[];
  /** Names that mean several parts at once ("lone pairs"), for the list. */
  groups?: ModelPart[];
  summary: string;
  frame: Frame;
  /** `free` turns any way; `upright` turns about its axis and tips a little. */
  turns: 'free' | 'upright';
  /** Starting turn in radians. */
  yaw?: number;
  pitch?: number;
  steps: Step[];
  tags?: Tag[];
  /** Objects that rest a soft shadow on the table, with their radius. */
  casters?: { object: Object3D; radius: number; offset?: Vector3 }[];
  /** Height of the table; a little under the frame when left out. */
  floor?: number;
  /** Runs a demonstration: puts everything where it is at `t` seconds. */
  tick?(t: number): void;
  /** Called before each drawing, once everything is in its place. */
  before?(camera: PerspectiveCamera): void;
  /** The moment to show when motion is reduced. */
  still?: number;
  /** Turns slowly until touched (radians a second). */
  spin?: number;
  /** Square brackets and a charge around these atoms. */
  brackets?: { text: string; around: { object: Object3D; radius: number }[] };
  pad?: [number, number];
}

const X = new Vector3(1, 0, 0);
const Y = new Vector3(0, 1, 0);
const TIP: [number, number] = [-0.35, 1.3];
const ease = (t: number) => 1 - (1 - t) ** 3;
const clamp = (v: number, low: number, high: number) => Math.min(high, Math.max(low, v));
/** Each step of the building takes this share of the whole. */
const SHARE = 0.34;

interface Gesture extends Event {
  scale: number;
}

export class View implements ModelView, Drawable {
  readonly scene = new Scene();
  readonly camera = new PerspectiveCamera();
  readonly parts: readonly ModelPart[];
  readonly summary: string;

  private readonly ctx: CanvasRenderingContext2D;
  private readonly root = new Group();
  private readonly shadows: Shadows | null;
  private readonly listeners = new AbortController();
  private readonly watcher: IntersectionObserver | null = null;
  /** Where the shadow lies, when it must fit in the picture too. */
  private readonly floor: number | undefined;
  private width = 0;
  private height = 0;

  private readonly home = new Quaternion();
  private readonly turn = new Quaternion();
  private goal: Quaternion | null = null;
  private tip = 0;
  private zoom = 1;
  private zoomGoal = 1;
  private spinX = 0;
  private spinY = 0;

  private reduced: boolean;
  private paused = false;
  private away = false;
  private gone = false;
  private built: number | null = null;
  private buildFor = 0;
  private last = 0;
  private clock = 0;
  private turningBy = 0;
  private spinning: boolean;

  private lit: Set<Part> | null = null;
  private picked: Part | null = null;
  private readonly onPick: ModelOptions['onPick'];
  private drag: { id: number; x: number; y: number; at: number; moved: number } | null = null;

  constructor(
    private readonly canvas: HTMLCanvasElement,
    private readonly model: Built,
    private readonly kit: Kit,
    private readonly stage: Stage,
    options: ModelOptions,
  ) {
    const ctx = canvas.getContext('2d');
    if (!ctx) throw new Error('3D drawing could not start on this Mac.');
    this.ctx = ctx;
    this.summary = model.summary;
    this.parts = [...model.parts.filter((p) => !p.quiet).map(({ id, label }) => ({ id, label })), ...(model.groups ?? [])];
    this.reduced = options.reducedMotion;
    this.onPick = options.onPick;
    this.spinning = Boolean(model.spin);
    this.tip = model.pitch ?? 0;
    this.home.setFromAxisAngle(X, this.tip).multiply(new Quaternion().setFromAxisAngle(Y, model.yaw ?? 0));
    this.turn.copy(this.home);
    this.root.add(model.root);
    this.scene.add(this.root);
    const f = model.frame;
    const floor = model.floor ?? -(f.kind === 'ball' ? f.r : f.kind === 'drum' ? f.h : f.y) * 1.02;
    this.floor = model.casters?.length ? floor : undefined;
    this.shadows = model.casters?.length ? new Shadows(kit, model.casters, floor, f.kind === 'box' ? f.x : f.r) : null;
    if (this.shadows) (model.turns === 'free' ? this.scene : this.root).add(this.shadows.mesh);
    stage.add(this);

    model.tick?.(this.reduced ? (model.still ?? 0) : 0);
    this.measure(canvas.clientWidth || canvas.width || 300, canvas.clientHeight || canvas.height || 200);
    canvas.setAttribute('role', 'img');
    canvas.setAttribute('aria-label', model.summary);
    canvas.tabIndex = 0;
    this.listen();
    if (typeof IntersectionObserver !== 'undefined') {
      this.watcher = new IntersectionObserver(([e]) => {
        this.away = !e!.isIntersecting;
        if (this.away) this.stage.rest(this);
        else this.wake();
      });
      this.watcher.observe(canvas);
    }
    this.wake();
  }

  /* ------------------------------------------------------------- contract */

  reveal(ms: number): void {
    if (this.gone) return;
    if (ms <= 0 || this.reduced) {
      this.built = null;
      this.build(1);
    } else {
      this.built = 0;
      this.buildFor = ms;
      this.clock = 0;
      this.build(0);
    }
    this.last = 0;
    this.wake();
  }

  light(part: string | null): void {
    if (this.gone) return;
    const found = part ? matchParts(this.model.parts, part) : [];
    this.lit = found.length ? new Set(found) : null;
    if (this.lit) {
      this.spinning = false;
      this.face([...this.lit]);
    }
    this.wake();
  }

  locate(part: string): { x: number; y: number; r: number } | null {
    if (this.gone || !this.width) return null;
    const found = matchParts(this.model.parts, part);
    if (!found.length) return null;
    this.pose();
    // Of several with the same name, the nearest one: a pencil can only circle one.
    const places = found.map((p) => project(this.camera, this.middle(p), p.radius, this.width, this.height)).filter((p) => p !== null);
    const near = places.sort((a, b) => a.depth - b.depth)[0];
    return near ? { x: near.x, y: near.y, r: near.r } : null;
  }

  resize(width: number, height: number): void {
    if (this.gone || !(width > 0 && height > 0)) return;
    this.measure(width, height);
    this.wake();
  }

  setTheme(dark: boolean): void {
    if (this.gone || dark === this.kit.dark) return;
    this.kit.theme(dark);
    this.wake();
  }

  setReducedMotion(on: boolean): void {
    if (this.gone || on === this.reduced) return;
    this.reduced = on;
    if (on) {
      this.spinX = this.spinY = 0;
      if (this.built !== null) this.reveal(0);
      this.model.tick?.(this.model.still ?? this.clock);
    }
    this.last = 0;
    this.wake();
  }

  pause(): void {
    this.paused = true;
    this.stage.rest(this);
  }

  resume(): void {
    this.paused = false;
    this.last = 0;
    this.wake();
  }

  dispose(): void {
    if (this.gone) return;
    this.gone = true;
    this.listeners.abort();
    this.watcher?.disconnect();
    this.kit.dispose();
    this.scene.clear();
    this.stage.remove(this);
  }

  /* --------------------------------------------------------------- frames */

  private wake(): void {
    if (!this.gone && !this.paused && !this.away) this.stage.request(this);
  }

  private measure(width: number, height: number): void {
    this.width = width;
    this.height = height;
    this.kit.resize(width, height);
    this.frameUp();
  }

  private frameUp(): void {
    // Words may take some of the width, never most of it.
    const [x, y] = this.model.pad ?? [14, 14];
    aim(this.camera, this.model.frame, this.width, this.height, [Math.min(x, this.width * 0.2), y], this.zoom, this.model.turns === 'upright' ? (this.model.pitch ?? 0) : 0, this.floor);
  }

  frame(now: number): boolean {
    if (this.gone || this.paused || this.away) return false;
    const dt = this.last ? Math.min(0.05, (now - this.last) / 1000) : 1 / 60;
    this.last = now;
    const moving = [this.stepBuild(dt), this.stepTurn(dt), this.stepInks(dt), this.stepRun(dt)].some(Boolean);
    this.paint();
    if (!moving) this.last = 0;
    return moving;
  }

  private stepBuild(dt: number): boolean {
    if (this.built === null) return false;
    this.built = Math.min(1, this.built + (dt * 1000) / this.buildFor);
    this.build(this.built);
    if (this.built < 1) return true;
    this.built = null;
    return false;
  }

  /** Shows the model built as far as `amount`, from 0 to 1. */
  private build(amount: number): void {
    for (const s of this.model.steps) s.set(ease(clamp((amount - s.at * (1 - SHARE)) / SHARE, 0, 1)));
    // A few degrees of turn while it is being built, so it is seen to be solid.
    this.turningBy = this.built === null ? 0 : -0.3 * (1 - amount) ** 2;
  }

  private tagShown(tag: Tag): number {
    return this.built === null ? 1 : ease(clamp((this.built - (tag.step ?? 0.8) * (1 - SHARE)) / SHARE, 0, 1));
  }

  private stepTurn(dt: number): boolean {
    let moving = false;
    if (this.goal) {
      this.turn.slerp(this.goal, this.reduced ? 1 : 1 - Math.exp(-dt * 7));
      if (this.turn.angleTo(this.goal) < 0.002) {
        this.turn.copy(this.goal);
        this.goal = null;
      } else moving = true;
    } else if (!this.drag && (this.spinX || this.spinY)) {
      this.rotate(this.spinX * dt, this.spinY * dt);
      const keep = Math.exp(-dt / 0.32);
      this.spinX *= keep;
      this.spinY *= keep;
      if (Math.hypot(this.spinX, this.spinY) < 0.02) this.spinX = this.spinY = 0;
      else moving = true;
    }
    if (this.spinning && !this.reduced && !this.drag && this.built === null) {
      this.rotate(this.model.spin! * dt, 0);
      moving = true;
    }
    if (this.zoom !== this.zoomGoal) {
      this.zoom += (this.zoomGoal - this.zoom) * (this.reduced ? 1 : 1 - Math.exp(-dt * 12));
      if (Math.abs(this.zoom - this.zoomGoal) < 0.002) this.zoom = this.zoomGoal;
      else moving = true;
      this.frameUp();
    }
    return moving;
  }

  private stepInks(dt: number): boolean {
    const lit = this.lit && new Set([...this.lit].flatMap((p) => p.inks));
    const go = this.reduced ? 1 : 1 - Math.exp(-dt * 9);
    let moving = false;
    const toward = (u: { value: number }, want: number) => {
      if (u.value === want) return;
      u.value += (want - u.value) * go;
      if (Math.abs(u.value - want) < 0.004) u.value = want;
      else moving = true;
    };
    for (const ink of this.kit.inks) {
      toward(uniform(ink, 'uDim'), lit && !lit.has(ink) && !ink.userData.bare ? 1 : 0);
      if (ink.userData.rest !== undefined) {
        toward(uniform(ink, 'uRest'), lit?.has(ink) ? 1 : (ink.userData.rest as number));
        ink.visible = uniform(ink, 'uRest').value > 0.004;
      }
      if (ink.userData.width) toward(uniform(ink, 'uWidth'), (ink.userData.width as number) + (this.picked?.inks.includes(ink) ? 1.6 : 0));
    }
    return moving;
  }

  private stepRun(dt: number): boolean {
    const { tick } = this.model;
    if (!tick || this.reduced) return false;
    this.clock += dt;
    tick(this.clock);
    return true;
  }

  private pose(): void {
    this.root.quaternion.copy(this.turn);
    if (this.turningBy) this.root.quaternion.multiply(new Quaternion().setFromAxisAngle(Y, this.turningBy));
    this.scene.updateMatrixWorld();
  }

  private paint(): void {
    const { canvas, ctx, width, height } = this;
    const dpr = Math.min(3, globalThis.devicePixelRatio || 1);
    const w = Math.round(width * dpr), h = Math.round(height * dpr);
    if (canvas.width !== w || canvas.height !== h) {
      canvas.width = w;
      canvas.height = h;
    }
    this.pose();
    this.model.before?.(this.camera);
    this.shadows?.update(this.kit.dark);
    ctx.setTransform(1, 0, 0, 1, 0, 0);
    this.stage.draw(this, ctx, w, h);
    ctx.setTransform(dpr, 0, 0, dpr, 0, 0);
    this.brackets();
    this.tags();
  }

  /* ---------------------------------------------- what is written on it */

  private brackets(): void {
    const b = this.model.brackets;
    if (!b) return;
    const shown = this.built === null ? 1 : ease(clamp((this.built - 0.75) / 0.25, 0, 1));
    if (shown <= 0) return;
    let x0 = Infinity, x1 = -Infinity, y0 = Infinity, y1 = -Infinity;
    const at = new Vector3();
    for (const { object, radius } of b.around) {
      const p = project(this.camera, object.getWorldPosition(at), radius, this.width, this.height);
      if (!p) continue;
      x0 = Math.min(x0, p.x - p.r);
      x1 = Math.max(x1, p.x + p.r);
      y0 = Math.min(y0, p.y - p.r);
      y1 = Math.max(y1, p.y + p.r);
    }
    if (x0 > x1) return;
    const { ctx } = this;
    const gap = 9, arm = 7;
    const dim = this.lit ? 0.35 : 1;
    ctx.strokeStyle = ctx.fillStyle = css(INK, this.kit.dark, shown * dim);
    ctx.lineWidth = 1.5;
    ctx.lineJoin = 'miter';
    ctx.beginPath();
    for (const [x, d] of [[x0 - gap, 1], [x1 + gap, -1]] as const) {
      ctx.moveTo(x + d * arm, y0 - gap);
      ctx.lineTo(x, y0 - gap);
      ctx.lineTo(x, y1 + gap);
      ctx.lineTo(x + d * arm, y1 + gap);
    }
    ctx.stroke();
    ctx.font = `600 15px ${this.kit.font}`;
    ctx.textAlign = 'left';
    ctx.textBaseline = 'alphabetic';
    ctx.fillText(b.text, x1 + gap + 5, y0 - gap + 9);
  }

  private tags(): void {
    const { ctx, width, height, kit } = this;
    const placed: { x: number; y: number; w: number; h: number }[] = [];
    const at = new Vector3();
    const middle = project(this.camera, new Vector3(), 0, width, height)!;
    const f = this.model.frame;
    const edge = project(this.camera, new Vector3(), f.kind === 'box' ? f.x : f.r, width, height)?.r ?? width / 2;
    let left = 0, right = 0;
    const tags = (this.model.tags ?? [])
      .map((tag) => {
        const p = project(this.camera, tag.anchor.localToWorld(at.copy(tag.offset ?? ORIGIN)), tag.radius, width, height);
        return p && { tag, p };
      })
      .filter((t) => t !== null)
      .sort((a, b) => a.p.depth - b.p.depth);
    for (const { tag, p } of tags) {
      const isLit = !this.lit || (tag.part !== undefined && [...this.lit].some((l) => l.id === tag.part));
      if (tag.asked && !(this.lit && isLit)) continue;
      const alpha = this.tagShown(tag) * (isLit ? 1 : 0.28);
      if (alpha < 0.01) continue;
      const size = tag.small ? 11.5 : 13;
      ctx.font = `${tag.small ? 500 : 600} ${size}px ${kit.font}`;
      const w = ctx.measureText(tag.text).width, h = size * 1.25;
      const side = tag.side ?? 'out';
      let x = p.x, y = p.y, line = false;
      if (side === 'up') y -= p.r + h * 0.75;
      else if (side === 'down') y += p.r + h * 0.75;
      else if (side === 'out') {
        // Away from the middle, so the words ring the model instead of covering it.
        let dx = p.x - middle.x, dy = p.y - middle.y;
        const l = Math.hypot(dx, dy);
        if (l < 6) (dx = 0.8), (dy = -0.6);
        else (dx /= l), (dy /= l);
        const reach = p.r + (tag.small ? 4 : 8);
        x = p.x + dx * reach + (dx * w) / 2;
        y = p.y + dy * reach + (dy * h) / 2;
      } else if (side === 'call') {
        // The nearer margin, or the emptier one for a part in the middle.
        const off = p.x - middle.x;
        const toRight = Math.abs(off) > edge * 0.15 ? off > 0 : right <= left;
        if (toRight) right++;
        else left++;
        x = middle.x + (toRight ? 1 : -1) * (edge + 12 + w / 2);
        line = true;
      }
      x = clamp(x, w / 2 + 4, width - w / 2 - 4);
      y = clamp(y, h / 2 + 2, height - h / 2 - 2);
      // Words never sit on each other: step away from the one in the way.
      for (let tries = 0; tries < 8; tries++) {
        const hit = placed.find((o) => Math.abs(o.x - x) < (o.w + w) / 2 + 4 && Math.abs(o.y - y) < (o.h + h) / 2);
        if (!hit) break;
        const down = y >= hit.y;
        y = hit.y + (down ? 1 : -1) * ((hit.h + h) / 2 + 1);
        if (y < h / 2 || y > height - h / 2) y = hit.y + (down ? -1 : 1) * ((hit.h + h) / 2 + 1);
      }
      placed.push({ x, y, w, h });
      if (line) {
        const ex = clamp(p.x, x - w / 2 - 2, x + w / 2 + 2), ey = clamp(p.y, y - h / 2, y + h / 2);
        const l = Math.hypot(ex - p.x, ey - p.y);
        if (l > 5) {
          const from = Math.min(p.r * 0.7, l * 0.6);
          ctx.strokeStyle = css(INK, kit.dark, alpha * 0.6);
          ctx.lineWidth = 1;
          ctx.beginPath();
          ctx.moveTo(p.x + ((ex - p.x) / l) * from, p.y + ((ey - p.y) / l) * from);
          ctx.lineTo(ex, ey);
          ctx.stroke();
        }
      }
      ctx.textAlign = 'center';
      ctx.textBaseline = 'middle';
      ctx.lineJoin = 'round';
      ctx.lineWidth = 3.5;
      ctx.strokeStyle = css(PAPER, kit.dark, alpha * 0.9);
      ctx.strokeText(tag.text, x, y);
      ctx.fillStyle = css(INK, kit.dark, alpha);
      ctx.fillText(tag.text, x, y);
    }
  }

  /* -------------------------------------------------------------- turning */

  private rotate(yaw: number, pitch: number): void {
    if (this.model.turns === 'upright') {
      const to = clamp(this.tip + pitch, ...TIP);
      this.turn.premultiply(new Quaternion().setFromAxisAngle(X, -this.tip)).premultiply(new Quaternion().setFromAxisAngle(Y, yaw)).premultiply(new Quaternion().setFromAxisAngle(X, to));
      this.tip = to;
    } else this.turn.premultiply(new Quaternion().setFromAxisAngle(Y, yaw)).premultiply(new Quaternion().setFromAxisAngle(X, pitch));
    this.turn.normalize();
  }

  /** Caught half way through a turn: an upright model stands straight again from where it is. */
  private level(): void {
    if (this.model.turns !== 'upright') return;
    const up = Y.clone().applyQuaternion(this.turn);
    this.tip = clamp(Math.atan2(up.z, up.y), ...TIP);
    const right = X.clone().applyQuaternion(this.turn).applyAxisAngle(X, -this.tip);
    this.turn.setFromAxisAngle(X, this.tip).multiply(new Quaternion().setFromAxisAngle(Y, Math.atan2(-right.z, right.x)));
  }

  private steer(yaw: number, pitch: number): void {
    const now = this.turn.clone();
    if (this.goal) this.turn.copy(this.goal);
    this.rotate(yaw, pitch);
    this.goal = this.turn.clone();
    this.turn.copy(now);
    this.spinX = this.spinY = 0;
    this.spinning = false;
    this.wake();
  }

  private goHome(): void {
    this.goal = this.home.clone();
    this.tip = this.model.pitch ?? 0;
    this.spinX = this.spinY = 0;
    this.zoomGoal = 1;
    this.wake();
  }

  private middle(p: Part): Vector3 {
    return p.anchor.localToWorld((p.offset ?? ORIGIN).clone());
  }

  /** Turns the model only when every one of these is behind something. */
  private face(parts: Part[]): void {
    this.pose();
    const own = (p: Part) => new Set(p.inks);
    const seen = parts.some((p) => {
      const at = this.middle(p);
      const eye = this.camera.position;
      const ray = new Raycaster(eye, at.clone().sub(eye).normalize());
      const hit = ray.intersectObjects(this.solids(), false)[0];
      const depth = eye.distanceTo(at);
      const mine = own(p);
      return !hit || mine.has((hit.object as Mesh).material as Ink) || hit.distance > depth - p.radius * 0.4;
    });
    if (seen) return;
    const part = parts.map((p) => ({ p, d: this.middle(p).distanceTo(this.camera.position) })).sort((a, b) => a.d - b.d)[0]!.p;
    const to = this.middle(part);
    if (to.length() < part.radius * 0.5) return;
    if (this.model.turns === 'upright') {
      // Round the axis only, to a little left of the middle.
      this.steer(wrap(-0.35 - Math.atan2(to.x, to.z)), 0);
    } else {
      const front = new Vector3(-0.32, 0.3, 1).normalize();
      this.goal = new Quaternion().setFromUnitVectors(to.clone().normalize(), front).multiply(this.turn);
      this.spinX = this.spinY = 0;
    }
  }

  private solids(): Object3D[] {
    const out: Object3D[] = [];
    this.root.traverseVisible((o) => {
      if (o instanceof Mesh && !o.userData.ghost && (o.material as Ink).visible) out.push(o);
    });
    return out;
  }

  /* ------------------------------------------------------------ the hands */

  private listen(): void {
    const { canvas } = this;
    const on = <E extends Event>(type: string, f: (e: E) => void, passive = true) => canvas.addEventListener(type, f as EventListener, { signal: this.listeners.signal, passive });
    canvas.style.cursor = 'grab';
    canvas.style.touchAction = 'none';

    on<PointerEvent>('pointerdown', (e) => {
      if (e.button !== 0 || this.drag) return;
      canvas.setPointerCapture?.(e.pointerId);
      this.drag = { id: e.pointerId, x: e.clientX, y: e.clientY, at: e.timeStamp, moved: 0 };
      this.spinX = this.spinY = 0;
      if (this.goal) this.level();
      this.goal = null;
      this.spinning = false;
    });
    on<PointerEvent>('pointermove', (e) => {
      const d = this.drag;
      if (!d || d.id !== e.pointerId) return;
      const dx = e.clientX - d.x, dy = e.clientY - d.y;
      d.moved += Math.hypot(dx, dy);
      if (d.moved < 4) return;
      canvas.style.cursor = 'grabbing';
      const k = 5.2 / Math.max(180, Math.min(this.width, this.height));
      this.rotate(dx * k, dy * k);
      const dt = Math.max(1, e.timeStamp - d.at) / 1000;
      this.spinX = this.spinX * 0.4 + ((dx * k) / dt) * 0.6;
      this.spinY = this.spinY * 0.4 + ((dy * k) / dt) * 0.6;
      Object.assign(d, { x: e.clientX, y: e.clientY, at: e.timeStamp });
      this.wake();
    });
    const up = (e: PointerEvent) => {
      const d = this.drag;
      if (!d || d.id !== e.pointerId) return;
      this.drag = null;
      canvas.style.cursor = 'grab';
      // Held still before letting go: it stays where it was put.
      if (this.reduced || e.timeStamp - d.at > 70) this.spinX = this.spinY = 0;
      const fast = Math.hypot(this.spinX, this.spinY);
      if (fast > 9) (this.spinX *= 9 / fast), (this.spinY *= 9 / fast);
      if (d.moved < 4 && e.type === 'pointerup') this.pick(e);
      this.wake();
    };
    on<PointerEvent>('pointerup', up);
    on<PointerEvent>('pointercancel', up);
    on<MouseEvent>('dblclick', () => this.goHome());
    on<WheelEvent>(
      'wheel',
      (e) => {
        // The board scrolls under the pointer until the learner has chosen this model.
        if (!e.ctrlKey && document.activeElement !== canvas) return;
        if (this.zoomBy(Math.exp(-e.deltaY * (e.deltaMode ? 0.05 : 1) * (e.ctrlKey ? 0.012 : 0.0025))) || e.ctrlKey) e.preventDefault();
      },
      false,
    );
    // WebKit tells a trackpad pinch by its own events.
    let from = 1;
    on<Gesture>('gesturestart', (e) => (e.preventDefault(), (from = this.zoomGoal)), false);
    on<Gesture>('gesturechange', (e) => (e.preventDefault(), this.zoomBy((from * e.scale) / this.zoomGoal)), false);
    on<Gesture>('gestureend', (e) => e.preventDefault(), false);
    on<KeyboardEvent>(
      'keydown',
      (e) => {
        if (e.metaKey || e.ctrlKey || e.altKey) return;
        const step = 0.26;
        if (e.key === 'ArrowLeft') this.steer(-step, 0);
        else if (e.key === 'ArrowRight') this.steer(step, 0);
        else if (e.key === 'ArrowUp') this.steer(0, -step);
        else if (e.key === 'ArrowDown') this.steer(0, step);
        else if (e.key === '+' || e.key === '=') this.zoomBy(1.2);
        else if (e.key === '-' || e.key === '_') this.zoomBy(1 / 1.2);
        else if (e.key === '0' || e.key === 'Home') this.goHome();
        else return;
        e.preventDefault();
        e.stopPropagation();
      },
      false,
    );
  }

  /** Returns false at the end of its range, so the wheel goes on to the board. */
  private zoomBy(by: number): boolean {
    const to = clamp(this.zoomGoal * by, 0.6, 4);
    if (Math.abs(to - this.zoomGoal) < 1e-4) return false;
    this.zoomGoal = to;
    this.wake();
    return true;
  }

  private pick(e: PointerEvent): void {
    const box = this.canvas.getBoundingClientRect();
    if (!box.width || !box.height) return;
    this.pose();
    const ray = new Raycaster();
    ray.setFromCamera(new Vector2(((e.clientX - box.left) / box.width) * 2 - 1, 1 - ((e.clientY - box.top) / box.height) * 2), this.camera);
    const hit = ray.intersectObjects(this.solids(), false)[0];
    const ink = hit && ((hit.object as Mesh).material as Ink);
    // The smallest part that holds what was hit: an atom, not "lone pairs" or "all atoms".
    const part = ink ? (this.model.parts.filter((p) => p.inks.includes(ink)).sort((a, b) => a.inks.length - b.inks.length)[0] ?? null) : null;
    this.picked = part && part !== this.picked ? part : null;
    this.onPick?.(this.picked && { id: this.picked.id, label: this.picked.label });
  }
}

const ORIGIN = new Vector3();
const wrap = (a: number) => Math.atan2(Math.sin(a), Math.cos(a));
