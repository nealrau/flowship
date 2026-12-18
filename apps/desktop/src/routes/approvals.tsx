/*
 * /approvals: the approval queue (idea 4). Requests for the user's OK wait
 * here, oldest first, in a small panel at the right edge of the screen: what
 * Flow (or another agent) wants to do, why, and in which app, with Allow,
 * Deny and Allow all.
 *
 * Native: a non-activating panel that never becomes key, so answering never
 * takes the user out of the app they are in, and nothing brings a FlowShip
 * window forward. The top card answers to the keyboard too (Tab allows, Esc
 * denies; a payment or an install is a click to allow): the app's key tap
 * takes those two keys from the app in front, without focus, once the card
 * has been drawn (`seen`) and on screen for a moment. The window is sized to the cards (the page reports its
 * height). Browser preview: sample requests from the mock bridge.
 */
import { useEffect, useLayoutEffect, useRef, useState } from 'react';
import { bridge } from '@/bridge';
import type { ApprovalCard, ApprovalChoice } from '@/bridge/areas/ghost';
import { Button } from '@ui/components/button';
import { cn } from '@ui/components/cn';
import { FrameLayer } from '@ui/components/pixel';
import { PixelIcon } from '@ui/icons/PixelIcon';
import { FLOW } from '@/routes/main/agent/flow';
import { KeyHint } from '@/components/key-hint';

export { keyHintText, keyWords } from '@/components/key-hint';

/** At most this many cards show; the rest wait below a count (src-tauri approvals.rs VISIBLE_CARDS). */
export const VISIBLE_CARDS = 4;

export interface ChoiceButton {
  choice: ApprovalChoice;
  label: string;
  /** What a screen reader hears. */
  aria: string;
  variant: 'primary' | 'secondary' | 'ghost';
}

/** Who asks, in a few words: "Flow", "Claude Code", ... */
export function asker(card: ApprovalCard): string {
  if (card.source === 'mcp') return card.client || 'Another agent';
  return FLOW;
}

/** The line above the title: who asks, and in which app. */
export function heading(card: ApprovalCard): string {
  const who = asker(card);
  return card.app ? `${who} in ${card.app}` : who;
}

/** What "Allow all" covers, in plain words. */
export function allowAllWords(card: ApprovalCard): string {
  switch (card.source) {
    case 'mcp':
      return `Allow everything ${asker(card)} asks for in the next hour`;
    case 'buddies':
      return `Let ${FLOW} start Buddies again during this task without asking`;
    case 'disclosure':
      return `Send these same details to the cloud model again during this task without asking`;
    default:
      return `Allow the rest of this task's steps (payments and installs still ask)`;
  }
}

/** "Always for Anthropic": the provider named in a disclosure card's title ("... to claude-opus-5-5 on Anthropic?"). */
export function alwaysWords(card: ApprovalCard): string {
  const provider = /\son\s(.+?)\?\s*$/.exec(card.title)?.[1]?.trim();
  return provider ? `Always for ${provider}` : 'Always for this provider';
}

/** The buttons a card offers, in order: Allow, Deny, and Allow all or Always when offered. */
export function choiceButtons(card: ApprovalCard): ChoiceButton[] {
  // Smart parsing asks what the words were for, not for permission: the buttons say what each answer does.
  if (card.source === 'intent') {
    return [
      { choice: 'allow', label: `Ask ${FLOW}`, aria: `Ask ${FLOW} to do it: ${card.title}`, variant: 'primary' },
      { choice: 'deny', label: 'Type it', aria: 'Type the words instead', variant: 'secondary' },
    ];
  }
  const out: ChoiceButton[] = [];
  for (const choice of card.choices) {
    if (choice === 'allow') out.push({ choice, label: 'Allow', aria: `Allow: ${card.title}`, variant: 'primary' });
    else if (choice === 'deny') out.push({ choice, label: 'Deny', aria: `Deny: ${card.title}`, variant: 'secondary' });
    else if (choice === 'allowAlways') out.push({ choice, label: alwaysWords(card), aria: `${alwaysWords(card)}: send these kinds of details there without asking, until you remove it in Settings`, variant: 'ghost' });
    else out.push({ choice, label: 'Allow all', aria: allowAllWords(card), variant: 'ghost' });
  }
  return out;
}

/** Said on a card, right before the buttons, when the request was heard and not started by the person. */
export const HEARD_LINE = 'Flow heard this nearby. It did not come from your keyboard.';

/** "2 min left", "40 s left". Empty when the time is unknown or gone. */
export function timeLeft(expiresAt: number, now: number): string {
  const ms = expiresAt - now;
  if (!expiresAt || ms <= 0) return '';
  const s = Math.ceil(ms / 1000);
  return s >= 60 ? `${Math.ceil(s / 60)} min left` : `${s} s left`;
}

/** How often the page reads the queue itself, in case an update did not arrive. */
export const RELOAD_MS = 1500;

/** Sends the answer; the card goes when the queue says so ('approvals'). */
export function sendAnswer(ghost: Pick<typeof bridge.ghost, 'answer'>, card: ApprovalCard, choice: ApprovalChoice): Promise<number> {
  return ghost.answer(card.id, choice);
}

