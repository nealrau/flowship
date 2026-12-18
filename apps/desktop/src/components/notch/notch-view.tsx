/*
 * How the notch surface looks: a black shape at the top centre, in
 * FlowShip's monochrome (black, white, greys; the icon of another app keeps
 * its own colours), with the repo's pixel icons.
 *
 * - Closed and idle: the camera housing itself on a Mac with a notch, a small
 *   lip on a display without one.
 * - Closed with something to show: wings beside the camera. Listening: the
 *   microphone and its level. Speaking: Flow's voice. Working: a spinner (the
 *   microphone's level instead while Flow listens to the person during the
 *   task, and the Mac's own level while it listens to the Mac), the app Flow uses, and a short line under the camera on what it is
 *   doing, or why it is paused, or what the person just said to it.
 * - A question Flow asks the person mid-task (agent/ask.rs): the open panel
 *   shows its card (ask-card.tsx), the closed card its question and "Tab to
 *   answer". An approval waiting at the same time comes first.
 * - A question waiting for the person (the approval queue's top card): the
 *   card with its title and "Tab to allow · Esc to deny" in key caps; after
 *   an answer, "Allowed" or "Denied" for a moment. Open, the panel has its
 *   Allow and Deny buttons.
 * - Open (the pointer is on it): the panel, with what Flow is doing, the chat
 *   (the Agent conversation and the task's steps) and a field to type to Flow.
 *
 * The shape is one outline (geometry.ts `outlinePath`): a flat top along the
 * screen's edge, a concave ear into it at each end, and smooth convex lower
 * corners; the box without a notch is a smooth rounded rectangle. It is
 * filled in an SVG, and the content is clipped to the same path, so nothing
 * square is ever drawn: the window around it stays fully transparent. The
 * window never changes size: when the shape changes, one spring (motion.ts)
 * moves its size and corners together, written straight to the path, and a
 * new target mid-way turns it from where it is. The content is laid out at
 * its own final size and only cross-fades (opacity); the outline clips it.
 * The page decides sizes (geometry.ts); this file only draws.
 */
import { useEffect, useLayoutEffect, useRef, useState, type CSSProperties, type KeyboardEvent, type MutableRefObject, type PointerEvent, type ReactNode, type RefObject } from 'react';
import { cn } from '@ui/components/cn';
import { useFade } from '../fade';
import { PixelSpinner } from '@ui/components/pixel';
import { Waveform } from '@ui/components/waveform';
import { appIconFor } from '@ui/icons/apps';
import { PixelIcon } from '@ui/icons/PixelIcon';
import { flowActions } from '@ui/icons/flow-actions';
import { FLOW } from '@/routes/main/agent/flow';
import { RichText } from '../rich-text';
import { CallHint, ModeBadge, waveStyle } from '../voice-mode';
import { MODE_WING, WING, outlineOf, outlinePath, type NotchActivity, type NotchLayout, type NotchVariant, type Outline } from './geometry';
import { ShapeMotion, type MotionReport } from './motion';
import { cardLine, goalLine, ownWork, pausedLine, workLine, workSentence, type ChatEntry, type NotchFeed, type NotchResult, type NotchTask } from './feed';
import { KillSwitchButton } from '../kill-switch';
import type { NotchDisplay } from './machine';
import type { WebSource } from '@/bridge/areas/abilities';
import type { ApprovalCard, ApprovalChoice } from '@/bridge/areas/ghost';
import { KeyHint, keyWords, WHITE_CAPS } from '../key-hint';
import { Keycap } from '@ui/components/keycap';
import { NotchAsk, type NotchAskProps } from './ask-card';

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
  /** What the shape shows (the spring heads there). */
  layout: NotchLayout;
  /** The window's size (`surfaceFrame`, fixed): the outline is drawn centred in it. */
  box: { width: number; height: number };
  /** Draw the layout at once, no spring: previews and frozen frames. Reduced motion does the same. */
  still?: boolean;
  /** Each finished movement of the shape, for the log. */
  onMotion?: (report: MotionReport) => void;
  /** The shape's motion, for the preview's stress readout. */
  motionRef?: MutableRefObject<ShapeMotion | null>;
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
  /** What the closed notch shows (machine.ts `displayOf`): nothing, wings, or the task card. */
  display: NotchDisplay;
  /** The last task's end, while the card shows it. */
  result?: NotchResult | null;
  /** How the person just answered a question, while the card says so. */
  answered?: { text: 'Allowed' | 'Denied'; title: string } | null;
  /** Answers the question on top of the approval queue (the open panel's Allow and Deny). */
  onAnswer?: (card: ApprovalCard, choice: ApprovalChoice) => void;
  /** The question Flow asks the person: the card's keyboard state and answers (the card itself is `feed.ask`). */
  ask?: Omit<NotchAskProps, 'card' | 'open'>;
  /** Opens FlowShip's settings (the panel's Settings). */
  onSettings: () => void;
  field: NotchFieldProps;
  onStop: () => void;
  /** Continue the task the Kill Switch ended (a new task with the same request and what Flow had done). */
  onContinue?: () => void;
  /** Discard it: the record is deleted. */
  onDiscard?: () => void;
  onUseNow: () => void;
  onQuiet: () => void;
  /** The microphone's level while Flow listens during a task (src-tauri converse.rs). */
  listenLevel?: () => number;
  /** The level of the Mac's own sound while Flow listens to it (src-tauri agent/hear.rs). */
  hearLevel?: () => number;
  /** Resume after a pause for the person. */
  onResume?: () => void;
  /** The mic toggle while Flow listens during a task. */
  onMute?: (muted: boolean) => void;
  /** A short line from the app while it shows, and what its button does (the Kill Switch presses itself). */
  notice?: NotchFeed['notice'];
  onNotice?: () => void;
  /** Now, in milliseconds since 1970, for the hint's moment. */
  now?: number;
  /** Takes Flow's drawings off the screen (shown while there are any). */
  onClear?: () => void;
  /** Opens a source under an answer in the browser. */
  onOpenSource?: (url: string) => void;
  reduced?: boolean;
  /** The preview's frozen frame (/fade-preview): the wings' opacity there, from the shared timing (agent-fade.ts). */
  frozenOpacity?: number;
}

