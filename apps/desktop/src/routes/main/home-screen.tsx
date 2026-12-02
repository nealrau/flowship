/*
 * Home: Flow says hello, anything that stops dictation from working comes
 * first, then how to dictate, a box to try it in, today's numbers, and the
 * last few dictations.
 */
import { useEffect, useId, useMemo, useRef, useState } from 'react';
import { Button } from '@ui/components/button';
import { Textarea } from '@ui/components/input';
import { DotLoader, DOT_FRAMES } from '@ui/components/dot-flow';
import { FrameLayer } from '@ui/components/pixel';
import { PixelIcon } from '@ui/icons/PixelIcon';
import { bridge, isNative } from '@/bridge';
import type { BubbleState, HistoryEntry, PermissionKind, PermissionState, PermissionStatus } from '@/bridge/types';
import { useDictationLive, useHistory, usePermissions } from '@/lib/use-bridge';
import { brand } from './brand';
import { useMain } from './context';
import {
  appKindLabel,
  commandModifierCap,
  describeMinutes,
  deviceWord,
  editLabel,
  formatAgo,
  formatDuration,
  greeting,
  key,
  plural,
  pushKeyCaps,
  pushKeyWords,
  todayStats,
  uniqueEdits,
  TYPING_WPM,
  type KeySpec,
} from './format';
import { Keys, LinkButton, Panel, Rule, Screen, ScreenHeader, Section, Stat } from './kit';

/* ------------------------------------------------------------ health */

interface Issue {
  id: string;
  title: string;
  why: string;
  action: string;
  fix: () => Promise<unknown>;
}

const GLOBE_DOES: Record<string, string> = {
  emoji: 'opens the emoji picker',
  'input-source': 'switches the keyboard language',
  dictation: 'starts Apple Dictation',
};

function permissionFix(kind: PermissionKind, state: PermissionState): { action: string; fix: () => Promise<unknown> } {
  if (state === 'not-determined') return { action: 'Allow', fix: () => bridge.system.requestPermission(kind) };
  return { action: 'Open System Settings', fix: () => bridge.system.openSettingsPane(kind) };
}

function findIssues(p: PermissionStatus | null, pushKey: string | undefined, platform: string | undefined): Issue[] {
  if (!p) return [];
  const device = deviceWord(platform === 'windows' ? 'windows' : 'macos');
  const issues: Issue[] = [];
  if (p.microphone !== 'granted') {
    issues.push({ id: 'microphone', title: 'Microphone', why: 'So FlowShip can hear you.', ...permissionFix('microphone', p.microphone) });
  }
  if (p.accessibility !== 'granted') {
    issues.push({ id: 'accessibility', title: 'Accessibility', why: `So FlowShip can type into other apps on your ${device}.`, ...permissionFix('accessibility', p.accessibility) });
  }
  const globe = GLOBE_DOES[p.globeKeyAction];
  if (platform !== 'windows' && (pushKey ?? 'fn') === 'fn' && globe) {
    issues.push({
      id: 'globe',
      title: 'Globe key',
      why: `Right now the fn key ${globe}. Set “Press Globe key to” to Do Nothing so it only talks to FlowShip.`,
      action: 'Open Keyboard settings',
      fix: () => bridge.system.openSettingsPane('keyboard'),
    });
  }
  return issues;
}

const COUNT_WORDS: Record<number, string> = { 2: 'Two', 3: 'Three', 4: 'Four' };

