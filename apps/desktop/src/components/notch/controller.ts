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
 * One more way in: Tab while Flow asks the person a question (src-tauri
 * agent/ask.rs) opens the panel and takes the keyboard the same way
 * (`questionKeys`), for the question's card; answering gives it back.
 *
 * A click away is decided by the app, from where the mouse went down against
 * the visible shape (src-tauri notch.rs `click_away`), never by the field's
 * blur: it sends `notch-dismiss`, and the panel closes whatever holds it. The
 * panel losing the keyboard (`notch-release`) ends typing. A field request
 * that answers after either, or after the panel closed, holds nothing: each
 * way out moves `round` on, and an answer from an older round gives the
 * keyboard straight back. The draft is kept until it is sent.
 */
import { HoverMachine, type Timers } from './machine';

/** Why the keyboard went back, for the app's log (`notch: typing off (...)`). Never what was typed. */
export type Release = 'Esc' | 'sent' | 'closed';

export interface NotchPorts {
  /** The panel takes the keyboard without bringing FlowShip forward (true), or gives it back. */
  typing(on: boolean, why?: Release): Promise<boolean>;
  /** Tell Flow: the panel takes the keyboard and Flow holds its next action. False where it cannot. */
  noteBegin(): Promise<boolean>;
  noteEnd(why?: Release): Promise<void>;
  /** A request, the same path as one said in Agent mode. */
  ask(text: string): Promise<void>;
  /** A note for the task Flow works on. */
  note(planId: string | null, text: string): Promise<string>;
  /** Tells the app the panel is open now, before the keyboard is asked for (it gives it only to an open panel). */
  open?(open: boolean): Promise<void>;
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
  /** Moves on at every way out, so a field request answered after one holds nothing. */
  private round = 0;
  private words = '';

  constructor(
    private readonly ports: NotchPorts,
    onOpen: (open: boolean) => void,
    timers?: Timers,
  ) {
    this.hover = new HoverMachine((open) => {
      if (!open) {
        this.round++;
        // The panel closed while the field had the keyboard: give it back.
        if (this.mode !== 'none') void this.fieldDone('closed');
      }
      onOpen(open);
    }, timers);
  }

  get field(): FieldMode {
    return this.mode;
  }

  /** What is typed and not sent yet: kept through a click away, cleared once sent. */
  get draft(): string {
    return this.words;
  }

  /** Keeps what is typed; returns it, for the field to show. */
  setDraft(text: string): string {
    this.words = text;
    return text;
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
    const round = this.round;
    this.asking = (want === 'note' ? this.ports.noteBegin() : this.ports.typing(true))
      .catch(() => false)
      .then(async (ok) => {
        this.asking = null;
        if (!ok) return false;
        if (round !== this.round) {
          // Dismissed, released or closed (each moves the round on) while the app was giving the keyboard: hand it straight back.
          await this.giveBack(want, 'closed');
          return false;
        }
        this.mode = want;
        this.hover.setTyping(true);
        return true;
      });
    return this.asking;
  }

  /**
   * Tab opened Flow's question (src-tauri agent/ask.rs): the panel opens and
   * takes the keyboard as the request field does (never as Tell Flow: Flow
   * already waits for the answer). Resolves true when the card may be focused.
   */
  async questionKeys(): Promise<boolean> {
    if (this.mode === 'ask') return true;
    if (this.mode === 'note') await this.fieldDone('closed');
    this.hover.setPinned(true);
    await this.ports.open?.(true).catch(() => undefined);
    return this.fieldDown({ own: false, client: false, planId: null });
  }

  /** The field is done (sent, or the panel closed): the keyboard goes back. */
  async fieldDone(why: Release = 'closed'): Promise<void> {
    const was = this.mode;
    if (was === 'none') return;
    this.mode = 'none';
    this.round++;
    this.hover.setTyping(false);
    await this.giveBack(was, why);
  }

  /** Esc in the field: the keyboard goes back and the panel closes at once. */
  escape(): void {
    void this.fieldDone('Esc');
    this.hover.close();
  }

  /**
   * The person went elsewhere (a click away from the shape, another app came
   * forward, another Space, the screen slept or locked): the panel closes now,
   * the field included.
   */
  dismiss(): void {
    this.round++;
    if (this.mode !== 'none') void this.fieldDone('closed');
    this.hover.close();
  }

  /** The panel lost the keyboard (the app already took it back): only forget it here. The panel closes as usual once the pointer is gone. */
  released(): void {
    this.round++;
    if (this.mode === 'none') return;
    this.mode = 'none';
    this.hover.setTyping(false);
  }

  /** The note box was closed from elsewhere (Esc caught by the app, or Flow went on): only forget it here. */
  noteClosed(): void {
    if (this.mode !== 'note') return;
    this.released();
  }

  /**
   * Sends what is in the field: a note to the task while Flow works on one,
   * else a request. The keyboard goes back first, so Flow's own keys reach
   * the app it works in. Throws the reason when it was not sent, and the
   * draft stays.
   */
  async send(text: string, work: WorkNow): Promise<'ask' | 'note'> {
    const words = text.trim();
    if (!words) throw new Error('Type something first.');
    if (work.client) throw new Error('Another agent is using Flow right now.');
    if (work.own) {
      await this.ports.note(work.planId, words);
      this.words = '';
      await this.fieldDone('sent');
      return 'note';
    }
    await this.fieldDone('sent');
    await this.ports.ask(words);
    this.words = '';
    return 'ask';
  }

  dispose(): void {
    this.hover.dispose();
  }

  private async giveBack(mode: FieldMode, why: Release): Promise<void> {
    try {
      if (mode === 'note') await this.ports.noteEnd(why);
      else if (mode === 'ask') await this.ports.typing(false, why);
    } catch {
      // The window is gone or the task ended; nothing holds the keyboard.
    }
  }
}
