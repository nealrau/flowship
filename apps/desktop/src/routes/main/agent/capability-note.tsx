/*
 * What Flow can do, as its own page: the model it plans with, how it acts,
 * when it pauses in the mode that is on (D69), and the hard limits. The
 * remote model is a link to its setting, not a switch here.
 */
import { PixelIcon } from '@ui/icons/PixelIcon';
import { LinkButton } from '../kit';
import { useAgentRemoteModel } from '../agent-remote';
import { HONEST_NOTE } from './execution';
import { FLOW } from './flow';
import { Panel } from './panel';
import { HARD_LIMITS, PERMISSION_INFO, useAgentPermission } from './permission';

const WHEN_IT_ASKS = {
  manual: 'asks before every step',
  auto: 'runs what is clearly safe and pauses before anything that installs, deletes, sends, spends, or changes settings',
  rogue: 'never pauses',
  custom: 'pauses where your custom rules say',
} as const;

export function CapabilityNote({ onOpenSettings, cloudProvider }: { onOpenSettings: () => void; cloudProvider: string | null }) {
  const { mode } = useAgentPermission();
  const [remote] = useAgentRemoteModel();
  const info = PERMISSION_INFO[mode];
  const rows = [
    {
      icon: 'chip' as const,
      text: cloudProvider
        ? `${FLOW} plans with ${cloudProvider}, using your Code key. It still shows the plan first.`
        : `${FLOW} plans with Apple's on-device model, which is small: it handles simple tasks, and shows the plan first.`,
    },
    { icon: 'app-window' as const, text: HONEST_NOTE },
    { icon: info.icon, text: `In ${info.label} mode it ${WHEN_IT_ASKS[mode]}.` },
    { icon: 'lock' as const, text: `In every mode: ${HARD_LIMITS}` },
  ];
  return (
    <Panel className="flex flex-col gap-1 px-5 py-3">
      <ul className="flex flex-col">
        {rows.map((row, i) => (
          <li key={i} className={i > 0 ? 'flex items-start gap-3 border-t border-rule py-2.5' : 'flex items-start gap-3 py-2.5'}>
            <PixelIcon name={row.icon} className="mt-[3px] shrink-0 text-ink" />
            <span className="text-[14px] leading-6 text-ink">{row.text}</span>
          </li>
        ))}
      </ul>
      <p className="border-t border-rule pt-3 pb-1 text-[13px] leading-5 text-ink-muted">
        <LinkButton onClick={onOpenSettings}>{remote ? 'Remote model settings' : 'Use a remote model'}</LinkButton>
      </p>
    </Panel>
  );
}
