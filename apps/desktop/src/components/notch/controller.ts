/*
 * The notch page's behaviour, apart from how it looks: the pointer opens and
 * closes the panel (HoverMachine), and the chat field takes the keyboard only
 * when the person clicks into it.
 *
 * The rule this file keeps (and its tests check): hovering, opening and
 * closing call nothing that can take the keyboard. Only `fieldDown`, a click
 * into the chat field, asks for it:
 * - while Flow works on its own task, as Tell Flow (`noteBegin`): Flow holds
 *   its next action until the note is sent or the field is left;
 * - otherwise as a plain request field (`typing(true)`).
 * Sending, Esc, a click elsewhere, and the panel closing all give it back.
 */
import { HoverMachine, type Timers } from './machine';

export interface NotchPorts {
  /** The panel takes the keyboard without bringing FlowShip forward (true), or gives it back. */
  typing(on: boolean): Promise<boolean>;
  /** Tell Flow: the panel takes the keyboard and Flow holds its next action. False where it cannot. */
  noteBegin(): Promise<boolean>;
  noteEnd(): Promise<void>;
  /** A request, the same path as one said in Agent mode. */
  ask(text: string): Promise<void>;
  /** A note for the task Flow works on. */
  note(planId: string | null, text: string): Promise<string>;
}

export type FieldMode = 'none' | 'ask' | 'note';

export interface WorkNow {
  /** Flow works on its own task: the field is Tell Flow. */
  own: boolean;
  /** Another agent drives Flow: the field is closed. */
  client: boolean;
  planId: string | null;
}

export class NotchController {
  readonly hover: HoverMachine;
  private mode: FieldMode = 'none';
  private asking: Promise<boolean> | null = null;

  constructor(
    private readonly ports: NotchPorts,
    onOpen: (open: boolean) => void,
    timers?: Timers,
  ) {
    this.hover = new HoverMachine((open) => {
      // The panel closed while the field had the keyboard: give it back.
      if (!open && this.mode !== 'none') void this.fieldDone();
      onOpen(open);
    }, timers);
  }

  get field(): FieldMode {
    return this.mode;
  }

  /** The app says the pointer is on the notch's shape (true) or off it, from its position. Takes nothing. */
  pointer(inside: boolean): void {
    if (inside) this.hover.enter();
    else this.hover.leave();
  }

  /** A click into the chat field. Resolves true when the field has the keyboard and may be focused. */
  fieldDown(work: WorkNow): Promise<boolean> {
    if (work.client) return Promise.resolve(false);
    if (this.mode !== 'none') return Promise.resolve(true);
    if (this.asking) return this.asking;
    const want: FieldMode = work.own ? 'note' : 'ask';
    this.asking = (want === 'note' ? this.ports.noteBegin() : this.ports.typing(true))
      .catch(() => false)
      .then((ok) => {
        this.asking = null;
        if (ok) {
          this.mode = want;
          this.hover.setTyping(true);
        }
        return ok;
      });
    return this.asking;
  }

  /** The field is done (Esc, a click elsewhere, or the panel closed): the keyboard goes back. */
  async fieldDone(): Promise<void> {
    const was = this.mode;
    if (was === 'none') return;
    this.mode = 'none';
    this.hover.setTyping(false);
    try {
      if (was === 'note') await this.ports.noteEnd();
      else await this.ports.typing(false);
    } catch {
      // The window is gone or the task ended; nothing holds the keyboard.
    }
  }

  /**
   * The person went elsewhere (another app came forward, another Space, the
   * screen slept or locked): the panel closes now, the field included.
   */
  dismiss(): void {
    if (this.mode !== 'none') void this.fieldDone();
    this.hover.close();
  }

  /** The note box was closed from elsewhere (Esc caught by the app, or Flow went on): only forget it here. */
  noteClosed(): void {
    if (this.mode !== 'note') return;
    this.mode = 'none';
    this.hover.setTyping(false);
  }

  /**
   * Sends what is in the field: a note to the task while Flow works on one,
   * else a request. The keyboard goes back first, so Flow's own keys reach
   * the app it works in. Throws the reason when it was not sent.
   */
  async send(text: string, work: WorkNow): Promise<'ask' | 'note'> {
    const words = text.trim();
    if (!words) throw new Error('Type something first.');
    if (work.client) throw new Error('Another agent is using Flow right now.');
    if (work.own) {
      await this.ports.note(work.planId, words);
      await this.fieldDone();
      return 'note';
    }
    await this.fieldDone();
    await this.ports.ask(words);
    return 'ask';
  }

  dispose(): void {
    this.hover.dispose();
  }
}
