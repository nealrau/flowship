/*
 * The Custom permission rules (decision D69): Ask or Allow per kind of step,
 * trusted folders, trusted sites, and tools that always ask. A live line shows
 * what the rules would do to two sample plans, computed with the same
 * applyPermissions the browser preview runs.
 */
import { useId, useState, type FormEvent, type ReactNode } from 'react';
import type { AgentCustomRules, PermissionRule, PlanStep, RiskLevel } from '@/bridge/types';
import { RISKS, RISK_LABEL, applyPermissions, hostOf } from '@/lib/permissions';
import { Button } from '@ui/components/button';
import { cn } from '@ui/components/cn';
import { Dialog } from '@ui/components/dialog';
import { Input } from '@ui/components/input';
import { FrameLayer } from '@ui/components/pixel';
import { SegmentedControl } from '@ui/components/segmented-control';
import { PixelIcon } from '@ui/icons/PixelIcon';
import { FLOW } from './flow';

/* ------------------------------------------------------- sample plans */

type Sample = Pick<PlanStep, 'title' | 'tool' | 'risk' | 'args'> & Partial<Pick<PlanStep, 'verdict' | 'reason' | 'needsApproval'>>;

// The two plans the browser preview knows, step for step, so the preview line tells the truth about them.
const AD_BLOCKER: Sample[] = [
  { title: 'Find your default browser', tool: 'system.default_browser', risk: 'read' },
  { title: 'Choose a well-regarded blocker', tool: 'knowledge.extensions', risk: 'read' },
  { title: 'Open the official store page', tool: 'open.url', risk: 'read', args: { url: 'https://apps.apple.com/app/id6745342698' } },
  { title: 'Install the extension', tool: 'handoff.install', risk: 'install', args: { url: 'https://apps.apple.com/app/id6745342698' } },
];

const TIDY_SCREENSHOTS: Sample[] = [
  { title: 'List files in Downloads', tool: 'files.list', risk: 'read', args: { path: '~/Downloads' } },
  { title: 'Make a Screenshots folder', tool: 'files.make_folder', risk: 'change', args: { folder: '~/Downloads/Screenshots' } },
  { title: 'Move the screenshots into it', tool: 'files.move', risk: 'change', args: { from: '~/Downloads', to: '~/Downloads/Screenshots' } },
];

/** Tool ids Flow's plans use, for the always-ask list. Tools seen in real plans are added by the caller. */
export const KNOWN_TOOLS = [
  'system.default_browser',
  'knowledge.extensions',
  'open.url',
  'browser.open_tab',
  'open.app',
  'open.settings',
  'handoff.install',
  'files.list',
  'files.make_folder',
  'files.move',
  'script.applescript',
  'shortcuts.run',
  'shell.run',
  // Obvious mode's recipes (docs/obvious-mode.md).
  'music.play',
  'music.control',
  'volume.set',
  'text.write',
  'answer.compute',
  'system.quick',
  'note.add',
  'reminder.add',
];

function joinTitles(titles: string[]): string {
  if (titles.length <= 1) return titles[0] ?? '';
  return `${titles.slice(0, -1).join(', ')} and ${titles[titles.length - 1]}`;
}

function previewLine(name: string, steps: Sample[], rules: AgentCustomRules): string {
  const decided = applyPermissions(steps, 'custom', rules);
  const paused = decided.filter((s) => s.verdict === 'pause').map((s) => s.title);
  const blocked = decided.filter((s) => s.verdict === 'block').map((s) => s.title);
  const parts: string[] = [];
  parts.push(paused.length ? `pauses at: ${joinTitles(paused)}` : 'runs every step without pausing');
  if (blocked.length) parts.push(`and never runs: ${joinTitles(blocked)}`);
  return `The ${name} plan ${parts.join(', ')}.`;
}

/* ------------------------------------------------------------- pieces */

function Group({ title, hint, quiet = false, children }: { title: string; hint?: string; quiet?: boolean; children: ReactNode }) {
  const id = useId();
  return (
    <section aria-labelledby={id} className="flex flex-col gap-2">
      {/* quiet: the tab above already shows the title. */}
      <h3 id={id} className={quiet ? 'sr-only' : 'font-pixel text-px-1 text-ink'}>
        {title}
      </h3>
      {hint && <p className="text-[13px] leading-5 text-ink-muted">{hint}</p>}
      {children}
    </section>
  );
}

