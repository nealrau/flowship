/*
 * ApprovalCard and ApprovalDialog: the permission prompt Agent and Code show
 * before they do something you have not allowed yet.
 *
 * New for FlowShip (no 21st.dev source; the dialog behavior is FlowShip's
 * Dialog). Three answers: Allow once, Always allow (scoped, such as "in this
 * folder"), Deny. Deny is the least destructive answer, so the dialog form
 * focuses it first and Escape means Deny. The card names who asks with the
 * mode's mark and word, says what will happen in plain words, shows the exact
 * command or diff, and calls out risk on a mark highlight with a warning
 * glyph. Once answered it collapses to one line that says what was decided.
 */
import { useId, useRef, type ReactNode, type Ref } from 'react';
import { cn } from './cn';
import { PixelIcon } from '../icons/PixelIcon';
import { Button } from './button';
import { Dialog, type DialogProps } from './dialog';
import { Keycap } from './keycap';
import { FrameLayer, MODE_LABEL, ModeMark } from './pixel';

export type ApprovalDecision = 'allow-once' | 'always-allow' | 'deny';

export interface ApprovalCardProps {
  mode: 'agent' | 'code';
  /** What it wants to do, as a short sentence: "Run a command in flowship". */
  title: ReactNode;
  /** Why, or what happens next, in plain words. */
  description?: ReactNode;
  /** The exact command, a DiffView, or a list of files. */
  detail?: ReactNode;
  /** A risk worth reading, shown on a mark highlight. */
  risk?: ReactNode;
  /** Scope of "Always allow", such as "Always allow in this folder". */
  alwaysLabel?: string;
  /** Offer "Always allow". Off for anything that installs, deletes, sends, spends, or changes settings. Default true. */
  allowAlways?: boolean;
  /** Answered state. Collapses the card to its outcome. */
  decision?: ApprovalDecision | null;
  onDecide?: (decision: ApprovalDecision) => void;
  /** Disable the answers while the decision is being applied. */
  busy?: boolean;
  /** Ids for the title and description, so a dialog can label itself. */
  titleId?: string;
  descriptionId?: string;
  /** Receives the Deny button, so a dialog can focus it first. */
  denyRef?: Ref<HTMLButtonElement>;
  /** Show key hints (Escape denies). Dialog form only. */
  keyHints?: boolean;
  className?: string;
}

const OUTCOME: Record<ApprovalDecision, { text: string; icon: 'check' | 'close' }> = {
  'allow-once': { text: 'Allowed once', icon: 'check' },
  'always-allow': { text: 'Always allowed', icon: 'check' },
  deny: { text: 'Denied', icon: 'close' },
};

export function ApprovalCard({
  mode,
  title,
  description,
  detail,
  risk,
  alwaysLabel = 'Always allow',
  allowAlways = true,
  decision = null,
  onDecide,
  busy = false,
  titleId: titleIdProp,
  descriptionId: descriptionIdProp,
  denyRef,
  keyHints = false,
  className,
}: ApprovalCardProps) {
  const auto = useId();
  const titleId = titleIdProp ?? `${auto}title`;
  const descriptionId = descriptionIdProp ?? `${auto}desc`;

  if (decision) {
    const outcome = OUTCOME[decision];
    return (
      <div className={cn('relative isolate flex items-center gap-3 px-3 py-2', className)}>
        <FrameLayer className="[--frame-fill:var(--paper-sunken)] [--frame-color:var(--ink-faint)]" />
        <ModeMark mode={mode} />
        <span className="min-w-0 flex-1 truncate text-[14px] leading-5 text-ink-muted">{title}</span>
        <span className={cn('flex shrink-0 items-center gap-2 font-pixel text-px-1', decision === 'deny' ? 'text-ink-muted' : 'text-ink')}>
          <PixelIcon name={outcome.icon} />
          {outcome.text}
        </span>
      </div>
    );
  }

  return (
    <div className={cn('flex flex-col gap-3 p-4', className)}>
      <div className="flex flex-col gap-1">
        <h3 id={titleId} className="flex items-center gap-2 font-display text-disp-1 text-ink">
          <ModeMark mode={mode} />
          {title}
        </h3>
        <p className="font-pixel text-px-1 text-ink-muted">{MODE_LABEL[mode]} asks before it acts</p>
        {description && (
          <p id={descriptionId} className="text-[14px] leading-5 text-ink-muted">
            {description}
          </p>
        )}
      </div>
      {detail}
      {risk && (
        <p className="flex items-start gap-2 text-[13px] leading-5 text-ink">
          <PixelIcon name="warning" className="mt-[2px]" />
          <span className="bg-mark px-1 text-on-mark [box-decoration-break:clone] [-webkit-box-decoration-break:clone]">{risk}</span>
        </p>
      )}
      <div className="flex flex-wrap items-center gap-2 pt-1">
        <Button variant="primary" disabled={busy} onClick={() => onDecide?.('allow-once')}>
          Allow once
        </Button>
        {allowAlways && (
          <Button disabled={busy} onClick={() => onDecide?.('always-allow')}>
            {alwaysLabel}
          </Button>
        )}
        <span className="flex-1" />
        <Button ref={denyRef} variant="ghost" disabled={busy} onClick={() => onDecide?.('deny')} trailing={keyHints ? <Keycap k="esc" size="sm" /> : undefined}>
          Deny
        </Button>
      </div>
    </div>
  );
}

/** A command or path shown exactly, in a sunken well. */
export function ApprovalDetail({ children, label }: { children: ReactNode; label?: string }) {
  return (
    <div className="relative isolate overflow-x-auto px-3 py-2 font-pixel text-px-1 leading-5 whitespace-pre text-ink" aria-label={label} role={label ? 'group' : undefined}>
      <FrameLayer className="[--frame-fill:var(--paper)]" />
      {children}
    </div>
  );
}

export interface ApprovalDialogProps extends Omit<ApprovalCardProps, 'decision' | 'titleId' | 'descriptionId' | 'denyRef' | 'keyHints'> {
  /** What opened the prompt, if the person did: outlines grow from it. Without it the prompt drops in. */
  origin?: DialogProps['origin'];
  open: boolean;
  /** Escape and the backdrop count as Deny. */
  onDecide: (decision: ApprovalDecision) => void;
  /** Render in place, for galleries and screenshots. */
  inline?: boolean;
}

/** The card as an alertdialog: focus starts on Deny, Escape denies, focus is trapped until answered. */
export function ApprovalDialog({ open, onDecide, inline = false, origin, className, ...card }: ApprovalDialogProps) {
  const ids = useId();
  const denyRef = useRef<HTMLButtonElement | null>(null);
  return (
    <Dialog
      open={open}
      onOpenChange={(next) => {
        if (!next) onDecide('deny');
      }}
      role="alertdialog"
      aria-labelledby={`${ids}title`}
      aria-describedby={card.description ? `${ids}desc` : undefined}
      initialFocus={denyRef}
      origin={origin}
      inline={inline}
      className={cn('w-[min(520px,100%)]', className)}
    >
      <ApprovalCard {...card} onDecide={onDecide} titleId={`${ids}title`} descriptionId={`${ids}desc`} denyRef={denyRef} keyHints />
    </Dialog>
  );
}

export default ApprovalCard;
