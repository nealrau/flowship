/*
 * What Flow knows > Where your data is (idea 14): every source of personal
 * data, what Flow reads, where it keeps it (with the path), and whether it
 * can leave this computer. Plus the one choice that goes with it: when a
 * task on a cloud model would send what Flow knows about the names it
 * mentions, ask first (the default), never send, or always send.
 * The same map is in docs/privacy.md (scripts/check-privacy-doc.mjs).
 */
import { useEffect, useId, useState, type RefObject } from 'react';
import { Button } from '@ui/components/button';
import { Dialog } from '@ui/components/dialog';
import { SegmentedControl } from '@ui/components/segmented-control';
import { bridge } from '@/bridge';
import { privacyDefaults, type CloudNames, type DataSource, type Leaves } from '@/bridge/areas/privacy';
import { useMain } from './context';
import { Rule } from './kit';

const LEAVES: Record<Leaves, string> = {
  never: 'Stays here',
  'asks-first': 'Asks first',
  'with-your-task': 'With your task',
};

/** What an "Always" answer covers, in words. */
const KIND_WORDS: Record<string, string> = {
  person: 'Names of people',
  site: 'Sites',
  app: 'Apps',
  place: 'Folders and places',
  word: 'Words you use',
  dictated: 'What you dictated',
  window: 'The window you dictated in',
  folder: 'Folders Agent may use',
};

const CHOICES: { value: CloudNames; label: string }[] = [
  { value: 'ask', label: 'Ask me' },
  { value: 'never', label: 'Never send' },
  { value: 'always', label: 'Always send' },
];

export function DataMapDialog({ open, onOpenChange, origin }: { open: boolean; onOpenChange: (open: boolean) => void; origin: RefObject<HTMLElement | null> }) {
  const { settings, updateSettings } = useMain();
  const titleId = useId();
  const [map, setMap] = useState<DataSource[] | null>(null);
  useEffect(() => {
    if (open) void bridge.privacy.dataMap().then(setMap).catch(() => setMap([]));
  }, [open]);
  const privacy = settings?.privacy ?? privacyDefaults;
  return (
    <Dialog open={open} onOpenChange={onOpenChange} aria-labelledby={titleId} origin={origin} className="w-[min(680px,100%)]">
      <div className="flex max-h-[80dvh] flex-col gap-4 overflow-y-auto p-5">
        <h2 id={titleId} className="font-display text-disp-1 text-ink">
          Where your data is
        </h2>
        <p className="text-[14px] leading-6 text-ink-muted">What Flow reads, where it keeps it, and whether it can leave this computer.</p>
        <ul className="flex flex-col" aria-label="Data map">
          {(map ?? []).map((s, i) => (
            <li key={s.id} className="flex flex-col">
              {i > 0 && <Rule />}
              <div className="flex flex-col gap-1 py-2.5">
                <div className="flex flex-wrap items-baseline justify-between gap-x-4">
                  <span className="font-pixel text-px-1 text-ink">{s.name}</span>
                  <span className={s.leaves === 'never' ? 'font-pixel text-px-1 text-ink-muted' : 'font-pixel text-px-1 text-ink'}>{LEAVES[s.leaves]}</span>
                </div>
                <p className="text-[13px] leading-5 text-ink">{s.reads}</p>
                <p className="text-[13px] leading-5 text-ink-muted [overflow-wrap:anywhere]">{s.kept}.</p>
                <p className="text-[13px] leading-5 text-ink-muted">{s.note}</p>
              </div>
            </li>
          ))}
        </ul>
        <Rule />
        <div className="flex flex-col gap-2">
          <span className="font-pixel text-px-1 text-ink">When a task goes to a cloud model</span>
          <p className="text-[13px] leading-5 text-ink-muted">Flow can send what it knows about the names your request mentions, so the task goes better. It never sends anything else it learned.</p>
          <SegmentedControl<CloudNames>
            aria-label="When a task goes to a cloud model"
            options={CHOICES}
            value={privacy.cloudNames}
            onValueChange={(cloudNames) => settings && void updateSettings({ privacy: { ...privacy, cloudNames } })}
          />
          {(privacy.alwaysSend ?? []).length > 0 && (
            <ul className="flex flex-col gap-1" aria-label="Always sent without asking">
              {(privacy.alwaysSend ?? []).map((a) => (
                <li key={`${a.provider}-${a.kind}`} className="flex items-center justify-between gap-3">
                  <span className="text-[13px] leading-5 text-ink">
                    {KIND_WORDS[a.kind] ?? a.kind} to {a.provider}, without asking
                  </span>
                  <Button
                    size="sm"
                    variant="ghost"
                    aria-label={`Stop sending ${KIND_WORDS[a.kind] ?? a.kind} to ${a.provider} without asking`}
                    onClick={() => settings && void updateSettings({ privacy: { ...privacy, alwaysSend: (privacy.alwaysSend ?? []).filter((b) => b !== a) } })}
                  >
                    Remove
                  </Button>
                </li>
              ))}
            </ul>
          )}
        </div>
      </div>
    </Dialog>
  );
}
