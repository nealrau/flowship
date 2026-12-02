/*
 * The honest note about what Flow can do, in the permission mode that is on
 * (D69), and the remote model setting shown as it stands, labeled as leaving
 * the Mac and changed only in Settings.
 */
import { useId } from 'react';
import { Switch } from '@ui/components/switch';
import { PixelIcon } from '@ui/icons/PixelIcon';
import { useAgentRemoteModel } from '../agent-remote';
import { FLOW } from './flow';
import { Panel, Tag } from './panel';
import { PERMISSION_INFO, useAgentPermission } from './permission';

const WHEN_IT_ASKS = {
  manual: 'asks before every step',
  auto: 'runs what is clearly safe and pauses before anything that installs, deletes, sends, spends, or changes settings',
  rogue: 'never pauses, because Rogue mode is on',
  custom: 'pauses where your custom rules say',
} as const;

export function CapabilityNote({ onOpenSettings }: { onOpenSettings: () => void }) {
  const headingId = useId();
  const remoteId = useId();
  const { mode } = useAgentPermission();
  const [remote] = useAgentRemoteModel();
  const info = PERMISSION_INFO[mode];
  return (
    <Panel as="section" aria-labelledby={headingId} className="flex flex-col gap-4 p-5">
      <h2 id={headingId} className="flex items-center gap-2 font-display text-disp-1 text-ink">
        <PixelIcon name="chip" className="shrink-0" />
        What {FLOW} can do
      </h2>
      <p className="text-[14px] leading-6 text-ink">
        {FLOW} runs on Apple&apos;s on-device model, which is small: it plans simple tasks and shows the plan first. In {info.label} mode it{' '}
        {WHEN_IT_ASKS[mode]}. In every mode it never types passwords and never asks for administrator rights.
      </p>
      <p className="flex items-start gap-2 text-[13px] leading-5 text-ink-muted">
        <PixelIcon name={info.icon} className="mt-[2px] shrink-0 text-ink" />
        <span>Change when {FLOW} pauses with the picker under a plan, or in Settings.</span>
      </p>
      <div className="px-rule" aria-hidden />
      <div className="flex flex-col gap-3">
        <div className="flex flex-wrap items-start justify-between gap-3">
          <Switch
            id={remoteId}
            checked={remote}
            disabled
            label="Use a remote model for Agent"
            description={
              remote
                ? 'On. Your requests go to the provider of your saved Code key instead of being planned on this Mac.'
                : 'Off. When on, your requests go to the provider of your saved Code key instead of being planned on this Mac.'
            }
          />
          <Tag tone="strong">
            <PixelIcon name="globe" />
            Leaves your Mac
          </Tag>
        </div>
        <p className="text-[13px] leading-5 text-ink-muted">
          {remote ? 'To turn it off, go to ' : 'Off by default. To turn it on, go to '}
          <button
            type="button"
            onClick={onOpenSettings}
            className="cursor-pointer text-ink underline decoration-1 underline-offset-2 hover:bg-paper-sunken"
          >
            Settings
          </button>
          .
        </p>
      </div>
    </Panel>
  );
}
