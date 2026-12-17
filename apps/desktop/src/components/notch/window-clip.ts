/*
 * At idle the notch window shrinks to the camera housing (src-tauri notch.rs
 * `notch_idle`): a window over a playing video, even a see-through one, stops
 * macOS from sending the video straight to the display, and it stutters. The
 * page keeps its whole size and place on screen; only the window around it
 * shrinks, so nothing it draws moves.
 *
 * This decides when the page says so, and when it may draw more than the
 * idle shape: once the shape has settled at idle for IDLE_CLIP_MS the page
 * says it is idle; before it draws anything else it asks for the whole window
 * and keeps the idle shape until the app says the window is whole (or
 * WHOLE_WAIT_MS pass). A timer runs only at those two moments: at idle with
 * the window shrunk, nothing is scheduled at all.
 */

/** After the shape settles at idle, this long before the window may shrink: longer than any motion of the shape. */
export const IDLE_CLIP_MS = 900;
/** Leaving idle waits at most this long for the app to make the window whole. */
export const WHOLE_WAIT_MS = 80;

export interface ClipDeps {
  /** `notch_idle`: resolves to whether the window is shrunk now. */
  idle(idle: boolean): Promise<boolean>;
  set(fn: () => void, ms: number): unknown;
  clear(id: unknown): void;
  /** The window is whole (true) or shrunk (false) now: the page may draw more than the idle shape only when whole. */
  changed(whole: boolean): void;
}

export class WindowClip {
  whole = true;
  private wantsIdle = false;
  private timer: unknown = null;
  private turn = 0;

  constructor(private readonly deps: ClipDeps) {}

  /** Timers scheduled now (0 or 1). */
  get pending(): number {
    return this.timer === null ? 0 : 1;
  }

  /** What the page wants to draw: the idle shape (true) or anything else. */
  want(idle: boolean): void {
    if (idle === this.wantsIdle && (idle || this.whole)) return;
    this.wantsIdle = idle;
    this.cancel();
    const turn = ++this.turn;
    if (idle) {
      if (!this.whole) return;
      this.timer = this.deps.set(() => {
        this.timer = null;
        void this.deps
          .idle(true)
          .then((clipped) => {
            if (turn === this.turn) this.set(!clipped);
          })
          .catch(() => undefined);
      }, IDLE_CLIP_MS);
      return;
    }
    const go = () => {
      if (turn !== this.turn) return;
      this.cancel();
      this.set(true);
    };
    // Always said, so the app knows the page is not idle even when it already believes the window whole.
    void this.deps.idle(false).then(go, go);
    if (!this.whole) this.timer = this.deps.set(go, WHOLE_WAIT_MS);
  }

  /** The app shrank the window or made it whole by itself (`notch-clip`, the pointer came near or left). */
  clipped(clipped: boolean): void {
    // Whole again under a still-idle page, it shrinks again once the pointer has gone: the app decides that, no timer here.
    this.set(!clipped);
  }

  /** The display the page may draw now. */
  shows<T extends string>(wanted: T, idle: T): T {
    return wanted === idle || this.whole ? wanted : idle;
  }

  dispose(): void {
    this.cancel();
    this.turn++;
  }

  private set(whole: boolean): void {
    if (this.whole === whole) return;
    this.whole = whole;
    this.deps.changed(whole);
  }

  private cancel(): void {
    if (this.timer !== null) this.deps.clear(this.timer);
    this.timer = null;
  }
}
