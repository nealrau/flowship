/*
 * /notch-preview (browser preview only): every state of the notch surface,
 * on the owner's 14-inch MacBook Pro screen (1512 points wide, a notch 185 by
 * 32) and on the same screen without a notch, each drawn at full width so the
 * shapes can be measured against the camera housing and the screen's edges.
 * The lines in the chat are samples for the preview; the app shows only what
 * Flow really said. /notch runs the live page on the mock bridge.
 */
import type { ReactNode } from 'react';
import { SAMPLE_NOTCH_SCREEN, SAMPLE_PLAIN_SCREEN, type NotchScreen } from '@/bridge/areas/ghost';
import { emptyFeed, type NotchFeed } from '@/components/notch/feed';
import { layoutFor, type NotchActivity } from '@/components/notch/geometry';
import { NotchView } from '@/components/notch/notch-view';
import { ghostRogueWarning } from '@/routes/main/agent/execution';
import { BrowserScreen } from './notch';

interface Case {
  name: string;
  activity: NotchActivity;
  open: boolean;
  feed: NotchFeed;
  warning?: string | null;
}

const working: NotchFeed = {
  ...emptyFeed,
  work: { active: true, mode: 'watch', since: 0, planId: 'preview' },
  label: 'Opening the Downloads folder',
  app: { app: 'Finder', appId: 'com.apple.finder' },
  planId: 'preview',
  chat: [
    { kind: 'you', key: 'y1', text: 'Put my screenshots in a folder' },
    { kind: 'flow', key: 'f1', text: "I'll make a Screenshots folder in Downloads and move your four screenshots into it." },
    { kind: 'step', key: 's1', text: 'List files in Downloads', status: 'done' },
    { kind: 'step', key: 's2', text: 'Opening the Downloads folder', status: 'running' },
  ],
};

const ghost: NotchFeed = {
  ...emptyFeed,
  work: { active: true, mode: 'ghost', since: 0, planId: 'preview', rogue: true },
  app: { app: 'Mail', appId: 'com.apple.mail' },
  wait: { active: true, app: 'Safari', appId: 'com.apple.Safari', planId: 'preview' },
  planId: 'preview',
};

const chat: NotchFeed = {
  ...emptyFeed,
  planId: 'done',
  chat: [
    { kind: 'you', key: 'y1', text: 'Play some Christmas music' },
    { kind: 'flow', key: 'f1', text: 'Playing a Christmas playlist in Music.' },
    { kind: 'done', key: 'd1', text: 'Done.', ok: true },
  ],
};

const CASES: Case[] = [
  { name: 'Idle', activity: 'idle', open: false, feed: emptyFeed },
  { name: 'Listening', activity: 'listening', open: false, feed: { ...emptyFeed, bubble: 'listening' } },
  { name: 'Speaking', activity: 'speaking', open: false, feed: { ...emptyFeed, speaking: true } },
  { name: 'Working', activity: 'working', open: false, feed: working },
  { name: 'Working, Ghost mode waits for an app', activity: 'working', open: false, feed: ghost },
  { name: 'Open, idle (the chat)', activity: 'idle', open: true, feed: chat },
  { name: 'Open, working', activity: 'working', open: true, feed: working },
  { name: 'Open, Ghost and Rogue', activity: 'working', open: true, feed: ghost, warning: ghostRogueWarning('ghost', 'rogue') },
];

function level(): number {
  const t = performance.now() / 1000;
  return Math.min(1, Math.abs(Math.sin(t * 7.3) * 0.5 + Math.sin(t * 3.1) * 0.35) + 0.08);
}

function Shot({ screen, c, variant }: { screen: NotchScreen; c: Case; variant: string }) {
  const layout = layoutFor(screen, { activity: c.activity, open: c.open });
  const compact = layoutFor(screen, { activity: c.activity === 'idle' ? 'listening' : c.activity, open: false });
  const panel = layoutFor(screen, { activity: c.activity, open: true });
  const noop = () => {};
  return (
    <figure className="flex flex-col gap-1" data-preview-case={`${variant}: ${c.name}`}>
      <figcaption className="px-4 font-pixel text-[13px] text-ink">
        {variant}: {c.name}
        <span className="ml-2 text-ink-muted">
          shape {layout.shape.width} by {layout.shape.height}, window {layout.frame.width} by {layout.frame.height} at x {layout.frame.x}
        </span>
      </figcaption>
      <BrowserScreen screen={screen} frame={layout.frame} label={`${variant}: ${c.name}`}>
        <NotchView
          layout={layout}
          box={{ width: layout.frame.width, height: layout.frame.height - layout.shape.top }}
          motion="none"
          compact={compact}
          panel={panel}
          feed={c.feed}
          activity={c.activity}
          open={c.open}
          micLevel={level}
          voiceLevel={level}
          warning={c.warning}
          onStop={noop}
          onUseNow={noop}
          onQuiet={noop}
          field={{ mode: c.feed.work.active ? 'note' : 'ask', draft: '', onDraft: noop, onDown: noop, onSubmit: noop, onKeyDown: noop, onBlur: noop }}
        />
      </BrowserScreen>
    </figure>
  );
}

function Group({ title, children }: { title: string; children: ReactNode }) {
  return (
    <section className="flex flex-col gap-6">
      <h2 className="px-4 font-display text-[22px] text-ink">{title}</h2>
      {children}
    </section>
  );
}

export function NotchPreview() {
  return (
    <main className="flex min-h-screen flex-col gap-10 bg-paper py-6" style={{ width: Math.max(SAMPLE_NOTCH_SCREEN.width, 1512) }}>
      <header className="flex flex-col gap-1 px-4">
        <h1 className="font-display text-[28px] text-ink">The notch</h1>
        <p className="text-[14px] text-ink-muted">Each state at full size on a 1512 point wide screen. The live page, on the mock bridge, is at /notch (add ?notch=plain for a screen without a notch).</p>
      </header>
      <Group title="On a Mac with a notch">
        {CASES.map((c) => (
          <Shot key={c.name} screen={SAMPLE_NOTCH_SCREEN} c={c} variant="Notch" />
        ))}
      </Group>
      <Group title="On a display without a notch">
        {CASES.map((c) => (
          <Shot key={c.name} screen={SAMPLE_PLAIN_SCREEN} c={c} variant="No notch" />
        ))}
      </Group>
    </main>
  );
}
