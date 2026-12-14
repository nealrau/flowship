/*
 * How the notch surface looks: a black shape at the top centre, in
 * FlowShip's monochrome (black, white, greys; the icon of another app keeps
 * its own colours), with the repo's pixel icons.
 *
 * - Closed and idle: the camera housing itself on a Mac with a notch, a small
 *   lip on a display without one.
 * - Closed with something to show: wings beside the camera. Listening: the
 *   microphone and its level. Speaking: Flow's voice. Working: a spinner, the
 *   app Flow uses, and a short line under the camera on what it is doing.
 * - Open (the pointer is on it): the panel, with what Flow is doing, the chat
 *   (the Agent conversation and the task's steps) and a field to type to Flow.
 *
 * The shape grows and shrinks with a spring: the browser animates its
 * clip-path and the flares' transform (no script per frame); the content
 * fades. The page decides sizes (geometry.ts); this file only draws.
 */
import { useEffect, useRef, type CSSProperties, type KeyboardEvent, type PointerEvent, type ReactNode, type RefObject } from 'react';
import { cn } from '@ui/components/cn';
import { PixelSpinner } from '@ui/components/pixel';
import { Waveform } from '@ui/components/waveform';
import { appIconFor } from '@ui/icons/apps';
import { PixelIcon } from '@ui/icons/PixelIcon';
import { FLOW } from '@/routes/main/agent/flow';
import { EAR, GROW_EASING, GROW_MS, SHRINK_EASING, SHRINK_MS, WING, clipFor, type NotchActivity, type NotchLayout } from './geometry';
import { ownWork, workLine, workSentence, type ChatEntry, type NotchFeed } from './feed';

export type NotchMotion = 'grow' | 'shrink' | 'none';

export interface NotchFieldProps {
  /** ask: a request to Flow. note: Tell Flow, while it works. off: another agent drives Flow. */
  mode: 'ask' | 'note' | 'off';
  draft: string;
  onDraft: (text: string) => void;
  /** The pointer went down in the field: it asks for the keyboard. */
  onDown: (event: PointerEvent<HTMLInputElement>) => void;
  onSubmit: () => void;
  onKeyDown: (event: KeyboardEvent<HTMLInputElement>) => void;
  onBlur: () => void;
  inputRef?: RefObject<HTMLInputElement | null>;
  busy?: boolean;
  error?: string | null;
}

export interface NotchViewProps {
  /** What the shape shows now. */
  layout: NotchLayout;
  /** The shape area: the window's frame without the gap above the shape. */
  box: { width: number; height: number };
  motion: NotchMotion;
  /** The closed shape of the current activity, which the wings are laid out in. */
  compact: NotchLayout;
  /** The open shape, which the panel is laid out in. */
  panel: NotchLayout;
  feed: NotchFeed;
  activity: NotchActivity;
  open: boolean;
  micLevel: () => number;
  voiceLevel: () => number;
  /** The Ghost and Rogue warning as a run starts. */
  warning?: string | null;
  field: NotchFieldProps;
  onStop: () => void;
  onUseNow: () => void;
  onQuiet: () => void;
  reduced?: boolean;
}

/** The notch's own greys, on black. */
const NOTCH_VARS = {
  '--rule': 'rgba(255,255,255,0.28)',
  '--ink-faint': 'rgba(255,255,255,0.55)',
} as CSSProperties;

function transitionFor(motion: NotchMotion, reduced: boolean | undefined, property: string): string {
  if (reduced || motion === 'none') return 'none';
  return motion === 'grow' ? `${property} ${GROW_MS}ms ${GROW_EASING}` : `${property} ${SHRINK_MS}ms ${SHRINK_EASING}`;
}

export function statusWord(activity: NotchActivity, feed: NotchFeed): string {
  if (activity === 'listening') return feed.bubble === 'processing' ? 'Writing' : 'Listening';
  if (activity === 'speaking') return 'Speaking';
  if (activity === 'working') return feed.wait.active ? 'Waiting' : 'Working';
  return 'Ready';
}

