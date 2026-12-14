/*
 * The last step, Ready: the shortcuts on one card, an honest summary of anything
 * still missing with a way back to fix it, and where FlowShip lives from now
 * on. The footer's Open FlowShip finishes onboarding.
 */
import type { ReactNode } from 'react';
import { Button } from '@ui/components/button';
import { Keycap } from '@ui/components/keycap';
import { PixelIcon } from '@ui/icons/PixelIcon';
import { useOnboarding } from './context';
import { FlowSays } from './flow-says';
import { Card, PushKeycaps, Tick } from './kit';
import { APP, chosenSpeechModel, effectivePushKey, keyOk, permissionsOk, pushKeyWords, speechOk, stepTitle, type StepId } from './steps';

function Plus() {
  return (
    <span aria-hidden className="font-pixel text-px-1 text-ink-muted">
      +
    </span>
  );
}

export function ReadyStep() {
  const { settings, permissions, models, platform, goTo } = useOnboarding();
  const windows = platform === 'windows';
  const pushKey = effectivePushKey(settings, platform);
  const words = pushKeyWords(pushKey);
  const key = <PushKeycaps pushKey={pushKey} size="sm" />;
  const handsFree = settings?.handsFree ?? { doubleTap: true, withSpace: true };
  const command = settings?.commandModifier ?? (windows ? 'control' : 'option');
  const altKey = (
    <Keycap size="sm">
      <span aria-hidden>Alt</span>
      <span className="sr-only">Alt</span>
    </Keycap>
  );
  const commandKey = windows ? altKey : <Keycap k={command === 'control' ? 'control' : 'option'} size="sm" />;
  // fn + Control is Agent mode, unless voice edits use Control (Step 1).
  const agentKey = command === 'control' ? null : windows ? altKey : <Keycap k="control" size="sm" />;

  const shortcuts: { keys: ReactNode; text: string }[] = [
    { keys: key, text: 'Hold to talk. Let go and I type it where your cursor is.' },
  ];
  if (handsFree.doubleTap)
    shortcuts.push({
      keys: (
        <span className="flex items-center gap-1">
          {key}
          {key}
        </span>
      ),
      text: 'Double-tap for hands-free. Tap once more to finish.',
    });
  if (handsFree.withSpace)
    shortcuts.push({
      keys: (
        <span className="flex items-center gap-1">
          {key}
          <Plus />
          <Keycap k="space" size="sm" />
        </span>
      ),
      text: 'Add Space while holding to go hands-free.',
    });
  if (agentKey)
    shortcuts.push({
      keys: (
        <span className="flex items-center gap-1">
          {key}
          <Plus />
          {agentKey}
        </span>
      ),
      text: `Agent mode: say what Flow should do. Or say "${settings?.wakeWord || 'Hey Flow'}" while you dictate.`,
    });
  if (command !== 'off')
    shortcuts.push({
      keys: (
        <span className="flex items-center gap-1">
          {key}
          <Plus />
          {commandKey}
        </span>
      ),
      text: 'Select some text first, then say how to change it, like "make this more formal".',
    });
  shortcuts.push({ keys: <Keycap k="esc" size="sm" />, text: 'Cancel while I am listening. Nothing is typed.' });

  const permsOk = permissionsOk(permissions, platform) !== false;
  const keyReady = keyOk(permissions, settings, platform) !== false;
  const model = chosenSpeechModel(models, settings);
  const modelReady = speechOk(models, settings) !== false;

  const checks: { ok: boolean; text: string; fix?: { step: StepId; label: string } }[] = [
    permsOk
      ? { ok: true, text: windows ? 'The microphone is on.' : 'Microphone and Accessibility are on.' }
      : {
          ok: false,
          text: windows ? 'The microphone is still off, so I cannot hear you yet.' : 'Microphone or Accessibility is still off, so I cannot type for you yet.',
          fix: { step: 'permissions', label: 'Go to Permissions' },
        },
    keyReady
      ? { ok: true, text: pushKey === 'fn' ? 'fn is free: the Globe key is set to Do Nothing.' : `You hold ${words} to talk.` }
      : { ok: false, text: 'The Globe key still has its own job, so fn may open something else.', fix: { step: 'key', label: 'Go to fn key' } },
    modelReady
      ? { ok: true, text: `Speech: ${model?.name ?? 'ready'}${model?.source === 'built-into-macos' ? ', built into macOS' : ''}.` }
      : { ok: false, text: 'No speech model is ready yet.', fix: { step: 'device', label: `Go to ${stepTitle('device', platform)}` } },
  ];
  const missing = checks.filter((c) => !c.ok).length;

  const say =
    missing === 0
      ? [`That's it. Hold `, <PushKeycaps key="k" pushKey={pushKey} size="sm" />, ` anywhere and I'll type for you.`]
      : [`Almost. ${missing === 1 ? 'One thing still needs' : 'A couple of things still need'} you before I can type for you.`];

  return (
    <div className="flex flex-col gap-5">
      <FlowSays id="ready" title={missing === 0 ? "You're ready." : 'Nearly there.'} say={say} />

      <Card lg className="px-5 py-4">
        <h2 className="sr-only">Shortcuts</h2>
        <dl className="grid grid-cols-1 items-center gap-x-6 gap-y-2 sm:grid-cols-[max-content_1fr] sm:gap-y-3">
          {shortcuts.map((s, i) => (
            <div key={i} className="contents">
              <dt className="flex items-center">{s.keys}</dt>
              <dd className="text-[14px] leading-5 text-ink">{s.text}</dd>
            </div>
          ))}
        </dl>
      </Card>

      <section aria-labelledby="ready-checks" className="flex flex-col gap-3">
        <h2 id="ready-checks" className="sr-only">
          Setup
        </h2>
        <ul className="flex flex-col gap-2">
          {checks.map((c) => (
            <li key={c.text} className="flex flex-wrap items-center gap-x-3 gap-y-2">
              <Tick done={c.ok} attention />
              <span className="min-w-0 flex-1 text-[14px] leading-5 text-ink">{c.text}</span>
              {c.fix && (
                <Button size="sm" onClick={() => goTo(c.fix!.step)} icon={<PixelIcon name="arrow-left" />}>
                  {c.fix.label}
                </Button>
              )}
            </li>
          ))}
        </ul>
      </section>

      <p className="flex items-start gap-3 text-[14px] leading-5 text-ink-muted">
        <PixelIcon name="ship" className="mt-[2px] shrink-0 text-ink [--pixel-icon-2:var(--ink-muted)]" />
        <span>
          Find {APP} in the {windows ? 'system tray' : 'menu bar'}.
        </span>
      </p>
    </div>
  );
}
