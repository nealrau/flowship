/*
 * Home, in three pages that each fit the window: Home (anything that stops
 * dictation from working, with a one-press fix each, and a box to try it
 * in), How to dictate, and Today (today's numbers and the last dictations).
 */
import { useCallback, useEffect, useId, useMemo, useRef, useState } from 'react';
import { Button } from '@ui/components/button';
import { Textarea } from '@ui/components/input';
import { DotLoader, DOT_FRAMES } from '@ui/components/dot-flow';
import { FrameLayer } from '@ui/components/pixel';
import { ModeBadge, type VoiceKind } from '@/components/voice-mode';
import { PixelIcon } from '@ui/icons/PixelIcon';
import { bridge, isNative } from '@/bridge';
import type { BubbleState, HistoryEntry, PermissionKind, PermissionState, PermissionStatus } from '@/bridge/types';
import { greeting, msUntilNextGreeting } from '@/lib/greetings';
import { useDictationLive, useHistory } from '@/lib/use-bridge';
import { brand } from './brand';
import { useMain } from './context';
import {
  agentModifierCap,
  appKindLabel,
  commandModifierCap,
  describeMinutes,
  editLabel,
  formatAgo,
  formatDuration,
  key,
  plural,
  pushKeyCaps,
  pushKeyWords,
  todayStats,
  uniqueEdits,
  TYPING_WPM,
  type KeySpec,
} from './format';
import { Keys, LinkButton, Panel, Rule, Screen, ScreenHeader, Stat } from './kit';
import { PagePanel, PageTabs, useFitCount } from './pages';
import { pagesOf } from './routes';
import { RunsWhere } from './runs-where';
import { PlanMark } from './account/plan-mark';
import { StreakPage } from './streak';
import { LearnNudge } from './context-screen';

/* ------------------------------------------------------------ permissions */

/** Live permission status: the bridge's events, a fresh read when the window comes back, and the answer of a fix. */
function useLivePermissions(): [PermissionStatus | null, (next?: PermissionStatus) => void] {
  const [status, setStatus] = useState<PermissionStatus | null>(null);
  const refresh = useCallback((next?: PermissionStatus) => {
    if (next) {
      setStatus(next);
      return;
    }
    bridge.system
      .permissions()
      .then(setStatus)
      .catch(() => {});
  }, []);
  useEffect(() => {
    refresh();
    const off = bridge.on('permissions', setStatus);
    const onFocus = () => refresh();
    window.addEventListener('focus', onFocus);
    return () => {
      off();
      window.removeEventListener('focus', onFocus);
    };
  }, [refresh]);
  return [status, refresh];
}

/* ------------------------------------------------------------ get set up */

interface Issue {
  id: string;
  title: string;
  /** Why it matters, or the one switch to flip. */
  line: string;
  action: string;
  fix: () => Promise<unknown>;
  /** Offered only after the fix did not work. */
  fallback?: { line: string; label: string; run: () => Promise<unknown> };
}

const GLOBE_DOES: Record<string, string> = {
  emoji: 'opens the emoji picker',
  'input-source': 'switches the keyboard language',
  dictation: 'starts Apple Dictation',
};

const PANE_NAME: Record<PermissionKind, string> = {
  microphone: 'Microphone',
  accessibility: 'Accessibility',
  inputMonitoring: 'Input Monitoring',
  automation: 'Automation',
  screenRecording: 'Screen Recording',
  contacts: 'Contacts',
  fullDiskAccess: 'Full Disk Access',
};

function permissionIssue(kind: PermissionKind, state: PermissionState, why: string, windows: boolean): Issue {
  const title = PANE_NAME[kind];
  // The first time, the system's own prompt asks; after a no, only the switch in Settings can.
  if (state === 'not-determined') return { id: kind, title, line: why, action: 'Allow', fix: () => bridge.system.requestPermission(kind) };
  return {
    id: kind,
    title,
    line: windows ? `Turn on ${title} for ${brand.name} in Windows Settings.` : `Turn on ${brand.name} in the ${title} list.`,
    action: 'Open Settings',
    fix: () => bridge.system.openSettingsPane(kind),
  };
}