/** A list of strings with Remove per item and an Add field. */
function ListEditor({
  items,
  onChange,
  placeholder,
  addLabel,
  itemLabel,
  normalize,
  empty,
}: {
  items: string[];
  onChange: (next: string[]) => void;
  placeholder: string;
  addLabel: string;
  itemLabel: string;
  /** Returns the cleaned value, or an error message. */
  normalize: (raw: string) => { value: string } | { error: string };
  empty: string;
}) {
  const [draft, setDraft] = useState('');
  const [error, setError] = useState<string | null>(null);
  const inputId = useId();
  const errorId = useId();
  const add = (event: FormEvent) => {
    event.preventDefault();
    const raw = draft.trim();
    if (!raw) return;
    const result = normalize(raw);
    if ('error' in result) {
      setError(result.error);
      return;
    }
    if (!items.includes(result.value)) onChange([...items, result.value]);
    setDraft('');
    setError(null);
  };
  return (
    <div className="flex flex-col gap-2">
      {items.length === 0 ? (
        <p className="text-[13px] leading-5 text-ink-faint">{empty}</p>
      ) : (
        <ul className="flex flex-col gap-1">
          {items.map((item) => (
            <li key={item} className="relative isolate flex items-center gap-2 py-1 pr-1 pl-2">
              <FrameLayer className="[--frame-fill:var(--paper)] [--frame-color:var(--rule)]" />
              <span className="min-w-0 flex-1 truncate font-pixel text-px-1 text-ink">{item}</span>
              <Button size="icon-sm" variant="ghost" aria-label={`Remove ${item}`} onClick={() => onChange(items.filter((x) => x !== item))}>
                <PixelIcon name="close" />
              </Button>
            </li>
          ))}
        </ul>
      )}
      <form onSubmit={add} className="flex items-start gap-2">
        <label htmlFor={inputId} className="sr-only">
          {itemLabel}
        </label>
        <Input
          id={inputId}
          value={draft}
          onChange={(event) => {
            setDraft(event.target.value);
            setError(null);
          }}
          placeholder={placeholder}
          invalid={Boolean(error)}
          aria-describedby={error ? errorId : undefined}
          spellCheck={false}
          autoCapitalize="off"
          autoCorrect="off"
          className="font-pixel text-px-1"
        />
        <Button type="submit" icon={<PixelIcon name="plus" />} disabled={!draft.trim()}>
          {addLabel}
        </Button>
      </form>
      {error && (
        <p id={errorId} className="flex items-start gap-2 text-[13px] leading-5 text-ink">
          <PixelIcon name="warning" className="mt-[2px] shrink-0" />
          <span className="bg-mark px-1 text-on-mark">{error}</span>
        </p>
      )}
    </div>
  );
}

function normalizeFolder(raw: string): { value: string } | { error: string } {
  const value = raw.replace(/\/+$/, '');
  if (!/^(~|\/)/.test(value)) return { error: 'Use a full folder path that starts with / or ~, such as ~/Downloads.' };
  return { value: value || '/' };
}

function normalizeSite(raw: string): { value: string } | { error: string } {
  const host = /^[a-z]+:\/\//i.test(raw) ? hostOf(raw) : raw.toLowerCase().replace(/^www\./, '').replace(/\/.*$/, '');
  if (!host || !/^[a-z0-9-]+(\.[a-z0-9-]+)+$/.test(host)) return { error: 'Use a site name such as apps.apple.com, or a full address.' };
  return { value: host };
}

/** A pixel checkbox row: a tool id in Inkstep Mono, or a kind of step in body text. */
function ToolCheck({ tool, checked, onToggle, plain = false, describedBy }: { tool: string; checked: boolean; onToggle: () => void; plain?: boolean; describedBy?: string }) {
  return (
    <button
      type="button"
      role="checkbox"
      aria-checked={checked}
      aria-describedby={describedBy}
      onClick={onToggle}
      className="group/check flex w-full cursor-pointer items-center gap-2 py-1 text-left"
    >
      <span aria-hidden className="relative isolate grid size-5 shrink-0 place-items-center text-ink">
        <FrameLayer className={checked ? '[--frame-fill:var(--paper)]' : '[--frame-fill:var(--paper-sunken)] group-hover/check:[--frame-fill:var(--paper)]'} />
        {checked && <PixelIcon name="check" />}
      </span>
      <span className={cn('min-w-0 truncate text-ink', plain ? 'text-[14px] leading-5' : 'font-pixel text-px-1')}>{tool}</span>
    </button>
  );
}

/* ------------------------------------------------------------- editor */

export interface CustomRulesEditorProps {
  rules: AgentCustomRules;
  onChange: (next: AgentCustomRules) => void;
  /** Tool ids seen in real plans, added to the known list. */
  seenTools?: readonly string[];
  className?: string;
}

type Part = 'steps' | 'trusted' | 'tools';

const PARTS: { value: Part; label: string }[] = [
  { value: 'steps', label: 'Kinds of step' },
  { value: 'trusted', label: 'Trusted' },
  { value: 'tools', label: 'Always ask' },
];