export function NotchView(props: NotchViewProps) {
  const { layout, box, motion, reduced } = props;
  const { shape, variant } = layout;
  const clip = clipFor(box, shape, variant);
  const transition = transitionFor(motion, reduced, 'clip-path');
  const earTransition = transitionFor(motion, reduced, 'transform');
  // The flares show once the shape is more than the camera housing.
  const flared = variant === 'notch' && (props.open || props.activity !== 'idle');
  const showCompact = !props.open && props.activity !== 'idle';
  return (
    <div className="pointer-events-none absolute inset-0 select-none text-white" style={NOTCH_VARS} data-notch={variant} data-notch-activity={props.activity} data-notch-open={props.open ? 'true' : 'false'}>
      <div
        className="pointer-events-auto absolute left-1/2"
        style={{ top: shape.top, width: box.width, height: box.height, marginLeft: -box.width / 2, clipPath: clip, WebkitClipPath: clip, transition, background: variant === 'bubble' ? 'rgba(255,255,255,0.22)' : '#000' }}
        data-notch-shape
        data-shape-width={shape.width}
        data-shape-height={shape.height}
      >
        {variant === 'bubble' && (
          // A 1 px grey ring around the box, so it reads on a black menu bar too.
          <div className="absolute inset-0 bg-black" style={{ clipPath: clipFor(box, { ...shape, width: shape.width - 2, height: shape.height - 2, radius: Math.max(0, shape.radius - 1), top: 0 }, 'bubble'), WebkitClipPath: clipFor(box, { ...shape, width: shape.width - 2, height: shape.height - 2, radius: Math.max(0, shape.radius - 1), top: 0 }, 'bubble'), transition, transform: 'translateY(1px)' }} />
        )}
        <Compact {...props} shown={showCompact} />
        <Panel {...props} />
      </div>
      {variant === 'notch' && (
        <>
          <span
            aria-hidden
            className="absolute top-0 left-1/2 block"
            style={{
              width: EAR,
              height: EAR,
              transform: `translateX(${-shape.width / 2 - EAR}px)`,
              transition: `${earTransition}${reduced ? '' : ', opacity 120ms linear'}`,
              opacity: flared ? 1 : 0,
              background: `radial-gradient(circle at 0 100%, transparent ${EAR - 0.5}px, #000 ${EAR}px)`,
            }}
          />
          <span
            aria-hidden
            className="absolute top-0 left-1/2 block"
            style={{
              width: EAR,
              height: EAR,
              transform: `translateX(${shape.width / 2}px)`,
              transition: `${earTransition}${reduced ? '' : ', opacity 120ms linear'}`,
              opacity: flared ? 1 : 0,
              background: `radial-gradient(circle at 100% 100%, transparent ${EAR - 0.5}px, #000 ${EAR}px)`,
            }}
          />
        </>
      )}
    </div>
  );
}

/* ------------------------------------------------------------ closed */

function Compact({ compact, feed, activity, micLevel, voiceLevel, shown, reduced }: NotchViewProps & { shown: boolean }) {
  const { shape, band } = compact;
  const app = feed.wait.active ? feed.wait.app : feed.app.app;
  const appId = (feed.wait.active ? feed.wait.appId : feed.app.appId) ?? '';
  let left: ReactNode = null;
  let right: ReactNode = null;
  if (activity === 'listening') {
    left = <PixelIcon name="mic" />;
    right = feed.bubble === 'processing' ? <PixelSpinner label="Writing what you said" /> : <Waveform level={micLevel} className="h-4 w-[26px]" label="Microphone level" reducedMotion={reduced} />;
  } else if (activity === 'speaking') {
    left = <PixelIcon name="sound-on" />;
    right = <Waveform level={voiceLevel} className="h-4 w-[26px]" label={`${FLOW} is speaking`} reducedMotion={reduced} />;
  } else if (activity === 'working') {
    left = <PixelSpinner label={`${FLOW} is working`} />;
    right = app ? <PixelIcon name={appIconFor(appId, app)} title={app} /> : <PixelIcon name={feed.work.mode === 'ghost' ? 'mode-ghost' : 'agent'} />;
  }
  return (
    <div
      className="absolute top-0 left-1/2"
      style={{ width: shape.width, height: shape.height, marginLeft: -shape.width / 2, opacity: shown ? 1 : 0, transition: reduced ? 'none' : `opacity ${shown ? 180 : 90}ms linear ${shown ? 60 : 0}ms` }}
      aria-hidden={!shown}
      data-notch-compact
    >
      <div className="absolute top-0 left-0 flex items-center justify-center" style={{ width: WING, height: band }}>
        {shown && left}
      </div>
      <div className="absolute top-0 right-0 flex items-center justify-center" style={{ width: WING, height: band }}>
        {shown && right}
      </div>
      {activity === 'working' && (
        <p role="status" className="absolute inset-x-3 truncate text-center text-[12px] leading-4 text-white/80" style={{ top: band + 1 }} data-notch-line>
          {workLine(feed)}
        </p>
      )}
    </div>
  );
}