function findIssues(p: PermissionStatus | null, pushKey: string | undefined, platform: string | undefined, onFixed: (next: PermissionStatus) => void): Issue[] {
  if (!p) return [];
  const windows = platform === 'windows';
  const issues: Issue[] = [];
  if (p.microphone !== 'granted') issues.push(permissionIssue('microphone', p.microphone, `So ${brand.name} can hear you.`, windows));
  if (!windows && p.accessibility !== 'granted') issues.push(permissionIssue('accessibility', p.accessibility, `So ${brand.name} can type into other apps.`, windows));
  if (!windows && p.screenRecording !== 'granted') issues.push(permissionIssue('screenRecording', p.screenRecording, `So ${brand.assistantName} can see the window you ask about.`, windows));
  const globe = GLOBE_DOES[p.globeKeyAction];
  if (!windows && (pushKey ?? 'fn') === 'fn' && globe) {
    issues.push({
      id: 'globe',
      title: 'Globe key',
      line: `Your fn key ${globe}.`,
      action: 'Fix it',
      fix: async () => {
        const next = await bridge.system.fixGlobeKey();
        onFixed(next);
        if (next.globeKeyAction !== 'do-nothing') throw new Error('The Globe key setting did not change.');
      },
      fallback: { line: 'Set “Press Globe key to” to Do Nothing.', label: 'Open Keyboard settings', run: () => bridge.system.openSettingsPane('keyboard') },
    });
  }
  return issues;
}

function IssueRow({ issue, first }: { issue: Issue; first: boolean }) {
  const [busy, setBusy] = useState(false);
  const [failed, setFailed] = useState(false);
  const titleId = useId();
  return (
    <li className="flex flex-col">
      {!first && <Rule />}
      <div className="flex flex-col gap-1.5 py-2">
        <div className="flex flex-wrap items-center justify-between gap-x-4 gap-y-2">
          <p className="min-w-[12rem] flex-1 text-[14px] leading-5 text-ink-muted">
            <span id={titleId} className="mr-2 font-pixel text-px-1 text-ink">
              {issue.title}
            </span>
            {issue.line}
          </p>
          <Button
            size="sm"
            variant="primary"
            aria-describedby={titleId}
            loading={busy}
            onClick={async () => {
              setBusy(true);
              setFailed(false);
              try {
                await issue.fix();
              } catch {
                setFailed(true);
              } finally {
                setBusy(false);
              }
            }}
          >
            {issue.action}
          </Button>
        </div>
        {failed && issue.fallback && (
          <p role="alert" className="flex flex-wrap items-baseline gap-x-2 text-[13px] leading-5 text-ink">
            <span className="bg-mark px-1 text-on-mark">That did not work.</span>
            <span className="text-ink-muted">{issue.fallback.line}</span>
            <LinkButton onClick={() => void issue.fallback?.run()}>{issue.fallback.label}</LinkButton>
          </p>
        )}
      </div>
    </li>
  );
}

const COUNT_WORDS: Record<number, string> = { 2: 'Two', 3: 'Three', 4: 'Four' };

function GetSetUp({ issues }: { issues: Issue[] }) {
  const headingId = useId();
  const count = issues.length;
  return (
    <section aria-labelledby={headingId} className="relative isolate flex flex-col py-1.5 pr-4 pl-6">
      <FrameLayer lg />
      <span aria-hidden className="absolute top-[2px] bottom-[2px] left-[2px] w-1 bg-mark" />
      <h2 id={headingId} className="flex items-center gap-2 py-1 font-pixel text-px-1 text-ink">
        <PixelIcon name="warning" className="shrink-0" />
        <span className="bg-mark px-1 text-on-mark [box-decoration-break:clone] [-webkit-box-decoration-break:clone]">
          {count === 1 ? 'One thing stops' : `${COUNT_WORDS[count] ?? count} things stop`} {brand.name} from typing
        </span>
      </h2>
      <ul className="flex flex-col pl-6">
        {issues.map((issue, i) => (
          <IssueRow key={issue.id} issue={issue} first={i === 0} />
        ))}
      </ul>
    </section>
  );
}

/* ------------------------------------------------------------ how to */