/** The notch's own greys, on black. */
const NOTCH_VARS = {
  '--rule': 'rgba(255,255,255,0.28)',
  '--ink-faint': 'rgba(255,255,255,0.55)',
} as CSSProperties;

export function statusWord(activity: NotchActivity, feed: NotchFeed): string {
  if (activity === 'listening') return feed.bubble === 'processing' ? 'Writing' : 'Listening';
  if (activity === 'speaking') return 'Speaking';
  if (activity === 'working') return feed.converse.paused ? 'Paused' : feed.wait.active || feed.question || feed.ask ? 'Waiting' : 'Working';
  return 'Ready';
}

/** `path(...)` for CSS clip-path from path data. */
const clipOf = (d: string) => `path('${d}')`;

/** The outline kept inside the window: the spring's overshoot never draws past its edges. */
export function fitOutline(o: Outline, box: { width: number; height: number }): Outline {
  const ear = Math.max(0, o.ear);
  return {
    width: Math.min(Math.max(0, o.width), Math.max(0, box.width - ear * 2)),
    height: Math.min(Math.max(0, o.height), Math.max(0, box.height - o.top)),
    top: o.top,
    radius: Math.max(0, o.radius),
    ear,
  };
}

/**
 * The shape's one spring (motion.ts), drawing into `path` and clipping `clip`
 * directly, never through a React render. React sets the path once, at
 * mount; after that only the motion writes it, so a render mid-movement
 * cannot put an old outline back for a frame.
 */
