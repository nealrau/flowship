/*
 * Step 3, the talk key. On a Mac that is fn, and the Globe key's own action
 * (emoji picker, input source, Apple Dictation) gets in the way unless
 * "Press Globe key to" is set to Do Nothing. FlowShip reads that setting but
 * never writes another app's preferences, so this step deep-links to Keyboard
 * settings and offers another key instead. On Windows the key is Ctrl and Win.
 */
import { useState } from 'react';
import { bridge } from '@/bridge';
import type { PermissionStatus, PushKey } from '@/bridge/types';
import { Button } from '@ui/components/button';
import { Keycap } from '@ui/components/keycap';
import { SegmentedControl } from '@ui/components/segmented-control';
import { PixelIcon } from '@ui/icons/PixelIcon';
import { useOnboarding } from './context';
import { FlowSays } from './flow-says';
import { Card, Label, Problem, PushKeycaps, SimulatedNote } from './kit';
import { APP, effectivePushKey, keyOk, pushKeyWords } from './steps';

type GlobeAction = PermissionStatus['globeKeyAction'];

/** What the Globe key does now, as macOS names the choice. */
const GLOBE_SETTING: Record<GlobeAction, string> = {
  'do-nothing': 'Do Nothing',
  emoji: 'Show Emoji and Symbols',
  'input-source': 'Change Input Source',
  dictation: 'Start Dictation',
  unknown: 'not set yet, which acts like Show Emoji and Symbols',
};

/** The same, as a consequence, for Flow's line. */
const GLOBE_EFFECT: Record<GlobeAction, string> = {
  'do-nothing': 'does nothing on its own',
  emoji: 'opens the emoji picker',
  'input-source': 'switches your keyboard language',
  dictation: 'starts Apple Dictation when you press it twice',
  unknown: 'most likely opens the emoji picker',
};

const KEY_OPTIONS: { value: PushKey; label: string }[] = [
  { value: 'fn', label: 'fn' },
  { value: 'right-option', label: 'Right Option' },
  { value: 'right-command', label: 'Right Command' },
  { value: 'f19', label: 'F19' },
];

export function KeyStep() {
  const { platform } = useOnboarding();
  return platform === 'windows' ? <WindowsKey /> : <MacKey />;
}

function WindowsKey() {
  return (
    <div className="flex flex-col gap-6">
      <FlowSays
        id="key-windows"
        title="Your talk key."
        muted="Hold Ctrl and Win."
        say={['On Windows, hold Ctrl and the Windows key together, talk, and let go. There is no Globe key to set up.']}
      />
      <Card className="flex flex-col gap-3 p-5">
        <span className="flex items-center gap-3">
          <PushKeycaps pushKey="ctrl-win" />
          <Label>Hold both to talk</Label>
        </span>
        <p className="text-[14px] leading-5 text-ink-muted">
          Let go and I type what you said where your cursor is. Press Esc while I am listening to throw it away.
        </p>
      </Card>
    </div>
  );
}

function MacKey() {
  const { permissions, settings, updateSettings, announce, platform } = useOnboarding();
  const [opening, setOpening] = useState(false);
  const [problem, setProblem] = useState<string | null>(null);
  const pushKey = effectivePushKey(settings, platform);
  const globe: GlobeAction = permissions?.globeKeyAction ?? 'unknown';
  const usingFn = pushKey === 'fn';
  const globeFree = globe === 'do-nothing';
  const ok = keyOk(permissions, settings, platform);

  const openKeyboard = async () => {
    setOpening(true);
    setProblem(null);
    try {
      await bridge.system.openSettingsPane('keyboard');
    } catch (error) {
      setProblem(error instanceof Error ? error.message : 'Keyboard settings did not open. Open System Settings, then Keyboard.');
    } finally {
      setOpening(false);
    }
  };

  const say = !usingFn
    ? [`You'll hold ${pushKeyWords(pushKey)} to talk, so the Globe key can keep doing what it does.`]
    : globeFree
      ? ['Your ', <Keycap key="fn" k="fn" size="sm" />, ' key is free. Hold it whenever you want me to listen.']
      : [`Right now your Globe key ${GLOBE_EFFECT[globe]}. I listen to that same key, so let's set it to Do Nothing.`];

  return (
    <div className="flex flex-col gap-5">
      <FlowSays id="key" title="Your talk key." muted="Hold it, talk, let go." say={say} />

      {usingFn && (
        <Card className="flex flex-col gap-4 px-5 py-4" lg>
          <div className="flex flex-wrap items-center gap-3">
            <Keycap k="fn" />
            <p className="text-[14px] leading-5 text-ink">
              Press Globe key to: <span className="font-semibold">{GLOBE_SETTING[globe]}</span>
            </p>
            {globeFree && (
              <span className="ml-auto flex items-center gap-2 font-pixel text-px-1 text-ink">
                <PixelIcon name="check" />
                Ready
              </span>
            )}
          </div>
          {globeFree ? (
            <p className="text-[14px] leading-5 text-ink-muted">The key is all yours. Pressing it on its own does nothing until you hold it to talk.</p>
          ) : (
            <>
              <ol className="flex flex-col gap-3 text-[14px] leading-5 text-ink">
                <li className="flex flex-wrap items-center gap-x-3 gap-y-2">
                  <span className="font-pixel text-px-1 text-ink-muted">1.</span>
                  <Button loading={opening} onClick={() => void openKeyboard()} trailing={<PixelIcon name="external" />}>
                    Open Keyboard Settings
                  </Button>
                </li>
                <li className="flex gap-3">
                  <span className="font-pixel text-px-1 text-ink-muted">2.</span>
                  <span>
                    Find <q className="font-semibold">Press Globe key to</q> (or <q>Press fn key to</q>).
                  </span>
                </li>
                <li className="flex gap-3">
                  <span className="font-pixel text-px-1 text-ink-muted">3.</span>
                  <span>
                    Choose <q className="font-semibold">Do Nothing</q>. This card turns ready by itself.
                  </span>
                </li>
              </ol>
              {globe === 'dictation' && (
                <p className="text-[13px] leading-5 text-ink-muted">
                  Start Dictation listens for a double press, the same gesture {APP} uses for hands-free, so the two would collide.
                </p>
              )}
              {problem && <Problem>{problem}</Problem>}
            </>
          )}
        </Card>
      )}

      <Card className="flex flex-col gap-3 px-5 py-3">
        <div className="flex flex-col gap-1">
          <Label id="other-key">{usingFn ? 'Or hold a different key' : 'The key you hold to talk'}</Label>
          <p className="text-[14px] leading-5 text-ink-muted">
            {usingFn ? 'No fn key, or want to keep the Globe key? Hold one of these.' : 'fn works too, once the Globe key is set to Do Nothing.'}
          </p>
        </div>
        <SegmentedControl<PushKey>
          kind="radio"
          size="sm"
          aria-labelledby="other-key"
          options={KEY_OPTIONS}
          value={pushKey}
          onValueChange={(value) => {
            void updateSettings({ pushKey: value });
            announce(`Talk key: ${pushKeyWords(value)}.`);
          }}
          className="self-start"
        />
      </Card>

      {ok === false && (
        <SimulatedNote>The button pretends you chose Do Nothing.</SimulatedNote>
      )}
    </div>
  );
}