function HealthBanner({ issues }: { issues: Issue[] }) {
  const headingId = useId();
  const [busy, setBusy] = useState<string | null>(null);
  const count = issues.length;
  return (
    <section aria-labelledby={headingId} className="relative isolate mb-12 flex flex-col gap-3 py-4 pr-4 pl-6">
      <FrameLayer lg />
      <span aria-hidden className="absolute top-[2px] bottom-[2px] left-[2px] w-1 bg-mark" />
      <div className="flex items-start gap-3">
        <PixelIcon name="warning" className="mt-px shrink-0 text-ink" />
        <div className="flex flex-col gap-1.5">
          <h2 id={headingId} className="font-pixel text-px-1 text-ink">
            <span className="bg-mark px-1 text-on-mark [box-decoration-break:clone] [-webkit-box-decoration-break:clone]">
              {count === 1 ? 'One thing' : `${COUNT_WORDS[count] ?? count} things`} to fix before FlowShip can type for you
            </span>
          </h2>
          <p className="text-[14px] leading-6 text-ink-muted">Each takes a few seconds, and FlowShip notices on its own.</p>
        </div>
      </div>
      <ul className="flex flex-col pl-7">
        {issues.map((issue) => (
          <li key={issue.id}>
            <Rule />
            <div className="flex flex-wrap items-center justify-between gap-x-4 gap-y-2 py-3">
              <p className="min-w-[14rem] flex-1 text-[14px] leading-5 text-ink-muted">
                <span className="font-pixel text-px-1 text-ink">{issue.title}</span>
                <span className="block pt-1">{issue.why}</span>
              </p>
              <Button
                size="sm"
                loading={busy === issue.id}
                onClick={async () => {
                  setBusy(issue.id);
                  try {
                    await issue.fix();
                  } finally {
                    setBusy(null);
                  }
                }}
              >
                {issue.action}
              </Button>
            </div>
          </li>
        ))}
      </ul>
    </section>
  );
}

/* ------------------------------------------------------------ how to */

function Tips({ talk, talkWords, space, modifier, doubleTap, withSpace }: { talk: KeySpec[]; talkWords: string; space: KeySpec; modifier: KeySpec | null; doubleTap: boolean; withSpace: boolean }) {
  const rows: { keys: KeySpec[]; text: string }[] = [{ keys: talk, text: 'Hold to talk. Let go, and your words appear where the cursor is.' }];
  if (doubleTap || withSpace) {
    const how = doubleTap && withSpace ? `Press both together, or double-tap ${talkWords}.` : withSpace ? 'Press both together.' : `Double-tap ${talkWords}.`;
    rows.push({ keys: withSpace ? [...talk, space] : [...talk, ...talk], text: `Hands-free, for longer thoughts. ${how} Tap ${talkWords} again when you are done.` });
  }
  rows.push({ keys: [key('esc')], text: 'Cancel while you talk. Nothing gets typed.' });
  if (modifier) rows.push({ keys: [...talk, modifier], text: 'Edit selected text by voice. Select it, hold both, and say something like “make this shorter”.' });
  return (
    <Panel tone="quiet" className="px-4 py-1">
      <dl className="grid grid-cols-[max-content_1fr] items-start gap-x-5">
        {rows.map((row, i) => (
          <div key={i} className="contents">
            <dt className={i > 0 ? 'border-t border-dotted border-rule py-3' : 'py-3'}>
              <Keys keys={row.keys} />
            </dt>
            <dd className={i > 0 ? 'border-t border-dotted border-rule py-3 text-[14px] leading-6 text-ink' : 'py-3 text-[14px] leading-6 text-ink'}>{row.text}</dd>
          </div>
        ))}
      </dl>
    </Panel>
  );
}

/* ------------------------------------------------------------ try it */

const RECORDING: readonly BubbleState[] = ['listening', 'handsfree', 'command'];

/** Shorter presses are taps, not dictations. */
const TAP_MS = 350;

const STATUS_TEXT: Partial<Record<BubbleState, string>> = {
  listening: 'Listening. Let go when you are done.',
  handsfree: 'Listening hands-free. Press Finish when you are done.',
  command: 'Listening for an edit.',
  processing: 'Writing it down',
  inserted: 'Inserted',
  copied: 'Copied to the clipboard',
  cancelled: 'Cancelled. Nothing was typed.',
};