function useShape(props: NotchViewProps) {
  const { layout, box, reduced, onMotion, motionRef } = props;
  const target = outlineOf(layout.shape);
  const path = useRef<SVGPathElement | null>(null);
  const clip = useRef<HTMLDivElement | null>(null);
  const geo = useRef({ box, variant: layout.variant });
  geo.current = { box, variant: layout.variant };
  const done = useRef(onMotion);
  done.current = onMotion;
  const [initial] = useState(() => outlinePath(box.width, fitOutline(target, box), layout.variant));
  const motion = useRef<ShapeMotion | null>(null);
  if (!motion.current) {
    motion.current = new ShapeMotion(
      target,
      (o) => {
        const d = outlinePath(geo.current.box.width, fitOutline(o, geo.current.box), geo.current.variant);
        path.current?.setAttribute('d', d);
        if (clip.current) {
          clip.current.style.clipPath = clipOf(d);
          clip.current.style.setProperty('-webkit-clip-path', clipOf(d));
        }
      },
      (report) => done.current?.(report),
    );
  }
  if (motionRef) motionRef.current = motion.current;
  const label = props.display === 'wings' ? `wings (${props.activity})` : props.display;
  const key = `${target.width} ${target.height} ${target.top} ${target.radius} ${target.ear}`;
  // Another window size or variant (a display change, the demo's box): drawn there at once, no spring.
  const frameKey = `${box.width} ${box.height} ${layout.variant}`;
  const lastFrame = useRef(frameKey);
  const still = Boolean(props.still || reduced);
  useLayoutEffect(() => {
    const m = motion.current!;
    if (still || lastFrame.current !== frameKey) {
      lastFrame.current = frameKey;
      m.jump(target);
      return;
    }
    m.to(target, label);
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [key, frameKey, still]);
  useLayoutEffect(() => () => motion.current?.dispose(), []);
  return { path, clip, initial };
}

export function NotchView(props: NotchViewProps) {
  const { layout, box } = props;
  const { shape, variant } = layout;
  const outline = useShape(props);
  const showCompact = props.display === 'wings' || props.display === 'card';
  // Step 4: the wings and the card fade with the Agent-mode timing (agent-fade.ts), and what they showed stays while they fade out.
  const held = useRef(props);
  if (showCompact) held.current = props;
  return (
    <div className="pointer-events-none absolute inset-0 select-none text-white" style={NOTCH_VARS} data-notch={variant} data-notch-activity={props.activity} data-notch-display={props.display} data-notch-open={props.open ? 'true' : 'false'}>
      {/* The window's own size, which never changes: the outline is centred in it. */}
      <svg aria-hidden className="absolute top-0 left-0 block" width={box.width} height={box.height} viewBox={`0 0 ${box.width} ${box.height}`} data-notch-outline>
        <path
          ref={outline.path}
          d={outline.initial}
          fill="#000"
          // The box gets a 1 px grey edge, so it reads on a black menu bar too; the notch blends into the camera housing.
          stroke={variant === 'bubble' ? 'rgba(255,255,255,0.24)' : 'none'}
          strokeWidth={1}
          className="pointer-events-auto"
          data-notch-path
        />
      </svg>
      <div
        ref={outline.clip}
        className="pointer-events-auto absolute top-0 left-0"
        style={{ width: box.width, height: box.height, clipPath: clipOf(outline.initial), WebkitClipPath: clipOf(outline.initial) }}
        data-notch-shape
        data-notch-clip
        data-shape-width={shape.width}
        data-shape-height={shape.height}
        data-shape-ear={shape.ear}
        data-shape-radius={shape.radius}
      >
        <div className="absolute left-0 w-full" style={{ top: shape.top, height: Math.max(0, box.height - shape.top) }}>
          <Compact {...(showCompact ? props : held.current)} shown={showCompact} reduced={props.reduced} />
          <Panel {...props} />
        </div>
      </div>
    </div>
  );
}

/* ------------------------------------------------------------ closed */

/** The status chip on the card. */
export function chipOf(task: NotchTask | undefined, result: NotchResult | null | undefined, feed: NotchFeed): string {
  if (result) return result.ok ? 'Done' : 'Stopped';
  if (feed.converse.paused) return 'Paused';
  if (feed.wait.active || task?.status === 'waiting') return 'Waiting';
  return 'Running';
}

function Compact(props: NotchViewProps & { shown: boolean }) {
  const { compact, feed, activity, micLevel, voiceLevel, shown, reduced, display, result, listenLevel, hearLevel } = props;
  const { shape, band } = compact;
  const app = feed.wait.active ? feed.wait.app : feed.app.app;
  const appId = (feed.wait.active ? feed.wait.appId : feed.app.appId) ?? '';
  const card = display === 'card';
  // A task the Kill Switch ended waits to be continued: the card says so until the person answers (in the open panel).
  const continuation = card && !result && activity !== 'working' ? feed.continuation : null;
  // The app's own line comes before how a task ended: "Stopped everything." says it for all of them.
  const notice = card && !feed.question && !feed.ask ? (props.notice ?? null) : null;
  let left: ReactNode = null;
  let right: ReactNode = null;
  // While the person talks, the left wing says what their voice is for (Dictating, Flow, Editing) and the meter takes its tint.
  const wing = display === 'wings' && activity === 'listening' ? MODE_WING : WING;
  if (display === 'wings' && activity === 'listening') {
    left = <ModeBadge kind={feed.voice} onBlack reduced={reduced} />;
    right =
      feed.bubble === 'processing' ? (
        <PixelSpinner label="Writing what you said" />
      ) : (
        <span style={waveStyle(feed.voice)} className="flex text-white" data-voice-wave={feed.voice}>
          {/* Remounted per kind: the meter reads its colors once. */}
          <Waveform key={feed.voice} level={micLevel} className="h-4 w-[26px]" label="Microphone level" reducedMotion={reduced} />
        </span>
      );
  } else if (display === 'wings' && activity === 'speaking') {
    left = <PixelIcon name="sound-on" />;
    right = <Waveform level={voiceLevel} className="h-4 w-[26px]" label={`${FLOW} is speaking`} reducedMotion={reduced} />;
  } else if (continuation) {
    left = continuation.killed ? <PixelIcon name="skull" title="Stopped with the Kill Switch" /> : <PixelIcon name="pause" title={`${FLOW} had to stop`} />;
    right = <PixelIcon name="agent" />;
  } else if (card) {
    // While Flow listens to the person during the task, the left wing is the microphone's level (or the mic, off).
    const listening = feed.converse.on && feed.converse.listening && !feed.converse.muted;
    left = result ? (
      <PixelIcon name={result.ok ? 'check' : 'stop'} title={result.ok ? 'Done' : 'Stopped'} />
    ) : feed.converse.paused ? (
      <PixelIcon name="pause" title="Paused" />
    ) : feed.hearing && hearLevel ? (
      <Waveform level={hearLevel} className="h-4 w-[26px]" label={`${FLOW} is listening to the Mac`} reducedMotion={reduced} />
    ) : listening && listenLevel ? (
      <Waveform level={listenLevel} className="h-4 w-[26px]" label={`${FLOW} is listening to you`} reducedMotion={reduced} />
    ) : feed.converse.on && feed.converse.muted ? (
      <PixelIcon name="mic-off" title="Microphone off" />
    ) : (
      <PixelSpinner label={`${FLOW} is working`} />
    );
    right = app ? <PixelIcon name={appIconFor(appId, app)} title={app} /> : <PixelIcon name={feed.work.mode === 'ghost' ? 'mode-ghost' : 'agent'} />;
  }
  // A question waiting for the person comes first on the card; then, for a moment, how they answered it.
  const question = card && !result ? feed.question : null;
  // Flow's own question to the person, behind any approval.
  const ask = card && !result && !question ? feed.ask : null;
  const answered = card && !result && !question && !ask ? (props.answered ?? null) : null;
  if (question) left = <PixelIcon name="shield" title="Waiting for your OK" />;
  else if (ask) left = <PixelIcon name="help" title={`${FLOW} has a question`} />;
  else if (notice) left = <PixelIcon name={notice.action ? 'warning' : 'info'} title="FlowShip" />;
  else if (answered) left = <PixelIcon name={answered.text === 'Allowed' ? 'check' : 'cancel'} title={answered.text} />;
  const task = result ? feed.tasks.find((t) => t.planId === result.planId) : (feed.tasks.find((t) => t.planId === feed.work.planId) ?? feed.tasks.find((t) => t.status === 'running' || t.status === 'waiting'));
  const goal = task ? feed.goals[task.planId] : undefined;
  const title = question?.title ?? ask?.question ?? answered?.title ?? (continuation ? `Continue where ${FLOW} stopped?` : (result?.title ?? (feed.client ? `${feed.client} is using ${FLOW}` : (goal?.outcome || task?.title || `${FLOW} is working`))));
  const line = result || continuation ? null : cardLine(feed, props.now ?? Date.now());
  const words = continuation ? continuation.line : result ? result.text : (line ?? (task?.words?.trim() || workLine(feed)));
  const extra = continuation ? 'Point here to continue or discard' : feed.client ? null : goalLine(goal);
  // The step's own icon beside Flow's step line ("Typing", "Scrolling", "Searching the web"), the same one its cursor shows.
  const stepAction = !result && !continuation && line === null && task?.words?.trim() && task.action ? task.action : null;
  const progress = !result && task && task.total > 0 ? Math.min(1, task.done / task.total) : null;
  const chip = question || ask ? 'Waiting' : answered ? answered.text : chipOf(task, result, feed);
  const fade = useFade('notch', shown, Boolean(reduced));
  const frozen = props.frozenOpacity;
  const drawn = shown || fade.present || frozen !== undefined;
  return (
    <div
      ref={frozen === undefined ? fade.ref : undefined}
      className="absolute top-0 left-1/2"
      style={{ width: shape.width, height: shape.height, marginLeft: -shape.width / 2, willChange: 'opacity', ...(frozen === undefined ? {} : { opacity: frozen }) }}
      aria-hidden={!shown}
      data-notch-compact={display}
      data-fade="notch"
      data-fade-on={shown ? 'true' : 'false'}
    >
      <div className="absolute top-0 left-0 flex items-center justify-center" style={{ width: wing, height: band }}>
        {drawn && left}
      </div>
      <div className="absolute top-0 right-0 flex items-center justify-center" style={{ width: wing, height: band }}>
        {drawn && right}
      </div>
      {card && (
        <div className="absolute inset-x-3 flex flex-col gap-1" style={{ top: band + 4 }} data-notch-card>
          <p className="flex min-w-0 items-center gap-2">
            <span className="min-w-0 flex-1 truncate text-[13px] leading-5 text-white" data-notch-title>
              {notice ? notice.text : title}
            </span>
            <span className="shrink-0 border border-white/35 px-1.5 font-pixel text-[11px] leading-4 text-white/85" data-notch-chip>
              {notice ? FLOW : continuation ? (continuation.killed ? 'Killed' : 'Paused') : chip}
            </span>
          </p>
          {question ? (
            <p role="status" className="flex min-w-0 items-center text-[12px] leading-4 text-white/70" data-notch-line data-notch-question={question.id}>
              {question.keys ? <KeyHint card={question} white /> : <span className="truncate">Waiting for your OK at the top right</span>}
            </p>
          ) : ask ? (
            <p role="status" className="flex min-w-0 items-center gap-1.5 text-[12px] leading-4 text-white/70" data-notch-line data-notch-ask-line={ask.id}>
              {ask.keys ? (
                <>
                  <Keycap k="tab" size="sm" className={WHITE_CAPS} aria-hidden />
                  <span aria-label="Tab to answer">to answer</span>
                </>
              ) : (
                <span className="truncate">Point here to answer</span>
              )}
            </p>
          ) : notice ? (
            notice.action && (
              <p role="status" className="truncate text-[12px] leading-4 text-white/70" data-notch-line data-notch-notice>
                {notice.action === 'kill' ? 'Point here for the Kill Switch' : 'Point here to open System Settings'}
              </p>
            )
          ) : answered ? (
            <p role="status" className="truncate text-[12px] leading-4 text-white/70" data-notch-line data-notch-answered={answered.text}>
              {answered.text === 'Allowed' ? `${FLOW} goes on.` : `${FLOW} will not do it.`}
            </p>
          ) : (
            <p role="status" className="flex min-w-0 items-center gap-1.5 text-[12px] leading-4 text-white/70" data-notch-line>
              {stepAction && <PixelIcon name={flowActions[stepAction].icon} className="shrink-0 text-white/85" data-notch-action={stepAction} />}
              <span className="min-w-0 truncate">
                <RichText key={continuation ? 'continuation' : result ? `r-${result.planId}` : 'work'} text={words} inline reveal={Boolean(result)} />
              </span>
            </p>
          )}
          {!question && !ask && !answered && !notice && extra && (
            <p className="truncate text-[11px] leading-4 text-white/55" data-notch-goal-line>
              {extra}
            </p>
          )}
          {!question && !ask && !answered && !notice && !continuation && <ProgressBar value={progress} running={!result && drawn} reduced={reduced} />}
        </div>
      )}
    </div>
  );
}

/**
 * A 2 px line: how many of the plan's steps are done, or, for a task with no
 * list of steps, a short segment that travels while it runs (transform only;
 * still under reduced motion). Full when the task is over.
 */
function ProgressBar({ value, running, reduced }: { value: number | null; running: boolean; reduced?: boolean }) {
  return (
    <span className="relative mt-1 block h-[2px] w-full overflow-hidden bg-white/15" data-notch-progress={value === null ? (running ? 'running' : 'full') : Math.round(value * 100)}>
      {value !== null || !running ? (
        <span className="absolute inset-y-0 left-0 w-full origin-left bg-white/80" style={{ transform: `scaleX(${value ?? 1})`, transition: reduced ? 'none' : 'transform 240ms ease-out' }} />
      ) : (
        <span className={cn('absolute inset-y-0 left-0 w-1/4 bg-white/80', !reduced && 'notch-travel')} />
      )}
    </span>
  );
}

/* ------------------------------------------------------------ open */

function Panel(props: NotchViewProps) {
  const { panel, feed, activity, open, reduced, field, warning } = props;
  const { shape, band, gap, variant } = panel;
  const side = Math.max(0, (shape.width - gap) / 2);
  const working = activity === 'working' || ownWork(feed) || Boolean(feed.client);
  const speaking = feed.speaking;
  const converse = feed.converse;
  const paused = pausedLine(feed);
  const hint = props.now !== undefined && feed.hint && props.now < feed.hint.until ? feed.hint.text : null;
  // Under the status: why Flow waits, the hint where the line above does not carry it, or the person's last words.
  const converseLine = paused ?? (feed.work.mode !== 'watch' ? hint : null) ?? (converse.heard ? `You: ${converse.heard}` : null);
  return (
    <div
      className={cn('absolute top-0 left-1/2', !open && 'pointer-events-none')}
      style={{
        width: shape.width,
        height: shape.height,
        marginLeft: -shape.width / 2,
        // Laid out at its own size always; only its opacity changes, so nothing moves inside the growing outline.
        opacity: open ? 1 : 0,
        transition: reduced ? 'none' : open ? 'opacity 200ms linear 90ms' : 'opacity 90ms linear',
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
        {open && !working && !speaking && (
          <NotchButton icon="settings" label={`Open ${FLOW}'s settings`} onClick={props.onSettings}>
            Settings
          </NotchButton>
        )}
        {speaking && open && (
          <NotchButton icon="sound-off" label={`Stop ${FLOW} talking`} onClick={props.onQuiet}>
            Quiet
          </NotchButton>
        )}
      </div>
      <div className="absolute inset-x-0 bottom-0 flex flex-col gap-2 px-4 pb-3" style={{ top: band + 6 }}>
        {feed.question && <QuestionRow card={feed.question} waiting={feed.waiting} open={open} onAnswer={props.onAnswer} />}
        {/* Flow's question to the person takes the whole body, so it always fits under the camera; an approval comes first. */}
        {feed.ask && !feed.question && props.ask ? <NotchAsk card={feed.ask} open={open} {...props.ask} /> : <>
        {props.notice && (
          <p className="flex min-w-0 items-start justify-between gap-2 text-[13px] leading-5" data-notch-notice-row>
            <span className="min-w-0">{props.notice.text}</span>
            {props.notice.action === 'kill' && <KillSwitchButton tone="notch" />}
            {props.notice.action === 'pane' && (
              <NotchButton icon="settings" label="Open System Settings" onClick={props.onNotice}>
                Open Settings
              </NotchButton>
            )}
          </p>
        )}
        {!working && feed.continuation && (
          <div className="flex min-w-0 flex-col gap-1.5" data-notch-continuation>
            <p className="flex min-w-0 items-start gap-1.5 text-[13px] leading-5">
              <PixelIcon name={feed.continuation.killed ? 'skull' : 'pause'} className="mt-0.5 shrink-0" />
              <span className="min-w-0">{feed.continuation.line}</span>
            </p>
            <p className="flex items-center gap-1.5">
              <NotchButton icon="play" label={`Continue: ${FLOW} reads the screen again and carries on`} onClick={props.onContinue} keys="Tab">
                Continue
              </NotchButton>
              <NotchButton icon="close" label="Discard what was kept for continuing" onClick={props.onDiscard} keys="Escape">
                Discard
              </NotchButton>
            </p>
          </div>
        )}
        {working && (
          <div className="flex min-w-0 flex-col gap-1" data-notch-status>
            {/* The way out sits on the first row, under the band: Stop and the Kill Switch side by side never fit beside the camera. */}
            <div className="flex min-w-0 items-center gap-1.5 text-[13px] leading-5" data-notch-controls>
              {feed.app.app || feed.wait.app ? <PixelIcon name={appIconFor((feed.wait.active ? feed.wait.appId : feed.app.appId) ?? '', (feed.wait.active ? feed.wait.app : feed.app.app) ?? '')} className="shrink-0" /> : null}
              <span className="min-w-0 flex-1 truncate">{workSentence(feed)}</span>
              {open && (
                <NotchButton icon="stop" label={feed.client ? `Stop ${feed.client}` : `Stop ${FLOW}`} onClick={props.onStop} keys={feed.work.mode === 'watch' && ownWork(feed) ? 'Escape' : undefined}>
                  Stop
                </NotchButton>
              )}
              {open && <KillSwitchButton tone="notch" />}
            </div>
            {feed.work.mode === 'watch' && ownWork(feed) && <p className="truncate text-[12px] leading-4 text-white/55">{hint ?? 'Press Esc twice to stop'}</p>}
            {ownWork(feed) && feed.work.planId && feed.goals[feed.work.planId] && (
              <p className="truncate text-[12px] leading-4 text-white/70" data-notch-goal>
                Goal: {feed.goals[feed.work.planId]!.outcome}
                {goalLine(feed.goals[feed.work.planId]) ? ` \u00b7 ${goalLine(feed.goals[feed.work.planId])}` : ''}
              </p>
            )}
            {converseLine && (
              <p className="flex min-w-0 items-center gap-2" data-notch-converse>
                <span role="status" className="min-w-0 flex-1 truncate text-[12px] leading-4 text-white/75">
                  {converseLine}
                </span>
                {converse.paused && open && props.onResume && (
                  <NotchButton icon="play" label={`Let ${FLOW} go on now`} onClick={props.onResume}>
                    Resume
                  </NotchButton>
                )}
              </p>
            )}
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
        {feed.drawings > 0 && props.onClear && (
          // Its own row: beside the camera there is no room once Settings, Quiet or Stop are there.
          <p className="flex min-w-0 shrink-0 items-center gap-2 text-[12px] leading-4 text-white/70" data-notch-drawings={feed.drawings}>
            <PixelIcon name="edit" size={16} className="shrink-0" />
            <span className="min-w-0 flex-1 truncate">{FLOW} drew on your screen. Esc clears it too.</span>
            <NotchButton icon="close" label={`Take ${FLOW}'s drawings off the screen`} onClick={props.onClear}>
              Clear
            </NotchButton>
          </p>
        )}
        <Tasks tasks={feed.tasks} current={feed.work.active ? (feed.work.planId ?? null) : null} />
        <Chat entries={feed.chat} open={open} hint={!working && feed.tasks.length === 0} onOpenSource={props.onOpenSource} />
        {/* The mic toggle sits beside the field, where you talk to Flow: the band has room for Quiet and Stop only. */}
        <div className="flex shrink-0 items-center gap-2">
          <div className="min-w-0 flex-1">
            <Field {...field} open={open} />
          </div>
          {working && open && converse.on && props.onMute && (
            <NotchButton icon={converse.muted ? 'mic-off' : 'mic'} label={converse.muted ? `Let ${FLOW} hear you again` : `Stop ${FLOW} listening`} pressed={converse.muted} onClick={() => props.onMute?.(!converse.muted)} />
          )}
        </div>
        </>}
      </div>
    </div>
  );
}

/** The question on top of the approval queue, in the open panel: what Flow asks, its keys, and Allow and Deny. */
function QuestionRow({ card, waiting, open, onAnswer }: { card: ApprovalCard; waiting: number; open: boolean; onAnswer?: (card: ApprovalCard, choice: ApprovalChoice) => void }) {
  const words = keyWords(card);
  const cap = (w: string) => w[0]!.toUpperCase() + w.slice(1);
  return (
    <div className="flex shrink-0 flex-col gap-1.5" data-notch-question-row={card.id}>
      <p className="flex min-w-0 items-center gap-1.5 text-[13px] leading-5">
        <PixelIcon name="shield" className="shrink-0" />
        <span className="min-w-0 flex-1 truncate">{card.title}</span>
        {waiting > 1 && <span className="shrink-0 font-pixel text-[11px] text-white/55">{waiting - 1} more</span>}
      </p>
      <div className="flex min-w-0 items-center gap-1.5">
        {open && onAnswer && (
          <>
            <NotchButton icon="check" label={`${cap(words.allow)}: ${card.title}`} keys={card.keys === 'tab' ? 'Tab' : undefined} onClick={() => onAnswer(card, 'allow')}>
              {cap(words.allow)}
            </NotchButton>
            <NotchButton icon="cancel" label={`${cap(words.deny)}: ${card.title}`} keys={card.keys ? 'Escape' : undefined} onClick={() => onAnswer(card, 'deny')}>
              {cap(words.deny)}
            </NotchButton>
          </>
        )}
        <KeyHint card={card} white className="ml-1 text-white/60" />
      </div>
    </div>
  );
}

const TASK_WORD: Record<NotchTask['status'], string> = { running: 'Running', waiting: 'Waiting', done: 'Done', failed: 'Did not finish', stopped: 'Stopped' };

/** Running and recent tasks, newest first, each with its status (the one running now is in the line above). */
function Tasks({ tasks, current }: { tasks: NotchTask[]; current: string | null }) {
  const shown = tasks.filter((t) => t.planId !== current).slice(0, 2);
  if (!shown.length) return null;
  return (
    <ul className="flex shrink-0 flex-col gap-0.5" aria-label="Recent tasks" data-notch-tasks>
      {shown.map((t) => (
        <li key={t.planId} className="flex min-w-0 items-center gap-2 text-[12px] leading-4 text-white/65">
          <span className="min-w-0 flex-1 truncate">{t.title}</span>
          <span className="shrink-0 font-pixel text-[11px] text-white/55">{TASK_WORD[t.status]}</span>
        </li>
      ))}
    </ul>
  );
}

/** The conversation: the person's lines on the right, Flow's on the left, steps small and grey. The latest line stays in view. */
function Chat({ entries, open, hint, onOpenSource }: { entries: ChatEntry[]; open: boolean; hint: boolean; onOpenSource?: (url: string) => void }) {
  const list = useRef<HTMLOListElement | null>(null);
  const last = entries[entries.length - 1]?.key;
  useEffect(() => {
    const node = list.current;
    if (node && open) node.scrollTop = node.scrollHeight;
  }, [last, entries.length, open]);
  if (entries.length === 0) {
    return (
      <div className="flex min-h-0 flex-1 flex-col gap-2 text-[13px] leading-5 text-white/55">
        {hint && <p>Type to {FLOW}. It does it on your Mac and answers here. Return sends.</p>}
        {hint && <CallHint onBlack className="text-white/55" />}
      </div>
    );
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
                {/* A line Flow is still writing grows in place, with the writing dot after its last word. */}
                <RichText text={e.text} streaming={Boolean(e.streaming)} reveal={e.key === last || Boolean(e.streaming)} />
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
              <li key={e.key} className="flex flex-col gap-0.5">
                <span className="flex items-start gap-1.5 text-[13px] leading-5 text-white">
                  <PixelIcon name={e.ok ? 'check' : 'warning'} className="mt-0.5 shrink-0" />
                  <RichText text={e.text} reveal={e.key === last} className="min-w-0" />
                </span>
                {e.sources && e.sources.length > 0 && <Sources sources={e.sources} open={open} onOpen={onOpenSource} />}
              </li>
            );
        }
      })}
    </ol>
  );
}