/* ------------------------------------------------------------ open */

function Panel(props: NotchViewProps) {
  const { panel, feed, activity, open, reduced, field, warning } = props;
  const { shape, band, gap, variant } = panel;
  const side = Math.max(0, (shape.width - gap) / 2);
  const working = activity === 'working' || ownWork(feed) || Boolean(feed.client);
  const speaking = feed.speaking;
  return (
    <div
      className={cn('absolute top-0 left-1/2', !open && 'pointer-events-none')}
      style={{
        width: shape.width,
        height: shape.height,
        marginLeft: -shape.width / 2,
        opacity: open ? 1 : 0,
        transform: open || reduced ? 'none' : 'scale(0.97)',
        transformOrigin: '50% 0',
        transition: reduced ? 'none' : open ? 'opacity 200ms linear 90ms, transform 260ms ease-out 60ms' : 'opacity 90ms linear, transform 120ms ease-in',
      }}
      aria-hidden={!open}
      data-notch-panel
    >
      {/* The band beside the camera: who and what on the left, the way out on the right. */}
      <div className="absolute top-0 left-0 flex items-center gap-2 pl-4" style={{ width: variant === 'notch' ? side : shape.width / 2, height: band }}>
        <PixelIcon name="agent" className="shrink-0" />
        <span className="font-pixel text-[13px] leading-4">{FLOW}</span>
        <span className="truncate text-[12px] leading-4 text-white/60">{statusWord(activity, feed)}</span>
      </div>
      <div className="absolute top-0 right-0 flex items-center justify-end gap-1.5 pr-3" style={{ width: variant === 'notch' ? side : shape.width / 2, height: band }}>
        {speaking && open && (
          <NotchButton icon="sound-off" label={`Stop ${FLOW} talking`} onClick={props.onQuiet}>
            Quiet
          </NotchButton>
        )}
        {working && open && (
          <NotchButton icon="stop" label={feed.client ? `Stop ${feed.client}` : `Stop ${FLOW}`} onClick={props.onStop} keys={feed.work.mode === 'watch' && ownWork(feed) ? 'Escape' : undefined}>
            Stop
          </NotchButton>
        )}
      </div>
      <div className="absolute inset-x-0 bottom-0 flex flex-col gap-2 px-4 pb-3" style={{ top: band + 6 }}>
        {working && (
          <div className="flex min-w-0 flex-col gap-1" data-notch-status>
            <p className="flex min-w-0 items-center gap-1.5 text-[13px] leading-5">
              {feed.app.app || feed.wait.app ? <PixelIcon name={appIconFor((feed.wait.active ? feed.wait.appId : feed.app.appId) ?? '', (feed.wait.active ? feed.wait.app : feed.app.app) ?? '')} className="shrink-0" /> : null}
              <span className="min-w-0 truncate">{workSentence(feed)}</span>
              {feed.work.mode === 'watch' && ownWork(feed) && <span className="shrink-0 text-white/55">Press Esc to stop</span>}
            </p>
            {feed.wait.active && open && (
              <span className="flex">
                <NotchButton label={`Let ${FLOW} use ${feed.wait.app ?? 'it'} now`} onClick={props.onUseNow}>
                  Use it now
                </NotchButton>
              </span>
            )}
            {warning && (
              <p role="alert" className="flex items-start gap-1.5 text-[12px] leading-4 text-white/85" data-ghost-rogue>
                <PixelIcon name="warning" className="mt-px shrink-0" />
                <span>{warning}</span>
              </p>
            )}
          </div>
        )}
        <Chat entries={feed.chat} open={open} hint={!working} />
        <Field {...field} open={open} />
      </div>
    </div>
  );
}

