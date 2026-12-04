/*
 * Getting to know you (decision D77). Right after the speech model is in place, Flow talks
 * with the user: the orb on the left, a pixel comic speech bubble with Flow's line, and the
 * user's reply in a bubble of their own. Six short questions, one at a time, answered by
 * holding the talk key or by typing, each one skippable. Every answer turns into something
 * real at once (the name Flow greets you by, dictionary words, app tones, a sign-off snippet,
 * cleanup that fits how you talk), Flow says back what it took from it, and the summary at the
 * end lists everything with a Remove button. Nothing here leaves the Mac.
 *
 * Flow's lines appear at speaking pace (the FlowSays reveal) and are spoken aloud when spoken
 * replies are on and a natural voice is available (D75); otherwise they are read on screen.
 */
import { useEffect, useMemo, useRef, useState, type ReactElement } from 'react';
import { VoiceOrb, type VoiceOrbState } from '@ui/components/orb/voice-orb';
import { Button } from '@ui/components/button';
import { Textarea } from '@ui/components/input';
import { FrameLayer } from '@ui/components/pixel';
import { cn } from '@ui/components/cn';
import { bridge } from '@/bridge';
import type { Settings } from '@/bridge/types';
import { useOnboarding } from './context';
import { textKey, toUnits, useReveal, type SpeechPart } from './flow-says';
import { PushKeycaps } from './kit';
import { TalkControls } from './talk-controls';
import { FLOW, effectivePushKey, pushKeyWords } from './steps';
import { appTones, firstName, names, sayList, speechTraits, terms, type LearnedItem } from './chat-learn';

type QuestionId = 'name' | 'people' | 'words' | 'apps' | 'signoff' | 'talk';

const QUESTIONS: readonly { id: QuestionId; ask: (name: string) => string; example: string }[] = [
  { id: 'name', ask: () => 'First things first: what should I call you?', example: 'Sam' },
  { id: 'people', ask: () => "Who do you write to most? Say a few names and I'll spell them your way.", example: 'Ashlee, Priya, and my manager Siobhan' },
  {
    id: 'words',
    ask: (n) => `What do you work on${n ? `, ${n}` : ''}? Toss me any words I might trip on: products, places, jargon.`,
    example: "I'm a nurse. Words like metoprolol and telemetry",
  },
  { id: 'apps', ask: () => 'Where will you talk to me most? Email, work chat, texts, notes, or AI apps?', example: 'Mostly Slack and email' },
  { id: 'signoff', ask: () => 'How do you usually sign off a message?', example: 'Thanks so much, Sam' },
  {
    id: 'talk',
    ask: () => "Last one. Tell me about your day for ten seconds, any way you like. I'm listening to how you talk, not what you say.",
    example: 'Hold the key and just talk',
  },
];

/** What Flow says back after a skip, a little different each time. */
const SKIPS = ["No problem, let's keep going.", 'Fair enough.', 'All good, skipping that one.'];

interface Outcome {
  reaction: string;
  learned: LearnedItem[];
}

const key = (kind: string, value: string) => `${kind}:${value.toLowerCase()}`;