/** "bbc.co.uk" for a source's address. */
export function siteOf(url: string): string {
  try {
    return new URL(url).hostname.replace(/^www\./, '');
  } catch {
    return url;
  }
}

/** The web pages an answer rests on: short site names, each opening its page. */
function Sources({ sources, open, onOpen }: { sources: WebSource[]; open: boolean; onOpen?: (url: string) => void }) {
  return (
    <p className="flex min-w-0 flex-wrap items-center gap-x-1.5 gap-y-0.5 pl-[22px] text-[12px] leading-4 text-white/60" data-notch-sources>
      <PixelIcon name="globe" size={16} className="shrink-0" />
      <span className="shrink-0">Sources:</span>
      {sources.map((s) => (
        <button
          key={s.url}
          type="button"
          title={s.title ? `${s.title} (${s.url})` : s.url}
          aria-label={`Open ${s.title || siteOf(s.url)} in your browser`}
          tabIndex={open ? 0 : -1}
          disabled={!onOpen}
          onClick={() => onOpen?.(s.url)}
          className="max-w-[160px] truncate underline decoration-white/35 underline-offset-2 hover:text-white disabled:no-underline"
        >
          {siteOf(s.url)}
        </button>
      ))}
    </p>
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
  pressed,
}: {
  icon?: Parameters<typeof PixelIcon>[0]['name'];
  label: string;
  children?: ReactNode;
  pressed?: boolean;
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
      aria-pressed={pressed}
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