function TryIt({ talkWords }: { talkWords: string }) {
  const { takeRequest, requestToken } = useMain();
  const live = useDictationLive();
  const state = live.snapshot.state;
  const [text, setText] = useState('');
  const [last, setLast] = useState<HistoryEntry | null>(null);
  const textareaRef = useRef<HTMLTextAreaElement | null>(null);
  const session = useRef(false);
  const held = useRef(false);
  const stateRef = useRef(state);
  stateRef.current = state;
  const recording = RECORDING.includes(state);
  const busy = recording || state === 'processing';
  const labelId = useId();
  const hintId = useId();

  const startedAt = useRef(0);
  const [tip, setTip] = useState('');

  const start = (handsFree = false) => {
    if (RECORDING.includes(stateRef.current) || stateRef.current === 'processing') return;
    session.current = true;
    startedAt.current = Date.now();
    setTip('');
    textareaRef.current?.focus({ preventScroll: true });
    void bridge.dictation.start({ handsFree });
  };
  const stop = () => void bridge.dictation.stop();
  // Letting go of the button or the stand-in key. A quick tap is not a dictation, the same as a tap of fn.
  const release = () => {
    if (stateRef.current !== 'listening') return;
    if (Date.now() - startedAt.current < TAP_MS) {
      session.current = false;
      setTip('That was a quick tap. Keep holding while you talk, then let go.');
      void bridge.dictation.cancel();
    } else stop();
  };

  // What Flow heard and typed, for dictations started here or spoken into this box.
  useEffect(
    () =>
      bridge.on('history', (entry) => {
        const focused = document.activeElement === textareaRef.current;
        if (!session.current && !focused) return;
        session.current = false;
        setLast(entry);
        // Natively the text is pasted into the focused box; the browser preview has to put it there itself.
        if (!isNative) setText((t) => (t.trim() ? `${t.replace(/\s+$/, '')} ${entry.text}` : entry.text));
      }),
    [],
  );

  // The browser preview has no fn key: hold the backquote key instead. Esc cancels everywhere.
  useEffect(() => {
    const isTalkKey = (event: KeyboardEvent) => !isNative && (event.code === 'Backquote' || event.key === '`') && !event.metaKey && !event.ctrlKey && !event.altKey;
    const onDown = (event: KeyboardEvent) => {
      if (event.key === 'Escape' && RECORDING.includes(stateRef.current) && !document.querySelector('[aria-modal="true"]')) {
        event.preventDefault();
        void bridge.dictation.cancel();
        return;
      }
      if (!isTalkKey(event) || document.querySelector('[aria-modal="true"]')) return;
      event.preventDefault();
      if (event.repeat || held.current) return;
      held.current = true;
      start();
    };
    const onUp = (event: KeyboardEvent) => {
      if (!isTalkKey(event) || !held.current) return;
      event.preventDefault();
      held.current = false;
      release();
    };
    const onBlur = () => {
      if (!held.current) return;
      held.current = false;
      release();
    };
    window.addEventListener('keydown', onDown);
    window.addEventListener('keyup', onUp);
    window.addEventListener('blur', onBlur);
    return () => {
      window.removeEventListener('keydown', onDown);
      window.removeEventListener('keyup', onUp);
      window.removeEventListener('blur', onBlur);
    };
    // start and release only touch refs, state setters and the bridge.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, []);

  // "Start dictation" from the command menu lands here, hands-free.
  useEffect(() => {
    const request = takeRequest('home');
    if (request?.action === 'dictate') start(true);
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [requestToken, takeRequest]);

  const status = tip && (state === 'hidden' || state === 'cancelled') ? tip : STATUS_TEXT[state] ?? (state === 'error' ? live.snapshot.message ?? 'Something went wrong.' : '');
  const edits = last ? uniqueEdits(last.edits) : [];

  return (
    <div className="flex flex-col gap-4">
      <Panel className="flex flex-col gap-3 p-3">
        <span id={labelId} className="sr-only">
          Practice box
        </span>
        <Textarea
          ref={textareaRef}
          aria-labelledby={labelId}
          aria-describedby={hintId}
          value={text}
          onChange={(event) => setText(event.target.value)}
          autoGrow
          rows={3}
          maxRows={8}
          placeholder={isNative ? `Click here, hold ${talkWords}, and say a sentence.` : 'Hold the button below and say a sentence.'}
        />
        <div className="flex flex-wrap items-center gap-2">
          <Button
            variant="primary"
            icon={<PixelIcon name="mic" />}
            aria-describedby={hintId}
            disabled={state === 'handsfree'}
            onMouseDown={(event) => event.preventDefault()}
            onPointerDown={(event) => {
              if (event.button !== 0) return;
              event.currentTarget.setPointerCapture(event.pointerId);
              start();
            }}
            onPointerUp={release}
            onPointerCancel={release}
            onKeyDown={(event) => {
              if ((event.key === ' ' || event.key === 'Enter') && !event.repeat) {
                event.preventDefault();
                start();
              }
            }}
            onKeyUp={(event) => {
              if (event.key === ' ' || event.key === 'Enter') {
                event.preventDefault();
                release();
              }
            }}
          >
            {state === 'listening' ? 'Listening' : 'Hold to talk'}
          </Button>
          <Button
            variant="secondary"
            onMouseDown={(event) => event.preventDefault()}
            disabled={state === 'listening' || state === 'processing'}
            onClick={() => (state === 'handsfree' ? stop() : start(true))}
          >
            {state === 'handsfree' ? 'Finish' : 'Hands-free'}
          </Button>
          <span role="status" className="flex min-h-6 min-w-0 flex-1 items-center gap-2 text-[13px] leading-5 text-ink-muted">
            {state === 'processing' && <DotLoader frames={DOT_FRAMES.transcribing} duration={110} className="text-ink" />}
            {status}
          </span>
          {(text || last) && !busy && (
            <Button
              variant="ghost"
              size="sm"
              onClick={() => {
                setText('');
                setLast(null);
                textareaRef.current?.focus();
              }}
            >
              Clear
            </Button>
          )}
        </div>
        <p id={hintId} className="text-[13px] leading-5 text-ink-muted">
          {isNative
            ? `Hold ${talkWords} anywhere in this box, or hold the button. Esc cancels.`
            : 'This preview uses a pretend microphone. Hold the button, or hold the ` key as a stand-in for fn. Esc cancels.'}
        </p>
      </Panel>

      {last && (
        <Panel tone="quiet" className="px-4 py-4">
          <dl className="flex flex-col gap-4">
            <div className="flex flex-col gap-1">
              <dt className="font-pixel text-px-1 text-ink-muted">You said</dt>
              <dd className="text-[15px] leading-6 text-ink-muted">“{last.raw}”</dd>
            </div>
            <div className="flex flex-col gap-1">
              <dt className="font-pixel text-px-1 text-ink-muted">{brand.assistantName} typed</dt>
              <dd className="whitespace-pre-wrap text-[15px] leading-6 text-ink">{last.text}</dd>
            </div>
            {edits.length > 0 && (
              <div className="flex flex-col gap-2">
                <dt className="font-pixel text-px-1 text-ink-muted">What changed</dt>
                <dd>
                  <ul className="flex flex-col gap-1.5">
                    {edits.map((edit) => (
                      <li key={edit} className="flex items-start gap-2 text-[14px] leading-5 text-ink">
                        <PixelIcon name="check" className="mt-[2px] shrink-0" />
                        {editLabel(edit)}
                      </li>
                    ))}
                  </ul>
                </dd>
              </div>
            )}
          </dl>
        </Panel>
      )}
    </div>
  );
}

/* ------------------------------------------------------------ today */

function Today({ rows }: { rows: readonly HistoryEntry[] }) {
  const stats = useMemo(() => todayStats(rows), [rows]);
  if (stats.count === 0) {
    return <p className="text-[14px] leading-6 text-ink-muted">Nothing yet today. Your first dictation will show up here.</p>;
  }
  const saved = Math.round(stats.savedMinutes);
  return (
    <div className="flex flex-col gap-3">
      <div className="grid gap-3 @sm:grid-cols-3">
        <Stat value={stats.count.toLocaleString()} label={stats.count === 1 ? 'dictation' : 'dictations'} />
        <Stat value={stats.words.toLocaleString()} label="words written by voice" />
        <Stat value={stats.savedMinutes < 0.5 ? '<1' : saved.toLocaleString()} label={saved === 1 ? 'minute saved' : 'minutes saved'} />
      </div>
      <p className="text-[13px] leading-5 text-ink-muted">
        {describeMinutes(stats.savedMinutes).replace(/^./, (c) => c.toUpperCase())} saved, compared with typing {plural(stats.words, 'word')} at {TYPING_WPM} words per minute.
        You spent {formatDuration(stats.speakingMs)} talking.
      </p>
    </div>
  );
}

/* ------------------------------------------------------------ recent */

function Recent({ rows }: { rows: readonly HistoryEntry[] }) {
  const { go } = useMain();
  const recent = rows.filter((r) => r.mode === 'dictation' || r.mode === 'command').slice(0, 3);
  if (recent.length === 0) return <p className="text-[14px] leading-6 text-ink-muted">Your dictations will show up here.</p>;
  return (
    <ul className="flex flex-col">
      {recent.map((entry, i) => {
        const kind = appKindLabel(entry.appKind);
        return (
          <li key={entry.id}>
            {i > 0 && <Rule />}
            <button
              type="button"
              onClick={() => go('history', { entryId: entry.id })}
              className="group/recent relative isolate flex w-full cursor-pointer flex-col gap-1.5 px-3 py-3 text-left"
            >
              <FrameLayer className="[--frame-color:transparent] [--frame-fill:transparent] group-hover/recent:[--frame-fill:var(--paper-raised)]" />
              <span className="flex flex-wrap items-baseline gap-x-2 font-pixel text-px-1 text-ink-muted">
                <span className="text-ink">{entry.app?.name ?? 'Unknown app'}</span>
                {kind && <span>{kind}</span>}
                <span className="text-ink-faint">{formatAgo(entry.createdAt)}</span>
              </span>
              <span className="line-clamp-2 text-[14px] leading-5 text-ink">{entry.text}</span>
            </button>
          </li>
        );
      })}
    </ul>
  );
}

/* ------------------------------------------------------------ screen */

export function HomeScreen() {
  const { settings, system, go } = useMain();
  const permissions = usePermissions();
  const { rows } = useHistory('');
  const platform = system?.platform;
  const talk = pushKeyCaps(settings?.pushKey, platform);
  const talkWords = pushKeyWords(settings?.pushKey, platform);
  const issues = findIssues(permissions, settings?.pushKey, platform);

  return (
    <Screen>
      <ScreenHeader title={greeting()}>
        <p>
          I’m {brand.assistantName}. Hold {talkWords} in any app, say what you want to write, and let go. I’ll type it wherever your cursor is.
        </p>
      </ScreenHeader>

      {issues.length > 0 && <HealthBanner issues={issues} />}

      <div className="flex flex-col gap-12">
        <Section title="How to dictate" description="These work in any app where you can type.">
          <Tips
            talk={talk}
            talkWords={talkWords}
            space={key('space')}
            modifier={commandModifierCap(settings?.commandModifier, platform)}
            doubleTap={settings?.handsFree.doubleTap ?? true}
            withSpace={settings?.handsFree.withSpace ?? true}
          />
        </Section>

        <Section
          title="Try it here"
          description="Say a sentence and change your mind halfway, like “at three, actually four”. FlowShip keeps only what you meant."
        >
          <TryIt talkWords={talkWords} />
        </Section>

        <Section title="Today">
          <Today rows={rows} />
        </Section>

        <Section title="Recent" actions={<LinkButton onClick={() => go('history')} className="text-[14px] leading-5">See all history</LinkButton>}>
          <Recent rows={rows} />
        </Section>
      </div>
    </Screen>
  );
}