function Tips({
  talk,
  talkWords,
  space,
  modifier,
  agent,
  wakeWord,
  doubleTap,
  withSpace,
}: {
  talk: KeySpec[];
  talkWords: string;
  space: KeySpec;
  modifier: KeySpec | null;
  agent: KeySpec | null;
  wakeWord: string;
  doubleTap: boolean;
  withSpace: boolean;
}) {
  const rows: { keys: KeySpec[]; text: string; kind?: VoiceKind }[] = [{ keys: talk, text: 'Hold to talk. Let go, and your words appear where the cursor is.', kind: 'dictation' }];
  if (doubleTap || withSpace) {
    const how = doubleTap && withSpace ? `Press both together, or double-tap ${talkWords}.` : withSpace ? 'Press both together.' : `Double-tap ${talkWords}.`;
    rows.push({ keys: withSpace ? [...talk, space] : [...talk, ...talk], text: `Hands-free, for longer thoughts. ${how} Tap ${talkWords} again when you are done.`, kind: 'dictation' });
  }
  if (agent) rows.push({ keys: [...talk, agent], text: `Agent mode. Hold both and say what Flow should do. While you dictate, saying “${wakeWord}” switches to it too.`, kind: 'flow' });
  rows.push({ keys: [key('esc')], text: 'Cancel while you talk. Nothing gets typed.' });
  if (modifier) rows.push({ keys: [...talk, modifier], text: 'Edit selected text by voice. Select it, hold both, and say something like “make this shorter”.', kind: 'editing' });
  return (
    <Panel tone="quiet" className="px-4 py-1">
      <dl className="grid grid-cols-[max-content_1fr] items-start gap-x-5">
        {rows.map((row, i) => (
          <div key={i} className="contents">
            <dt className={i > 0 ? 'flex flex-col gap-1.5 border-t border-dotted border-rule py-3' : 'flex flex-col gap-1.5 py-3'}>
              <Keys keys={row.keys} />
              {row.kind && <ModeBadge kind={row.kind} />}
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

/** compact: while there are things to fix, the box keeps to one line and drops its example. */
function TryIt({ talkWords, compact = false }: { talkWords: string; compact?: boolean }) {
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
  const headingId = useId();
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
    <section aria-labelledby={headingId} className={compact ? 'flex flex-col gap-2' : 'flex flex-col gap-2.5'}>
      <div className="flex flex-col gap-1">
        <h2 id={headingId} className="font-display text-disp-1 text-ink">
          Try it here
        </h2>
        {!compact && <p className="text-[14px] leading-5 text-ink-muted">Change your mind halfway, like “at three, actually four”.</p>}
      </div>
      <Panel className="flex flex-col gap-3 p-3">
        <Textarea
          ref={textareaRef}
          aria-labelledby={headingId}
          aria-describedby={hintId}
          value={text}
          onChange={(event) => setText(event.target.value)}
          autoGrow
          rows={compact ? 1 : 2}
          maxRows={4}
          placeholder={isNative ? `Hold ${talkWords} and say a sentence.` : 'Hold the button and say a sentence.'}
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
          {isNative ? 'Esc cancels.' : 'Pretend microphone: hold ` in place of fn. Esc cancels.'}
        </p>
      </Panel>

      {last && (
        <dl className="flex flex-col gap-1 px-1 text-[14px] leading-5">
          <div className="flex min-w-0 gap-2">
            <dt className="shrink-0 font-pixel text-px-1 leading-5 text-ink-muted">You said</dt>
            <dd className={compact ? 'line-clamp-1 min-w-0 text-ink-muted' : 'line-clamp-2 min-w-0 text-ink-muted'}>“{last.raw}”</dd>
          </div>
          {!compact && edits.length > 0 && (
            <div className="flex min-w-0 gap-2">
              <dt className="shrink-0 font-pixel text-px-1 leading-5 text-ink-muted">Changed</dt>
              <dd className="min-w-0 text-ink">{edits.map((edit) => editLabel(edit)).join(', ')}</dd>
            </div>
          )}
        </dl>
      )}
    </section>
  );
}

/* ------------------------------------------------------------ today */

function Today({ rows }: { rows: readonly HistoryEntry[] }) {
  const stats = useMemo(() => todayStats(rows), [rows]);
  if (stats.count === 0) {
    return <p className="text-[14px] leading-6 text-ink-muted">Nothing yet today.</p>;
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
        {describeMinutes(stats.savedMinutes).replace(/^./, (c) => c.toUpperCase())} saved against typing {plural(stats.words, 'word')} at {TYPING_WPM} words per minute.
        You spent {formatDuration(stats.speakingMs)} talking.
      </p>
    </div>
  );
}

/** One recent dictation: the app, when, and at most two lines of text. */
const RECENT_ROW = 84;

function Recent({ rows }: { rows: readonly HistoryEntry[] }) {
  const { go } = useMain();
  const listRef = useRef<HTMLUListElement | null>(null);
  const fit = useFitCount(listRef, { row: RECENT_ROW, reserve: 28, min: 1, max: 8 });
  const recent = rows.filter((r) => r.mode === 'dictation' || r.mode === 'command').slice(0, fit);
  // The list stays mounted while empty, so its place on the page is measured from the start.
  return (
    <>
      {recent.length === 0 && <p className="text-[14px] leading-6 text-ink-muted">No dictations yet.</p>}
      <ul ref={listRef} className="flex flex-col">
        {recent.map((entry, i) => {
          const kind = appKindLabel(entry.appKind);
          return (
            <li key={entry.id}>
              {i > 0 && <Rule />}
              <button
                type="button"
                onClick={() => go('history', { entryId: entry.id })}
                className="group/recent relative isolate flex w-full cursor-pointer flex-col gap-1.5 px-3 py-2.5 text-left"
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
    </>
  );
}

/* ------------------------------------------------------------ screen */

/** The greeting for now, refreshed when the part of the day changes. */
function useGreeting(name: string): string {
  const [now, setNow] = useState(() => new Date());
  useEffect(() => {
    const id = window.setTimeout(() => setNow(new Date()), msUntilNextGreeting(now));
    return () => window.clearTimeout(id);
  }, [now]);
  return greeting(name, now);
}

const PAGE_TITLE: Record<string, string> = { how: 'How to dictate', today: 'Today', streak: 'Streak' };

export function HomeScreen({ page }: { page?: string } = {}) {
  const { settings, system, go, takeRequest, requestToken } = useMain();
  const [permissions, setPermissions] = useLivePermissions();
  const { rows } = useHistory('');
  const platform = system?.platform;
  const talk = pushKeyCaps(settings?.pushKey, platform);
  const talkWords = pushKeyWords(settings?.pushKey, platform);
  // A saved key the keychain did not give back (a Deny, a lost item) needs attention (idea 2).
  const [keyProblems, setKeyProblems] = useState<string[]>([]);
  useEffect(() => {
    void bridge.privacy.keyProblems().then(setKeyProblems).catch(() => {});
  }, []);
  const issues = [
    ...findIssues(permissions, settings?.pushKey, platform, setPermissions),
    ...keyProblems.map((provider) => ({
      id: `key-${provider}`,
      title: 'An API key',
      line: `Your ${provider} key is saved, but the keychain did not give it back. Add it again in Code.`,
      action: 'Open Code',
      fix: async () => go('code'),
    })),
  ];
  const hello = useGreeting(settings?.displayName ?? '');
  const pages = pagesOf('home');
  const current = pages.some((p) => p.id === page) ? (page as string) : 'start';
  // Without the microphone nothing can be heard, so the practice box waits until it is on.
  const canHear = !permissions || permissions.microphone === 'granted';

  // "Start dictation" while the box is not there: drop the request, so it does not fire later on its own.
  useEffect(() => {
    if (current === 'start' && !canHear) takeRequest('home');
  }, [current, canHear, requestToken, takeRequest]);

  return (
    <Screen>
      <ScreenHeader title={PAGE_TITLE[current] ?? hello} marker={<PlanMark show={!PAGE_TITLE[current]}><RunsWhere where="local" /></PlanMark>} className="pb-3" />
      <div data-page-root className="flex flex-col gap-4">
        <PageTabs view="home" pages={pages} current={current} label="Home pages" idBase="home" />
        <PagePanel idBase="home" page={current} className="gap-5">
          {current === 'start' && (
            <>
              {issues.length > 0 && <GetSetUp issues={issues} />}
              <LearnNudge />
              {canHear ? (
                <TryIt talkWords={talkWords} compact={issues.length > 0} />
              ) : (
                <p className="text-[14px] leading-5 text-ink-muted">Try dictating here once Microphone is on.</p>
              )}
            </>
          )}
          {current === 'how' && (
            <Tips
              talk={talk}
              talkWords={talkWords}
              space={key('space')}
              modifier={commandModifierCap(settings?.commandModifier, platform)}
              agent={agentModifierCap(settings?.commandModifier, platform)}
              wakeWord={settings?.wakeWord || 'Hey Flow'}
              doubleTap={settings?.handsFree.doubleTap ?? true}
              withSpace={settings?.handsFree.withSpace ?? true}
            />
          )}
          {current === 'streak' && <StreakPage />}
          {current === 'today' && (
            <>
              <Today rows={rows} />
              <section aria-labelledby="home-recent" className="flex flex-col gap-2">
                <div className="flex flex-wrap items-baseline justify-between gap-x-4 gap-y-1">
                  <h2 id="home-recent" className="font-display text-disp-1 text-ink">
                    Recent
                  </h2>
                  <LinkButton onClick={() => go('history', { focus: true })} className="text-[14px] leading-5">
                    See all history
                  </LinkButton>
                </div>
                <Recent rows={rows} />
              </section>
            </>
          )}
        </PagePanel>
      </div>
    </Screen>
  );
}
