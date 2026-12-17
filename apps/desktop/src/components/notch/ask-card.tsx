/*
 * The question Flow asks the person, in the notch's open panel (src-tauri
 * agent/ask.rs): the question, its reason, choices A to D in key caps, a
 * "Type your own" field when allowed, and the key line. White on the
 * notch's black. Every row is drawn at its height in `ASK_ROWS`, so the card
 * is exactly `askCardHeight` tall and fits the panel under the camera.
 *
 * Clicking a choice works any time. The keys work once Tab has opened the
 * card (`keysOpen`: the panel holds the keyboard): A to D or 1 to 4 pick,
 * typing goes into the field and Return sends it, Esc skips.
 */
import type { KeyboardEvent, RefObject } from 'react';
import type { AskAnswer, AskCard } from '@/bridge/areas/ask';
import { cn } from '@ui/components/cn';
import { Keycap } from '@ui/components/keycap';
import { PixelIcon } from '@ui/icons/PixelIcon';
import { FLOW } from '@/routes/main/agent/flow';
import { ASK_ROWS, askCardHeight, askKeyAction, letterOf } from '../ask';
import { WHITE_CAPS } from '../key-hint';

export interface NotchAskProps {
  card: AskCard;
  /** Tab opened the card: it has the keyboard. */
  keysOpen: boolean;
  draft: string;
  onDraft: (text: string) => void;
  onAnswer: (answer: AskAnswer) => void;
  boxRef?: RefObject<HTMLDivElement | null>;
  inputRef?: RefObject<HTMLInputElement | null>;
  open: boolean;
}

export function NotchAsk({ card, keysOpen, draft, onDraft, onAnswer, boxRef, inputRef, open }: NotchAskProps) {
  const onKeyDown = (e: KeyboardEvent<HTMLElement>) => {
    const action = askKeyAction(e.key, card, draft, e.metaKey || e.ctrlKey || e.altKey);
    switch (action.kind) {
      case 'choose':
        e.preventDefault();
        onAnswer({ choice: action.index });
        break;
      case 'send':
        e.preventDefault();
        onAnswer({ text: draft.trim() });
        break;
      case 'skip':
        e.preventDefault();
        onAnswer({ skip: true });
        break;
      case 'type':
        // A key pressed on the card itself starts the field.
        if (e.target !== inputRef?.current) inputRef?.current?.focus();
        break;
      case 'none':
        break;
    }
  };
  const many = card.options.length;
  return (
    <div
      ref={boxRef}
      tabIndex={-1}
      onKeyDown={onKeyDown}
      role="group"
      aria-label={`${FLOW} asks: ${card.question}`}
      className="flex shrink-0 flex-col outline-none"
      style={{ gap: ASK_ROWS.gap, height: askCardHeight(card) }}
      data-notch-ask={card.id}
      data-notch-ask-keys={keysOpen ? 'open' : card.keys ? 'tab' : 'click'}
    >
      <p className="flex min-w-0 items-start gap-1.5 overflow-hidden text-[13px] leading-5" style={{ height: ASK_ROWS.question }}>
        <PixelIcon name="help" className="mt-0.5 shrink-0" />
        <span className="line-clamp-2 min-w-0" title={card.question}>
          {card.question}
        </span>
      </p>
      {card.why && (
        <p className="truncate text-[12px] leading-4 text-white/60" style={{ height: ASK_ROWS.why }} title={card.why}>
          {card.why}
        </p>
      )}
      <div className="grid grid-cols-2" style={{ gap: ASK_ROWS.gap, gridAutoRows: ASK_ROWS.option }} role="list" aria-label="Choices">
        {card.options.map((option, i) => (
          <button
            key={option}
            type="button"
            role="listitem"
            disabled={!open}
            onClick={() => onAnswer({ choice: i })}
            aria-label={`${letterOf(i)}: ${option}`}
            aria-keyshortcuts={keysOpen ? `${letterOf(i)} ${i + 1}` : undefined}
            title={option}
            className="flex min-w-0 items-center gap-1.5 border border-white/30 pr-1.5 pl-0.5 text-left text-[12px] leading-4 text-white hover:border-white/70 active:bg-white/20 disabled:opacity-40"
            data-notch-ask-choice={letterOf(i)}
          >
            <Keycap k={letterOf(i)} size="sm" className={WHITE_CAPS} aria-hidden />
            <span className="min-w-0 truncate">{option}</span>
          </button>
        ))}
      </div>
      {card.allowTyped && (
        <form
          className="flex min-w-0 items-center gap-2"
          style={{ height: ASK_ROWS.field }}
          onSubmit={(e) => {
            e.preventDefault();
            if (draft.trim()) onAnswer({ text: draft.trim() });
          }}
        >
          <input
            ref={inputRef}
            value={draft}
            onChange={(e) => onDraft(e.target.value)}
            placeholder="Type your own"
            aria-label="Type your own answer"
            maxLength={500}
            disabled={!open}
            tabIndex={open ? 0 : -1}
            className="h-7 min-w-0 flex-1 border border-white/25 bg-white/5 px-2 text-[13px] leading-5 text-white outline-none placeholder:text-white/40 focus:border-white/70 disabled:opacity-50"
            data-notch-ask-field
          />
          <button
            type="submit"
            disabled={!draft.trim() || !open}
            aria-label="Send your answer"
            className="flex h-6 shrink-0 items-center gap-1 border border-white/30 px-1.5 text-[12px] leading-4 text-white active:bg-white/20 disabled:opacity-40"
          >
            <PixelIcon name="return-key" className="shrink-0" />
            Send
          </button>
        </form>
      )}
      <p className="flex min-w-0 items-center gap-1.5 text-[12px] leading-4 text-white/60" style={{ height: ASK_ROWS.hint }} data-notch-ask-hint>
        <AskKeyLine card={card} keysOpen={keysOpen} />
        <button
          type="button"
          disabled={!open}
          onClick={() => onAnswer({ skip: true })}
          aria-label={`Skip: ${FLOW} decides or stops`}
          className={cn('ml-auto shrink-0 text-white/70 underline-offset-2 hover:text-white hover:underline disabled:opacity-40')}
        >
          Skip
        </button>
      </p>
    </div>
  );
}

/** "Tab to answer" before the card has the keyboard; then what the keys do. */
function AskKeyLine({ card, keysOpen }: { card: AskCard; keysOpen: boolean }) {
  const last = letterOf(card.options.length - 1);
  if (keysOpen) {
    return (
      <span role="note" className="flex min-w-0 items-center gap-1.5 truncate" aria-label={`A to ${last} to choose${card.allowTyped ? ', Return sends' : ''}, Esc skips`}>
        <Keycap k="a" size="sm" className={WHITE_CAPS} aria-hidden />
        <span aria-hidden>to</span>
        <Keycap k={last} size="sm" className={WHITE_CAPS} aria-hidden />
        <span aria-hidden>to choose</span>
        <span aria-hidden>·</span>
        <Keycap k="esc" size="sm" className={WHITE_CAPS} aria-hidden />
        <span aria-hidden>to skip</span>
      </span>
    );
  }
  if (!card.keys) return <span className="min-w-0 truncate">Click a choice</span>;
  return (
    <span role="note" className="flex min-w-0 items-center gap-1.5" aria-label="Tab to answer" data-key-hint="question">
      <Keycap k="tab" size="sm" className={WHITE_CAPS} aria-hidden />
      <span aria-hidden>to answer</span>
    </span>
  );
}
