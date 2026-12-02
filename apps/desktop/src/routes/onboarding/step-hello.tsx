/*
 * Step 1, Hello: Flow introduces itself and makes the local promise.
 */
import { PixelIcon } from '@ui/icons/PixelIcon';
import { useOnboarding } from './context';
import { FlowSays } from './flow-says';
import { Card } from './kit';
import { APP, deviceWord, FLOW } from './steps';

export function HelloStep() {
  const { platform, native } = useOnboarding();
  const device = deviceWord(platform);

  // Agent plans with Apple's on-device model, so on Windows only dictation is promised offline.
  const local = platform === 'windows' ? 'Dictation works here, even with networking off.' : 'Dictation and Agent work here, even with networking off.';
  const promises = [
    { icon: 'chip' as const, title: `Runs on ${device}`, text: local },
    {
      icon: 'wifi' as const,
      title: 'Online only when it has to be',
      text: 'Only model downloads, update checks, and Code mode touch the network. Code talks to the provider you choose.',
    },
    { icon: 'eye-off' as const, title: 'No telemetry', text: `${APP} never reports what you say or do.` },
  ];

  return (
    <div className="flex flex-col gap-8">
      <FlowSays
        id="hello"
        large
        title={`Hi, I'm ${FLOW}.`}
        muted="Let's get you set up."
        say={[`You talk, I type, right where your cursor is. This takes a few minutes, and you can come back to any step.`]}
      />
      <Card as="section" className="p-5" lg>
        <h2 className="sr-only">The promise</h2>
        <ul className="flex flex-col gap-4">
          {promises.map((p) => (
            <li key={p.icon} className="flex items-start gap-3">
              <PixelIcon name={p.icon} className="mt-[2px] shrink-0 text-ink" />
              <span className="flex min-w-0 flex-col gap-1">
                <span className="font-pixel text-px-1 text-ink">{p.title}</span>
                <span className="text-[14px] leading-5 text-ink-muted">{p.text}</span>
              </span>
            </li>
          ))}
        </ul>
      </Card>
      {!native && (
        <p className="flex items-start gap-2 text-[13px] leading-5 text-ink-muted">
          <PixelIcon name="info" className="mt-[2px] shrink-0 text-ink" />
          <span>
            <span className="font-semibold text-ink">This is the browser preview.</span> Permissions, the microphone, models, Agent, and Code are all
            simulated, so nothing here touches your computer.
          </span>
        </p>
      )}
    </div>
  );
}