/** The conversation: the person's lines on the right, Flow's on the left, steps small and grey. The latest line stays in view. */
function Chat({ entries, open, hint }: { entries: ChatEntry[]; open: boolean; hint: boolean }) {
  const list = useRef<HTMLOListElement | null>(null);
  const last = entries[entries.length - 1]?.key;
  useEffect(() => {
    const node = list.current;
    if (node && open) node.scrollTop = node.scrollHeight;
  }, [last, entries.length, open]);
  if (entries.length === 0) {
    return <p className="min-h-0 flex-1 text-[13px] leading-5 text-white/55">{hint ? `Type to ${FLOW}. It does it on your Mac and answers here. Return sends.` : ''}</p>;
  }
  return (
    <ol ref={list} className="flex min-h-0 flex-1 flex-col gap-1.5 overflow-y-auto pr-1" aria-label={`Your conversation with ${FLOW}`} aria-live="polite" data-notch-chat>
      {entries.map((e) => {
        switch (e.kind) {
          case 'you':
            return (
              <li key={e.key} className="max-w-[80%] self-end bg-white/12 px-2 py-0.5 text-[13px] leading-5 text-white">
                {e.text}
              </li>
            );
          case 'flow':
            return (
              <li key={e.key} className="max-w-[92%] text-[13px] leading-5 text-white">
                {e.text}
              </li>
            );
          case 'step':
            return (
              <li key={e.key} className="flex items-center gap-1.5 text-[12px] leading-4 text-white/60">
                {e.status === 'running' ? <PixelSpinner /> : <PixelIcon name={e.status === 'done' ? 'check' : e.status === 'denied' ? 'lock' : 'warning'} size={16} className="shrink-0" />}
                <span className="min-w-0 truncate">{e.text}</span>
              </li>
            );
          case 'ask':
            return (
              <li key={e.key} className="flex items-center gap-1.5 text-[12px] leading-4 text-white/85">
                <PixelIcon name="shield" className="shrink-0" />
                <span className="min-w-0 truncate">{e.text}</span>
              </li>
            );
          case 'done':
            return (
              <li key={e.key} className="flex items-start gap-1.5 text-[13px] leading-5 text-white">
                <PixelIcon name={e.ok ? 'check' : 'warning'} className="mt-0.5 shrink-0" />
                <span>{e.text}</span>
              </li>
            );
        }
      })}
    </ol>
  );
}

function Field({ mode, draft, onDraft, onDown, onSubmit, onKeyDown, onBlur, inputRef, busy, error, open }: NotchFieldProps & { open: boolean }) {
  const placeholder = mode === 'note' ? `Tell ${FLOW} something while it works` : mode === 'off' ? 'Another agent is using Flow' : `Ask ${FLOW} to do something`;
  return (
    <form
      className="flex shrink-0 items-center gap-2"
      onSubmit={(e) => {
        e.preventDefault();
        onSubmit();
      }}
    >
      <input
        ref={inputRef}
        value={draft}
        onChange={(e) => onDraft(e.target.value)}
        onPointerDown={onDown}
        onKeyDown={onKeyDown}
        onBlur={onBlur}
        placeholder={placeholder}
        aria-label={mode === 'note' ? `Note for ${FLOW}` : `Ask ${FLOW}`}
        aria-invalid={error ? true : undefined}
        title={error ?? undefined}
        maxLength={2000}
        readOnly={busy}
        disabled={mode === 'off' || !open}
        tabIndex={open ? 0 : -1}
        className="h-7 min-w-0 flex-1 border border-white/25 bg-white/5 px-2 text-[13px] leading-5 text-white outline-none placeholder:text-white/40 focus:border-white/70 disabled:opacity-50"
        data-notch-field={mode}
      />
      <NotchButton type="submit" icon="return-key" label={mode === 'note' ? 'Send the note' : 'Send'} disabled={!draft.trim() || mode === 'off' || busy || !open}>
        Send
      </NotchButton>
      {error && (
        <span role="alert" className="sr-only">
          {error}
        </span>
      )}
    </form>
  );
}

function NotchButton({
  icon,
  label,
  children,
  onClick,
  disabled,
  type = 'button',
  keys,
}: {
  icon?: Parameters<typeof PixelIcon>[0]['name'];
  label: string;
  children: ReactNode;
  onClick?: () => void;
  disabled?: boolean;
  type?: 'button' | 'submit';
  keys?: string;
}) {
  return (
    <button
      type={type}
      aria-label={label}
      aria-keyshortcuts={keys}
      title={label}
      disabled={disabled}
      onClick={onClick}
      className="flex h-6 shrink-0 items-center gap-1 border border-white/30 px-1.5 text-[12px] leading-4 text-white active:bg-white/20 disabled:opacity-40"
    >
      {icon && <PixelIcon name={icon} className="shrink-0" />}
      {children}
    </button>
  );
}
