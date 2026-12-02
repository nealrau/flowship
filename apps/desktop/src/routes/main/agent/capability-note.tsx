/*
 * The honest note about what Flow can do, and the remote model setting shown
 * as it stands: off, labeled as leaving the Mac, changed only in Settings.
 */
import { useId } from 'react';
import { Switch } from '@ui/components/switch';
import { PixelIcon } from '@ui/icons/PixelIcon';
import { FLOW } from './flow';
import { Panel, Tag } from './panel';

export function CapabilityNote({ onOpenSettings }: { onOpenSettings: () => void }) {
  const headingId = useId();
  const remoteId = useId();
  return (
    <Panel as="section" aria-labelledby={headingId} className="flex flex-col gap-4 p-5">
      <h2 id={headingId} className="flex items-center gap-2 font-display text-disp-1 text-ink">
        <PixelIcon name="chip" className="shrink-0" />
        What {FLOW} can do
      </h2>
      <p className="text-[14px] leading-6 text-ink">
        {FLOW} runs on Apple&apos;s on-device model, which is small: it plans simple tasks, shows the plan first, never types passwords, and always asks
        before anything that installs, deletes, sends, spends, or changes settings.
      </p>
      <div className="px-rule" aria-hidden />
      <div className="flex flex-col gap-3">
        <div className="flex flex-wrap items-start justify-between gap-3">
          <Switch
            id={remoteId}
            checked={false}
            disabled
            label="Use a remote model for Agent"
            description="Off. When on, your requests go to the provider you choose, with your own key, instead of being planned on this Mac."
          />
          <Tag tone="strong">
            <PixelIcon name="globe" />
            Leaves your Mac
          </Tag>
        </div>
        <p className="text-[13px] leading-5 text-ink-muted">
          Off by default. To turn it on, go to{' '}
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
