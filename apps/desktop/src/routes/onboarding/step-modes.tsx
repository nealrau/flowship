/*
 * Step 6, one real task per mode. Tabs carry each mode's mark in its pigment
 * (shape first, color second) and a check once its task is done.
 */
import { SegmentedControl, modeTabIds } from '@ui/components/segmented-control';
import { MODE_LABEL, ModeMark, type FlowMode } from '@ui/components/pixel';
import { PixelIcon } from '@ui/icons/PixelIcon';
import { useOnboarding, type Memory } from './context';
import { FlowSays } from './flow-says';
import { AgentTask } from './task-agent';
import { CodeTask } from './task-code';
import { ScribeTask } from './task-scribe';
import { deviceWord } from './steps';

const MODES: readonly FlowMode[] = ['scribe', 'agent', 'code'];
const PREFIX = 'onboarding-modes';

function modesDone(memory: Memory): Record<FlowMode, boolean> {
  return {
    scribe: memory.scribe.entry !== null,
    agent: memory.agent.decision !== null,
    code: memory.code.saved !== null || memory.code.task !== null,
  };
}

export function ModesStep() {
  const { memory, remember, platform } = useOnboarding();
  const tab = memory.modes.tab;
  const done = modesDone(memory);
  const ids = modeTabIds(PREFIX, tab);
  const device = deviceWord(platform);

  const options = MODES.map((mode) => ({
    value: mode,
    id: modeTabIds(PREFIX, mode).tab,
    controls: modeTabIds(PREFIX, mode).panel,
    mark: <ModeMark mode={mode} />,
    label: (
      <>
        {MODE_LABEL[mode]}
        {done[mode] && (
          <>
            <PixelIcon name="check" className="text-ink" />
            <span className="sr-only">, done</span>
          </>
        )}
      </>
    ),
  }));

  const count = MODES.filter((m) => done[m]).length;
  const say =
    count === 3
      ? ['All three done. You have seen everything I can do.']
      : [`Scribe writes what you say, Agent runs small jobs on ${device}, and Code builds with your own key. Try any of them.`];

  return (
    <div className="flex flex-col gap-6">
      <FlowSays id="modes" title="One task in each mode." muted="Scribe, Agent, Code." say={say} />
      <SegmentedControl<FlowMode>
        kind="tabs"
        aria-label="Modes"
        options={options}
        value={tab}
        onValueChange={(mode) => remember('modes', { tab: mode })}
        className="self-start"
      />
      <div role="tabpanel" id={ids.panel} aria-labelledby={ids.tab}>
        {tab === 'scribe' ? <ScribeTask /> : tab === 'agent' ? <AgentTask /> : <CodeTask />}
      </div>
    </div>
  );
}