/** Turns one answer into real settings, dictionary words, or snippets, and Flow's reply. */
async function apply(
  id: QuestionId,
  answer: string,
  heard: { raw: string; durationMs: number } | null,
  settings: Settings | null,
  updateSettings: (patch: Partial<Settings>) => Promise<void>,
  accountName: string | null,
): Promise<Outcome> {
  switch (id) {
    case 'name': {
      const name = firstName(answer, accountName);
      if (!name) return { reaction: SKIPS[0] ?? '', learned: [] };
      await updateSettings({ displayName: name });
      return {
        reaction: `Nice to meet you, ${name}.`,
        learned: [{ key: key('name', name), kind: 'name', label: 'Your name', detail: name, previous: settings?.displayName ?? '' }],
      };
    }
    case 'people':
    case 'words': {
      const found = id === 'people' ? names(answer).map((term) => ({ term, heardAs: undefined as string | undefined })) : terms(answer);
      const learned: LearnedItem[] = [];
      for (const { term, heardAs } of found) {
        const entry = await bridge.dictionary.upsert(heardAs ? { term, heardAs, source: 'manual' } : { term, source: 'manual' });
        const detail = heardAs ? `${term} (heard as ${heardAs})` : term;
        learned.push({ key: key('dictionary', term), kind: 'dictionary', label: id === 'people' ? 'A name' : 'A word', detail, id: entry.id });
      }
      const said = found.map((f) => f.term);
      if (found.length === 0) return { reaction: 'Noted.', learned };
      return {
        reaction: id === 'people' ? `Got it. I'll spell ${sayList(said)} just like that.` : `${sayList(said)}. They're in your dictionary now.`,
        learned,
      };
    }
    case 'apps': {
      const tones = appTones(answer);
      const styleKeys = Object.keys(tones.styles);
      if (styleKeys.length === 0 && !tones.aiChat) return { reaction: "I'll match the tone to each app as you go.", learned: [] };
      const previous: Record<string, unknown> = { styles: settings?.styles };
      const patch: Partial<Settings> = {};
      if (settings && styleKeys.length > 0) patch.styles = { ...settings.styles, ...tones.styles };
      if (tones.aiChat) {
        previous.smartMode = settings?.smartMode;
        previous.promptMode = settings?.promptMode;
        patch.smartMode = true;
        patch.promptMode = true;
      }
      await updateSettings(patch);
      return {
        reaction: `Then I'll keep ${sayList(tones.summary)}.`,
        learned: [{ key: 'settings:apps', kind: 'settings', label: 'Tone by app', detail: tones.summary.join(', '), previous }],
      };
    }
    case 'signoff': {
      const expansion = answer.trim().replace(/^["']|["']$/g, '');
      if (!expansion) return { reaction: SKIPS[1] ?? '', learned: [] };
      const snippet = await bridge.snippets.upsert({ trigger: 'sign off', expansion });
      return {
        reaction: `Say "sign off" anytime and I'll write that out.`,
        learned: [{ key: 'snippet:sign off', kind: 'snippet', label: 'Snippet "sign off"', detail: expansion, id: snippet.id }],
      };
    }
    case 'talk': {
      if (!heard) return { reaction: "Thanks. Next time, say it out loud and I'll learn your pace.", learned: [] };
      const traits = speechTraits(heard);
      // Medium for everyone (D80): Flow's own model fixes grammar and punctuation; the ums only change what Flow says.
      const cleanup = 'medium';
      const ums = traits.fillersPer100 >= 3;
      const previous: Record<string, unknown> = { cleanup: settings?.cleanup, spokenFormatting: settings?.spokenFormatting };
      await updateSettings({ cleanup, ...(traits.spokenPunctuation ? { spokenFormatting: true } : {}) });
      const pace = traits.wordsPerMinute > 0 ? `About ${traits.wordsPerMinute} words a minute` : 'Got your pace';
      return {
        reaction: `${pace}${ums ? ', with a few ums in there' : ''}. I'll ${ums ? 'tidy those up and fix the punctuation for you' : 'keep your wording and fix the punctuation'}.`,
        learned: [
          {
            key: 'settings:talk',
            kind: 'settings',
            label: 'How you talk',
            detail: `${traits.wordsPerMinute} words a minute, cleanup ${cleanup}${traits.spokenPunctuation ? ', spoken punctuation on' : ''}`,
            previous,
          },
        ],
      };
    }
  }
}

/** Undoes one learned item. */
async function forget(item: LearnedItem, updateSettings: (patch: Partial<Settings>) => Promise<void>) {
  if (item.kind === 'dictionary') await bridge.dictionary.remove(item.id);
  else if (item.kind === 'snippet') await bridge.snippets.remove(item.id);
  else if (item.kind === 'name') await updateSettings({ displayName: item.previous });
  else {
    const restore = Object.fromEntries(Object.entries(item.previous).filter(([, v]) => v !== undefined));
    if (Object.keys(restore).length > 0) await updateSettings(restore as Partial<Settings>);
  }
}

/** The comic bubble's stepped tail, pointing left at the orb; drawn in whole pixels. */
function BubbleTail() {
  const rows = ['.....o', '....of', '...off', '..offf', '.offff', 'oooooo'];
  return (
    <svg aria-hidden viewBox="0 0 6 6" width={12} height={12} shapeRendering="crispEdges" className="absolute -left-[10px] top-7">
      {rows.flatMap((row, y) =>
        [...row].map((c, x) =>
          c === '.' ? null : <rect key={`${x}-${y}`} x={x} y={y} width={1} height={1} fill={c === 'o' ? 'var(--ink)' : 'var(--paper-raised)'} />,
        ),
      )}
    </svg>
  );
}

/** Flow's line, revealed at speaking pace inside the comic bubble. */
function ComicBubble({ id, say, srText, onDone }: { id: string; say: readonly SpeechPart[]; srText: string; onDone?: () => void }) {
  const { reduced } = useOnboarding();
  const k = `chat:${id}:${textKey(say)}`;
  const units = useMemo(() => toUnits(say), [k]); // eslint-disable-line react-hooks/exhaustive-deps
  const shown = useReveal(units, k, reduced);
  const done = shown >= units.length;
  const doneRef = useRef(onDone);
  doneRef.current = onDone;
  useEffect(() => {
    if (done) doneRef.current?.();
  }, [done, k]);
  return (
    <div className="relative isolate min-w-0 flex-1 px-5 py-4">
      <FrameLayer lg shadow className="[--frame-fill:var(--paper-raised)]" />
      <BubbleTail />
      <p className="font-display text-disp-1 text-ink" aria-live="polite">
        <span aria-hidden>
          {units.map((unit, i) => (
            <span key={i} className={cn(i >= shown && 'invisible')}>
              {unit.node}
            </span>
          ))}
        </span>
        <span className="sr-only">{srText}</span>
      </p>
    </div>
  );
}

function plain(say: readonly SpeechPart[], keyWords: string): string {
  return say.map((p) => (typeof p === 'string' ? p : keyWords)).join('');
}

export function ChatStep() {
  const { memory, remember, settings, updateSettings, platform, practice, reduced, goTo, headingRef, announce, info } = useOnboarding();
  const chat = memory.chat;
  const pushKey = effectivePushKey(settings, platform);
  const keyWords = pushKeyWords(pushKey);
  const [busy, setBusy] = useState(false);
  const [revealed, setRevealed] = useState(false);
  const answerRef = useRef<HTMLTextAreaElement | null>(null);
  const name = settings?.displayName ?? '';
  const question = QUESTIONS[chat.index];

  const say: SpeechPart[] = (() => {
    if (chat.phase === 'intro')
      return [
        `Hi, I'm ${FLOW}. Before you start, can I learn a little about how you talk? Six quick questions, about two minutes. Hold `,
        <PushKeycaps key="k" pushKey={pushKey} size="sm" /> as ReactElement,
        ' to answer, or just type.',
      ];
    if (chat.phase === 'react') return [chat.reaction];
    if (chat.phase === 'summary')
      return [chat.learned.length > 0 ? `Here's what I picked up${name ? `, ${name}` : ''}. Remove anything that's off.` : `All set${name ? `, ${name}` : ''}. You can teach me more anytime in Settings.`];
    return [question?.ask(name) ?? ''];
  })();
  const lineId = `${chat.phase}-${chat.index}`;

  // Speak each new line when spoken replies are on; the app picks a natural voice or stays silent (D75).
  const spoken = plain(say, keyWords);
  // The line being spoken now has finished (or nothing is being spoken), so the next may start.
  const [voiceDone, setVoiceDone] = useState(true);
  useEffect(() => {
    setRevealed(false);
    if (!settings?.speakReplies || !spoken) {
      setVoiceDone(true);
      return;
    }
    setVoiceDone(false);
    void bridge.voice.speak(spoken, { id: 'onboarding' }).catch(() => setVoiceDone(true));
  }, [lineId]); // eslint-disable-line react-hooks/exhaustive-deps
  useEffect(() => bridge.on('speech', (s) => s.id === 'onboarding' && s.state !== 'speaking' && setVoiceDone(true)), []);
  useEffect(() => () => void bridge.voice.stop().catch(() => {}), []);

  // After a reaction has been read and said in full, move on (never cut Flow off mid-sentence).
  useEffect(() => {
    if (chat.phase !== 'react' || !revealed || !voiceDone) return;
    const id = window.setTimeout(
      () => {
        const next = chat.index + 1;
        remember('chat', next < QUESTIONS.length ? { phase: 'ask', index: next, answer: '', heard: null } : { phase: 'summary', answer: '', heard: null });
      },
      reduced ? 500 : 600,
    );
    return () => window.clearTimeout(id);
  }, [chat.phase, chat.index, revealed, voiceDone, reduced, remember]);

  // Keep the reply box ready for the talk key: dictation types into the focused field.
  useEffect(() => {
    if (chat.phase === 'ask') answerRef.current?.focus();
  }, [chat.phase, chat.index]);

  const submit = async (skip = false) => {
    if (!question || busy) return;
    const answer = skip ? '' : chat.answer.trim();
    setBusy(true);
    try {
      const outcome = answer
        ? await apply(question.id, answer, chat.heard, settings, updateSettings, info?.fullName ?? null)
        : { reaction: SKIPS[chat.index % SKIPS.length] ?? 'Okay.', learned: [] };
      const learned = [...chat.learned.filter((l) => !outcome.learned.some((n) => n.key === l.key)), ...outcome.learned];
      const reaction = outcome.reaction.charAt(0).toUpperCase() + outcome.reaction.slice(1);
      remember('chat', { phase: 'react', reaction, learned });
      announce(reaction);
    } catch {
      remember('chat', { phase: 'react', reaction: "Hmm, I couldn't save that one. Let's keep going.", learned: chat.learned });
    } finally {
      setBusy(false);
    }
  };

  const remove = async (item: LearnedItem) => {
    try {
      await forget(item, updateSettings);
      remember('chat', { learned: chat.learned.filter((l) => l.key !== item.key) });
      announce(`Removed ${item.detail}.`);
    } catch {
      announce(`Couldn't remove ${item.detail}. Try again in Settings.`);
    }
  };

  let orb: VoiceOrbState = 'idle';
  if (practice.recording) orb = 'listen';
  else if (practice.processing || busy) orb = reduced ? 'idle' : 'think';
  else if (!revealed && !reduced) orb = 'speak';

  return (
    <div className="flex flex-col gap-6">
      <h1 ref={headingRef} tabIndex={-1} className="sr-only">
        Getting to know you
      </h1>
      <div className="flex items-start gap-5">
        <VoiceOrb
          shape="drop"
          state={orb}
          getLevel={orb === 'listen' ? practice.getLevel : undefined}
          grid={24}
          scale={4}
          label={orb === 'listen' ? `${FLOW} is listening` : orb === 'think' ? `${FLOW} is thinking` : FLOW}
          className="shrink-0"
        />
        <ComicBubble id={lineId} say={say} srText={spoken} onDone={() => setRevealed(true)} />
      </div>

      {chat.phase !== 'intro' && chat.phase !== 'summary' && (
        <div className="flex items-center gap-1.5 self-end" role="img" aria-label={`Question ${Math.min(chat.index + 1, QUESTIONS.length)} of ${QUESTIONS.length}`}>
          {QUESTIONS.map((q, i) => (
            <span key={q.id} className={cn('block size-2.5', i < chat.index || (i === chat.index && chat.phase === 'react') ? 'bg-ink' : '[box-shadow:inset_0_0_0_2px_var(--rule)]')} />
          ))}
        </div>
      )}

      {chat.phase === 'intro' && (
        <div className="flex flex-wrap items-center justify-end gap-3">
          <Button variant="ghost" onClick={() => goTo('modes')}>
            Maybe later
          </Button>
          <Button variant="primary" onClick={() => remember('chat', { phase: 'ask', index: 0 })}>
            Sure, ask away
          </Button>
        </div>
      )}

      {chat.phase === 'ask' && question && (
        <div className="flex flex-col gap-3">
          <div className="relative isolate ml-auto w-full max-w-[36rem] px-4 py-3">
            <FrameLayer className="[--frame-color:var(--rule)] [--frame-fill:var(--paper)]" />
            <Textarea
              ref={answerRef}
              value={chat.answer}
              rows={2}
              aria-label="Your answer"
              placeholder={`Hold ${keyWords} and talk, or type. For example: ${question.example}`}
              onChange={(event) => remember('chat', { answer: event.target.value })}
              onKeyDown={(event) => {
                if (event.key === 'Enter' && !event.shiftKey) {
                  event.preventDefault();
                  void submit();
                }
              }}
              className="border-0 bg-transparent"
            />
          </div>
          <div className="flex flex-wrap items-start gap-3">
            <TalkControls className="min-w-0 flex-1" />
            <Button variant={chat.answer.trim() ? 'primary' : 'secondary'} onClick={() => void submit()} loading={busy} className="shrink-0">
              {chat.answer.trim() ? 'Next' : 'Skip'}
            </Button>
          </div>
        </div>
      )}

      {chat.phase === 'summary' && (
        <div className="flex flex-col gap-4">
          {chat.learned.length > 0 && (
            <ul className="relative isolate flex flex-col px-4 py-2">
              <FrameLayer className="[--frame-color:var(--rule)]" />
              {chat.learned.map((item, i) => (
                <li key={item.key} className={cn('flex items-center gap-3 py-2.5', i > 0 && 'border-t border-dotted border-rule')}>
                  <span className="w-36 shrink-0 font-pixel text-px-1 text-ink-muted">{item.label}</span>
                  <span className="min-w-0 flex-1 truncate text-[15px] leading-6 text-ink">{item.detail}</span>
                  <Button size="sm" variant="ghost" onClick={() => void remove(item)} aria-label={`Remove ${item.detail}`}>
                    Remove
                  </Button>
                </li>
              ))}
            </ul>
          )}
          <div className="flex flex-wrap items-center justify-end gap-3">
            <Button variant="ghost" onClick={() => remember('chat', { phase: 'ask', index: 0, answer: '', heard: null })}>
              Start over
            </Button>
            <Button variant="primary" onClick={() => goTo('modes')}>
              Looks right
            </Button>
          </div>
        </div>
      )}
    </div>
  );
}