export function CustomRulesEditor({ rules, onChange, seenTools = [], className }: CustomRulesEditorProps) {
  const tools = Array.from(new Set([...KNOWN_TOOLS, ...seenTools, ...rules.alwaysAskTools])).sort();
  const setRisk = (risk: RiskLevel, rule: PermissionRule) => onChange({ ...rules, byRisk: { ...rules.byRisk, [risk]: rule } });
  const previewId = useId();
  const base = useId();
  const [part, setPart] = useState<Part>('steps');
  const ids = (p: Part) => ({ tab: `${base}-tab-${p}`, panel: `${base}-panel-${p}` });

  return (
    <div className={cn('flex flex-col gap-3', className)}>
      <div id={previewId} role="status" className="relative isolate flex flex-col gap-1 px-3 py-2">
        <FrameLayer className="[--frame-fill:var(--paper-sunken)] [--frame-color:var(--rule)]" />
        <p className="text-[13px] leading-5 text-ink">{previewLine('ad blocker', AD_BLOCKER, rules)}</p>
        <p className="text-[13px] leading-5 text-ink">{previewLine('screenshot tidy', TIDY_SCREENSHOTS, rules)}</p>
      </div>

      <SegmentedControl<Part>
        kind="tabs"
        size="sm"
        aria-label="Custom rules"
        value={part}
        onValueChange={setPart}
        className="self-start"
        options={PARTS.map((p) => ({ value: p.value, label: p.label, id: ids(p.value).tab, controls: ids(p.value).panel }))}
      />

      <div role="tabpanel" id={ids(part).panel} aria-labelledby={ids(part).tab} className="flex flex-col gap-4">
        {part === 'steps' && (
          <Group title="Ask first for" hint={`Checked kinds of step pause for your OK. ${FLOW} goes ahead with the rest.`}>
            <div className="grid grid-cols-1 gap-x-4 @md:grid-cols-2">
              {RISKS.map((risk) => (
                <ToolCheck
                  key={risk}
                  plain
                  tool={RISK_LABEL[risk]}
                  checked={rules.byRisk[risk] === 'ask'}
                  describedBy={previewId}
                  onToggle={() => setRisk(risk, rules.byRisk[risk] === 'ask' ? 'allow' : 'ask')}
                />
              ))}
            </div>
          </Group>
        )}

        {part === 'trusted' && (
          <>
            <Group title="Trusted folders" hint="File steps inside these run without asking.">
              <ListEditor
                items={rules.trustedFolders}
                onChange={(trustedFolders) => onChange({ ...rules, trustedFolders })}
                placeholder="~/Downloads"
                addLabel="Add"
                itemLabel="Folder to trust"
                normalize={normalizeFolder}
                empty="None yet."
              />
            </Group>
            <Group title="Trusted sites" hint="Pages on these sites open without asking.">
              <ListEditor
                items={rules.trustedSites}
                onChange={(trustedSites) => onChange({ ...rules, trustedSites })}
                placeholder="apps.apple.com"
                addLabel="Add"
                itemLabel="Site to trust"
                normalize={normalizeSite}
                empty="None yet."
              />
            </Group>
          </>
        )}

        {part === 'tools' && (
          <Group title="Tools that always ask" hint="These pause every time, whatever the other rules say.">
            <div className="grid grid-cols-1 gap-x-4 @md:grid-cols-2 @2xl:grid-cols-3">
              {tools.map((tool) => {
                const checked = rules.alwaysAskTools.includes(tool);
                return (
                  <ToolCheck
                    key={tool}
                    tool={tool}
                    checked={checked}
                    onToggle={() =>
                      onChange({ ...rules, alwaysAskTools: checked ? rules.alwaysAskTools.filter((t) => t !== tool) : [...rules.alwaysAskTools, tool] })
                    }
                  />
                );
              })}
            </div>
          </Group>
        )}
      </div>
    </div>
  );
}

/** The editor in a dialog, for the Agent screen's "Edit rules". */
export function CustomRulesDialog({
  open,
  onOpenChange,
  origin,
  ...editor
}: CustomRulesEditorProps & { open: boolean; onOpenChange: (open: boolean) => void; origin?: React.RefObject<HTMLElement | null> }) {
  const titleId = useId();
  return (
    <Dialog open={open} onOpenChange={onOpenChange} aria-labelledby={titleId} origin={origin} className="w-[min(560px,100%)]">
      <div className="@container flex max-h-[min(720px,calc(100dvh-48px))] flex-col">
        <div className="flex items-center justify-between gap-3 border-b border-ink px-5 py-3">
          <h2 id={titleId} className="font-display text-disp-1 text-ink">
            Custom rules
          </h2>
          <Button size="icon" variant="ghost" aria-label="Close" onClick={() => onOpenChange(false)}>
            <PixelIcon name="close" />
          </Button>
        </div>
        <div className="min-h-0 overflow-y-auto px-5 py-4">
          <CustomRulesEditor {...editor} />
        </div>
        <div className="flex justify-end border-t border-ink px-5 py-3">
          <Button variant="primary" onClick={() => onOpenChange(false)}>
            Done
          </Button>
        </div>
      </div>
    </Dialog>
  );
}