function QueueCard({ card, now, onAnswer, busy }: { card: ApprovalCard; now: number; onAnswer: (choice: ApprovalChoice) => void; busy: boolean }) {
  const left = timeLeft(card.expiresAt, now);
  const always = !card.choices.includes('allowAll') && !card.choices.includes('allowAlways');
  return (
    <section aria-label={card.title} className="relative isolate flex flex-col gap-2 p-3" data-approval={card.id}>
      <FrameLayer lg shadow className="[--frame-fill:var(--paper)]" />
      <p className="flex items-center gap-2 font-pixel text-px-1 text-ink-muted">
        <PixelIcon name={card.source === 'mcp' ? 'client-other' : 'agent'} className="shrink-0 text-ink" />
        <span className="min-w-0 flex-1 truncate">{heading(card)}</span>
        {left && <span className="shrink-0">{left}</span>}
      </p>
      <h2 className="text-[14px] leading-5 font-medium text-ink">{card.title}</h2>
      {card.detail && <p className="text-[13px] leading-5 text-ink-muted">{card.detail}</p>}
      {always && card.source !== 'mcp' && card.source !== 'intent' && <p className="text-[12px] leading-4 text-ink-muted">This one always waits for your answer.</p>}
      {card.heard && (
        <p data-heard className="text-[12px] leading-4 font-medium text-ink">
          {HEARD_LINE}
        </p>
      )}
      <div className="flex flex-wrap items-center gap-2 pt-1">
        {choiceButtons(card).map((b) => (
          <Button
            key={b.choice}
            size="sm"
            variant={b.variant}
            disabled={busy}
            aria-label={b.aria}
            aria-keyshortcuts={card.keys === 'tab' && b.choice === 'allow' ? 'Tab' : card.keys && b.choice === 'deny' ? 'Escape' : undefined}
            title={b.choice === 'allowAll' ? b.aria : undefined}
            onClick={() => onAnswer(b.choice)}
          >
            {b.label}
          </Button>
        ))}
      </div>
      <KeyHint card={card} className="text-ink-muted" />
    </section>
  );
}

/** The cards, with what to do on an answer. Rendered by the route and by tests. */
export function ApprovalQueue({ cards, onAnswer, now = Date.now(), busy = null }: { cards: readonly ApprovalCard[]; onAnswer: (card: ApprovalCard, choice: ApprovalChoice) => void; now?: number; busy?: string | null }) {
  const shown = cards.slice(0, VISIBLE_CARDS);
  const more = cards.length - shown.length;
  return (
    <div role="region" aria-label={`Waiting for your OK: ${cards.length}`} className="flex flex-col gap-2">
      {shown.map((card) => (
        <QueueCard key={card.id} card={card} now={now} busy={busy === card.id} onAnswer={(choice) => onAnswer(card, choice)} />
      ))}
      {more > 0 && <p className="px-1 text-right font-pixel text-px-1 text-ink-muted">{more === 1 ? '1 more waits' : `${more} more wait`}</p>}
    </div>
  );
}

export function ApprovalsRoute() {
  const [cards, setCards] = useState<ApprovalCard[]>([]);
  const [busy, setBusy] = useState<string | null>(null);
  const [now, setNow] = useState(() => Date.now());
  const root = useRef<HTMLDivElement | null>(null);

  useEffect(() => {
    document.documentElement.style.background = 'transparent';
    document.body.style.background = 'transparent';
    const off = bridge.on('approvals', setCards);
    // The page also reads the queue itself: when it loads, when the panel shows
    // again, and every moment while it is visible, so a missed event can never
    // leave a stale card on screen or a real request unseen.
    const reload = () => void bridge.ghost.approvals().then(setCards).catch(() => {});
    reload();
    const onVisible = () => {
      if (document.visibilityState === 'visible') reload();
    };
    document.addEventListener('visibilitychange', onVisible);
    window.addEventListener('pageshow', reload);
    const timer = window.setInterval(() => {
      if (document.visibilityState === 'visible') reload();
    }, RELOAD_MS);
    return () => {
      off();
      document.removeEventListener('visibilitychange', onVisible);
      window.removeEventListener('pageshow', reload);
      window.clearInterval(timer);
    };
  }, []);

  // The countdown, once a second while something waits.
  useEffect(() => {
    if (!cards.length) return;
    const id = window.setInterval(() => setNow(Date.now()), 1000);
    return () => window.clearInterval(id);
  }, [cards.length]);

  // The top card is on screen: from now, once their guard has passed, Tab and Esc answer it (src-tauri approvals.rs `seen`).
  const front = cards[0];
  const frontKey = front?.keys ? `${front.id} ${front.keys}` : null;
  useEffect(() => {
    if (!front || !frontKey) return;
    let frame = 0;
    const tell = () => {
      if (document.visibilityState !== 'visible') return;
      // After the paint that drew it.
      frame = window.requestAnimationFrame(() => void bridge.ghost.seen(front.id).catch(() => {}));
    };
    tell();
    document.addEventListener('visibilitychange', tell);
    return () => {
      window.cancelAnimationFrame(frame);
      document.removeEventListener('visibilitychange', tell);
    };
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [frontKey]);

  // The window fits the cards.
  useLayoutEffect(() => {
    const node = root.current;
    if (!node) return;
    const send = () => void bridge.ghost.fit(Math.ceil(node.getBoundingClientRect().height) + 8).catch(() => {});
    send();
    const observer = new ResizeObserver(send);
    observer.observe(node);
    return () => observer.disconnect();
  }, []);

  const answer = (card: ApprovalCard, choice: ApprovalChoice) => {
    setBusy(card.id);
    sendAnswer(bridge.ghost, card, choice)
      // Rejected: that request is gone (answered elsewhere, or out of time). Read the queue as it is now.
      .catch(() => bridge.ghost.approvals().then(setCards))
      .catch(() => setCards((list) => list.filter((c) => c.id !== card.id)))
      .finally(() => setBusy(null));
  };

  return (
    <div ref={root} className={cn('p-1 pb-2', !cards.length && 'hidden')}>
      <ApprovalQueue cards={cards} onAnswer={answer} now={now} busy={busy} />
    </div>
  );
}
