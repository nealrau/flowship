/*
 * Keeps what Flow is drawing in view: the board scrolls like a page pulled
 * gently by a spring, only when the pen leaves the comfortable middle. The
 * learner scrolling up stops it until they come back.
 */
import type { Clock } from '../player';
import type { Box } from './geometry';

/** Where the spring has settled enough to stop. */
const REST_PX = 0.4;
const REST_SPEED = 6;
/** Critically damped: no bounce. */
const STIFFNESS = 46;

export class Camera {
  private target: number | null = null;
  private y = 0;
  private speed = 0;
  private cancel: (() => void) | null = null;
  private last = 0;
  private wrote = -1;
  private stay = false;
  following = true;

  constructor(
    private readonly scroller: HTMLElement,
    private readonly clock: Clock,
    private readonly still: () => boolean,
    private readonly onFollow: (following: boolean) => void,
  ) {
    scroller.addEventListener('wheel', this.onWheel, { passive: true });
    scroller.addEventListener('scroll', this.onScroll, { passive: true });
  }

  /** Brings a part of the board into view. `whole`: all of it when it fits, not just its edge. */
  watch(b: Box, top: number): void {
    const view = this.scroller.clientHeight;
    if (!view) return;
    const y = b.y + top;
    const now = this.target ?? this.scroller.scrollTop;
    const [over, under] = [view * 0.14, view * 0.82];
    let to = now;
    if (y + b.h > now + under) to = y + b.h - under;
    // A tall piece shows from its top.
    if (y < to + over) to = y - over;
    this.stay = true;
    this.go(Math.max(0, Math.min(to, this.scroller.scrollHeight - view)));
  }

  /** Keeps the pen in view while it works its way down a tall drawing. `y` is in the scroller. */
  keep(y: number): void {
    const view = this.scroller.clientHeight;
    const now = this.target ?? this.wrote;
    if (y > now + view * 0.84) this.go(Math.min(y - view * 0.6, this.scroller.scrollHeight - view));
    else if (y < now + view * 0.06) this.go(Math.max(0, y - view * 0.3));
  }

  /** The learner asked to come back to what Flow is doing. */
  follow(): void {
    this.setFollowing(true);
    if (this.target !== null) this.run();
  }

  private go(to: number): void {
    this.target = to;
    if (!this.following) return;
    if (this.still()) {
      this.put(to);
      return;
    }
    this.run();
  }

  private run(): void {
    if (this.cancel) return;
    this.y = this.scroller.scrollTop;
    this.last = this.clock.now();
    this.cancel = this.clock.frame(this.tick);
  }

  private tick = (): void => {
    this.cancel = null;
    if (this.target === null || !this.following) return;
    const now = this.clock.now();
    let dt = Math.min(0.1, (now - this.last) / 1000);
    this.last = now;
    // Small steps keep the spring steady on a slow frame.
    while (dt > 0) {
      const h = Math.min(dt, 1 / 120);
      this.speed += (STIFFNESS * (this.target - this.y) - 2 * Math.sqrt(STIFFNESS) * this.speed) * h;
      this.y += this.speed * h;
      dt -= h;
    }
    if (Math.abs(this.target - this.y) < REST_PX && Math.abs(this.speed) < REST_SPEED) {
      this.put(this.target);
      this.speed = 0;
      return;
    }
    this.put(this.y);
    this.cancel = this.clock.frame(this.tick);
  };

  private put(y: number): void {
    this.scroller.scrollTop = y;
    this.wrote = this.scroller.scrollTop;
  }

  private onWheel = (e: WheelEvent): void => {
    if (e.deltaY < 0 && this.scroller.scrollTop > 0) this.setFollowing(false);
  };

  private onScroll = (): void => {
    const y = this.scroller.scrollTop;
    if (Math.abs(y - this.wrote) < 2) return;
    // Scrolled by hand (a key, the scroll bar, a swipe).
    const home = this.target ?? 0;
    if (this.following && this.stay && y < home - 40 && !this.cancel) this.setFollowing(false);
    else if (!this.following && y > home - 60) this.setFollowing(true);
  };

  private setFollowing(on: boolean): void {
    if (on === this.following) return;
    this.following = on;
    this.speed = 0;
    if (!on) this.stop();
    this.onFollow(on);
  }

  stop(): void {
    this.cancel?.();
    this.cancel = null;
    this.speed = 0;
  }

  reset(): void {
    this.stop();
    this.target = null;
    this.stay = false;
    this.put(0);
    this.setFollowing(true);
  }

  dispose(): void {
    this.stop();
    this.scroller.removeEventListener('wheel', this.onWheel);
    this.scroller.removeEventListener('scroll', this.onScroll);
  }
}
