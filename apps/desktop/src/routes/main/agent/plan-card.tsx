/*
 * Flow's plan: the summary, the reasoning, and numbered steps, each with its
 * tool, a risk in words, and a clear "Needs your OK" marker for anything that
 * installs, deletes, sends, spends, or changes settings. Running steps report
 * live; a step that waits for approval shows an ApprovalCard; results show
 * under the step that produced them.
 */
import { useEffect, useId, useRef, useState, type ReactNode } from 'react';
import type { AgentPlan, PlanStep, RiskLevel } from '@/bridge/types';
import { ApprovalCard, ApprovalDetail } from '@ui/components/approval-card';
import { Button } from '@ui/components/button';
import { cn } from '@ui/components/cn';
import { FrameLayer, PixelGlyph, PixelSpinner } from '@ui/components/pixel';
import { StatusOrb } from '@ui/components/orb/status-orb';
import { PixelIcon } from '@ui/icons/PixelIcon';
import { FLOW } from './flow';
import { Panel, Tag } from './panel';
import { RISK_ICON, RISK_MEANING, RISK_WORD, needsOk } from './risk';
import { planStage, unguardedStep, type AgentController, type Answer, type PlanStage } from './use-agent';
import { EXECUTION_LINE, ExecutionPicker, HONEST_NOTE, useAgentExecution } from './execution';
import { CustomRulesDialog } from './custom-rules';
import { PermissionLine, PermissionPicker, useAgentPermission } from './permission';
import { ReplyBubble } from './reply';
import { decide } from '@/lib/permissions';

/*
 * Flow's prompts offer two answers only: Allow once and Deny. The shared card
 * always draws Always allow as its second button, so it is hidden here (and
 * treated as Allow once if it is ever pressed).
 */
const ONCE_OR_DENY = '[&>div:last-child>button:nth-child(2)]:hidden';

const WHY_ASK: Record<RiskLevel, string> = {
  read: 'This step only looks.',
  change: 'This step changes something on your Mac.',
  install: 'This step installs software on your Mac.',
  delete: 'This step deletes something, and it may not come back.',
  send: 'This step sends something in your name.',
  spend: 'This step spends money.',
  settings: 'This step changes a setting on your Mac.',
};

/* ------------------------------------------------------------ pieces */

function StepNumber({ n, status }: { n: number; status: PlanStep['status'] }) {
  const active = status === 'running' || status === 'waiting-approval';
  const over = status === 'done' || status === 'skipped' || status === 'failed';
  return (
    <span
      aria-hidden
      className={cn('relative isolate grid size-8 shrink-0 place-items-center font-pixel text-px-1', over ? 'text-ink-muted' : 'text-ink')}
    >
      <FrameLayer
        className={cn(
          active && '[--frame-fill:var(--paper)]',
          over && '[--frame-fill:var(--paper-sunken)] [--frame-color:var(--ink-faint)]',
        )}
      />
      {n}
    </span>
  );
}

function StepStatus({ status, quiet, blocked }: { status: PlanStep['status']; quiet: boolean; blocked: boolean }) {
  const base = 'flex shrink-0 items-center gap-1.5 font-pixel text-px-1';
  if (blocked && (status === 'skipped' || status === 'pending'))
    return (
      <span className={cn(base, 'text-ink')}>
        <PixelIcon name="lock" />
        blocked
      </span>
    );
  switch (status) {
    case 'running':
      return (
        <span className={cn(base, 'text-ink')}>
          <PixelSpinner />
          running
        </span>
      );
    case 'waiting-approval':
      return (
        <span className={cn(base, 'text-ink')}>
          <PixelIcon name="help" />
          waiting for you
        </span>
      );
    case 'done':
      return (
        <span className={cn(base, 'text-ink')}>
          <PixelIcon name="check" />
          done
        </span>
      );
    case 'skipped':
      return (
        <span className={cn(base, 'text-ink-muted')}>
          <PixelIcon name="minus" />
          skipped
        </span>
      );
    case 'failed':
      return (
        <span className={cn(base, 'text-on-mark')}>
          <span className="relative isolate flex items-center gap-1.5 px-1">
            <FrameLayer className="[--frame-fill:var(--mark)]" />
            <PixelGlyph name="bang" />
            failed
          </span>
        </span>
      );
    default:
      return quiet ? null : <span className={cn(base, 'text-ink-faint')}>not run</span>;
  }
}

function RiskTag({ risk }: { risk: RiskLevel }) {
  return (
    <span title={RISK_MEANING[risk]}>
      <Tag tone={risk === 'read' ? 'plain' : 'strong'}>
        <PixelIcon name={RISK_ICON[risk]} />
        <span className="sr-only">Risk: </span>
        {RISK_WORD[risk]}
      </Tag>
    </span>
  );
}

function NeedsOk() {
  return (
    <Tag tone="mark">
      <PixelIcon name="user" />
      Needs your OK
    </Tag>
  );
}

/**
 * Why the permission mode decided what it did (D69). A paused step says why it
 * waits; a blocked step says which hard limit stopped it. A step that runs on
 * its own shows nothing extra.
 */
function VerdictLine({ step }: { step: PlanStep }) {
  if (!step.reason || !step.verdict || step.verdict === 'run') return null;
  if (step.verdict === 'block')
    return (
      <p className="flex items-start gap-2 text-[13px] leading-5 text-ink">
        <PixelIcon name="lock" className="mt-[2px] shrink-0" />
        <span>
          <span className="mr-1.5 font-pixel text-px-1">Blocked</span>
          {step.reason}
        </span>
      </p>
    );
  return <p className="text-[13px] leading-5 text-ink-muted">{step.reason}</p>;
}

/** "Name: reason" results (the chosen extension) split into what and why. */
function splitChoice(result: string): { name: string; why: string } | null {
  const m = /^([^:]{2,80}):\s+(.+)$/s.exec(result.trim());
  if (!m?.[1] || !m[2]) return null;
  const why = m[2].trim();
  return { name: m[1].trim(), why: why.charAt(0).toUpperCase() + why.slice(1) };
}

function ResultRow({ label, children }: { label: string; children: ReactNode }) {
  return (
    <>
      <dt className="font-pixel text-px-1 leading-5 text-ink">{label}</dt>
      <dd className="min-w-0 text-[14px] leading-5 text-ink">{children}</dd>
    </>
  );
}

function StepResult({ step }: { step: PlanStep }) {
  const result = step.result?.trim();
  if (!result) return null;
  let rows: ReactNode;
  const choice = step.tool === 'knowledge.extensions' ? splitChoice(result) : null;
  if (step.tool === 'system.default_browser') rows = <ResultRow label="Browser">{result}</ResultRow>;
  else if (choice)
    rows = (
      <>
        <ResultRow label="Chosen">{choice.name}</ResultRow>
        <ResultRow label="Why">{choice.why}</ResultRow>
      </>
    );
  else rows = <ResultRow label="Result">{result}</ResultRow>;
  return (
    <div className="relative isolate px-3 py-2">
      <FrameLayer className="[--frame-fill:var(--paper-sunken)] [--frame-color:var(--rule)]" />
      <dl className="grid grid-cols-[auto_minmax(0,1fr)] gap-x-3 gap-y-1">{rows}</dl>
    </div>
  );
}

/* ------------------------------------------------------------- status */

function stageLine(plan: AgentPlan, stage: PlanStage, answers: Record<string, Answer>, stopped: boolean): { text: string; orb?: 'pulse' | 'spark' } {
  const total = plan.steps.length;
  const at = plan.steps.findIndex((s) => s.status === 'running' || s.status === 'waiting-approval');
  const step = plan.steps[at];
  const done = plan.steps.filter((s) => s.status === 'done').length;
  const blocked = plan.steps.filter((s) => s.status === 'skipped' && s.verdict === 'block').length;
  const skipped = plan.steps.filter((s) => s.status === 'skipped' && s.verdict !== 'block').length;
  const failed = plan.steps.filter((s) => s.status === 'failed').length;
  switch (stage) {
    case 'empty':
      return { text: `${FLOW} cannot do this with the tools it has, so there is nothing to run.` };
    case 'ready':
      return { text: 'Nothing has run yet. Read the steps, then press Run plan.' };
    case 'running':
      if (stopped) return { text: step ? `Stopping after step ${at + 1} of ${total}: ${step.title}` : 'Stopping', orb: 'pulse' };
      return step ? { text: `Step ${at + 1} of ${total}: ${step.title}`, orb: 'pulse' } : { text: 'Starting the next step', orb: 'pulse' };
    case 'waiting':
      return { text: `Step ${at + 1} of ${total} is waiting for your OK.`, orb: 'spark' };
    case 'paused': {
      const said = plan.steps.findIndex((s) => s.status === 'skipped' && s.verdict !== 'block');
      if (said >= 0) return { text: `Stopped. You said no to step ${said + 1}, so the steps after it did not run.` };
      return {
        text: stopped
          ? `You stopped the plan after ${done} of ${total} ${total === 1 ? 'step' : 'steps'}. The rest did not run.`
          : `Stopped after ${done} of ${total} steps.`,
      };
    }
    case 'finished': {
      const parts = [`${done} of ${total} done`];
      if (skipped) parts.push(`${skipped} skipped`);
      if (blocked) parts.push(`${blocked} blocked by a hard limit`);
      if (failed) parts.push(`${failed} failed`);
      const refused = plan.steps.map((s, i) => (answers[s.id] === 'denied' ? i + 1 : 0)).filter(Boolean);
      const no =
        refused.length === 1
          ? ` You said no to step ${refused[0]}, so it did not run.`
          : refused.length > 1
            ? ` You said no to steps ${refused.slice(0, -1).join(', ')} and ${refused[refused.length - 1]}, so they did not run.`
            : '';
      return { text: `Finished: ${parts.join(', ')}.${no}` };
    }
  }
}

/* --------------------------------------------------------------- card */

export function PlanCard({ agent, onNewRequest }: { agent: AgentController; onNewRequest: () => void }) {
  const { plan: raw, runInFlight, answers, answering, error, run, answer, discard, stop, stopping, stopped } = agent;
  const [execution, setExecution] = useAgentExecution();
  const permission = useAgentPermission();
  const [rulesOpen, setRulesOpen] = useState(false);
  const rulesRef = useRef<HTMLButtonElement | null>(null);
  // Steps that have not started follow the mode as it is now (the executor
  // re-checks them on Run), so changing the mode shows its effect at once.
  // Plans from an engine without permission modes (no verdicts) are left alone.
  const plan =
    raw && permission.ready && raw.steps.some((s) => s.verdict)
      ? {
          ...raw,
          steps: raw.steps.map((s) => {
            if (s.status !== 'pending') return s;
            const d = decide(s, permission.mode, permission.rules);
            return { ...s, verdict: d.verdict, reason: d.reason, needsApproval: d.verdict === 'pause' };
          }),
        }
      : raw;
  const headingId = useId();
  const cardRef = useRef<HTMLDivElement | null>(null);
  const headingRef = useRef<HTMLHeadingElement | null>(null);
  const primaryRef = useRef<HTMLButtonElement | null>(null);
  const approvalRef = useRef<HTMLDivElement | null>(null);
  const stage = plan ? planStage(plan, runInFlight) : 'empty';

  // Focus follows changes that happen while the card is on screen, never its
  // first render: coming back to this screen leaves focus where the user put it.

  // A new plan: move focus to its summary so it is read out, and Tab reaches Run next.
  const planId = plan?.id;
  const shownPlan = useRef(planId);
  useEffect(() => {
    if (planId === shownPlan.current) return;
    shownPlan.current = planId;
    if (planId) headingRef.current?.focus();
  }, [planId]);

  // A step waits for approval: bring the question to the user if they were working here.
  const shownStage = useRef(stage);
  useEffect(() => {
    const was = shownStage.current;
    shownStage.current = stage;
    if (stage !== 'waiting' || was === 'waiting') return;
    const active = document.activeElement;
    if (!active || active === document.body || cardRef.current?.contains(active)) approvalRef.current?.focus();
  }, [stage]);

  // After an answer the card's buttons change; keep focus in the card.
  const wasAnswering = useRef<string | null>(null);
  useEffect(() => {
    if (wasAnswering.current && !answering) {
      const active = document.activeElement;
      if (!active || active === document.body || cardRef.current?.contains(active)) primaryRef.current?.focus();
    }
    wasAnswering.current = answering;
  }, [answering]);

  if (!plan) return null;
  const total = plan.steps.length;
  const guard = unguardedStep(plan);
  const line = stageLine(plan, stage, answers, stopped);
  const choosing = stage === 'ready' || stage === 'paused' || stage === 'running';
  const askCount = plan.steps.filter((s) => s.verdict !== 'block' && needsOk(s)).length;
  const blockCount = plan.steps.filter((s) => s.verdict === 'block').length;
  const made = new Date(plan.createdAt).toLocaleTimeString([], { hour: 'numeric', minute: '2-digit' });

  let primary: ReactNode = null;
  if (stage === 'ready' || stage === 'paused')
    primary = (
      <Button ref={primaryRef} variant="primary" icon={<PixelIcon name="play" />} disabled={Boolean(guard)} onClick={() => void run(plan.id)}>
        {stage === 'ready' ? 'Run plan' : 'Run the rest'}
      </Button>
    );
  else if (stage === 'running')
    primary = (
      <Button ref={primaryRef} variant="primary" loading>
        Running
      </Button>
    );
  else if (stage === 'finished' || stage === 'empty')
    primary = (
      <Button ref={primaryRef} variant={stage === 'finished' ? 'primary' : 'secondary'} icon={<PixelIcon name="plus" />} onClick={onNewRequest}>
        New request
      </Button>
    );

  return (
    <Panel as="section" aria-labelledby={headingId}>
      <div ref={cardRef} className="flex flex-col">
        <header className="flex flex-col gap-3 px-5 pt-5 pb-4">
          <h2 id={headingId} ref={headingRef} tabIndex={-1} className="font-display text-disp-1 text-ink">
            {plan.summary}
          </h2>
          {plan.reply && <ReplyBubble planId={plan.id} reply={plan.reply} />}
          <p className="text-[13px] leading-5 text-ink-muted">
            {FLOW}&apos;s plan, {total} {total === 1 ? 'step' : 'steps'}
            {askCount > 0 ? `, ${askCount} ${askCount === 1 ? 'needs' : 'need'} your OK` : ''}
            {blockCount > 0 ? `, ${blockCount} blocked by a hard limit` : ''}. Made at {made} by the {plan.model}.
          </p>
          {plan.reasoning && (
            <p className="text-[14px] leading-6 text-ink">
              <span className="mr-2 font-pixel text-px-1 text-ink-muted">Reasoning</span>
              {plan.reasoning}
            </p>
          )}
        </header>

        <div role="status" className="mx-px flex min-h-12 items-center gap-3 border-y border-ink bg-paper px-5 py-2">
          {line.orb ? <StatusOrb variant={line.orb} size={24} label={line.orb === 'spark' ? 'Waiting' : 'Working'} className="text-moss" /> : <PixelIcon name="agent" className="shrink-0 text-moss" />}
          <span className="min-w-0 text-[14px] leading-5 text-ink">{line.text}</span>
        </div>

        {total > 0 && (
          <ol role="list" aria-label="Steps" className="flex flex-col">
            {plan.steps.map((step, i) => {
              const answered = answers[step.id];
              const waiting = step.status === 'waiting-approval';
              const blocked = step.verdict === 'block';
              return (
                <li key={step.id} className={cn('mx-px flex gap-3 px-5 py-4', i > 0 && 'border-t border-rule', waiting && 'bg-paper')}>
                  <StepNumber n={i + 1} status={step.status} />
                  <div className="flex min-w-0 flex-1 flex-col gap-2">
                    <div className="flex flex-wrap items-start justify-between gap-x-3 gap-y-1">
                      <p className="min-w-0 flex-1 pt-1 text-[15px] leading-6 text-ink">
                        <span className="sr-only">
                          Step {i + 1} of {total}:{' '}
                        </span>
                        {step.title}
                      </p>
                      <span className="pt-1.5">
                        <StepStatus status={step.status} quiet={stage === 'ready' || stage === 'empty'} blocked={blocked} />
                      </span>
                    </div>
                    <VerdictLine step={step} />
                    {step.detail && <p className="text-[13px] leading-5 text-ink-muted">{step.detail}</p>}
                    <div className="flex flex-wrap items-center gap-2">
                      <span className="mr-1 font-pixel text-px-1 text-ink-muted">
                        <span className="sr-only">Tool: </span>
                        {step.tool}
                      </span>
                      <RiskTag risk={step.risk} />
                      {!blocked && needsOk(step) && <NeedsOk />}
                    </div>
                    {answered && !waiting && <ApprovalCard mode="agent" title={step.title} decision={answered === 'allowed' ? 'allow-once' : 'deny'} />}
                    {!blocked && <StepResult step={step} />}
                    {waiting && (
                      <div ref={approvalRef} tabIndex={-1} role="group" aria-label={`Step ${i + 1} needs your OK`} className="relative isolate mt-1">
                        <FrameLayer lg className="[--frame-fill:var(--paper-raised)]" />
                        <ApprovalCard
                          mode="agent"
                          title={step.title}
                          description={step.detail ?? RISK_MEANING[step.risk]}
                          detail={<ApprovalDetail label="Tool">{step.tool}</ApprovalDetail>}
                          risk={`${step.reason ?? WHY_ASK[step.risk]} Nothing happens until you choose.`}
                          busy={answering === step.id}
                          onDecide={(decision) => void answer(step, decision !== 'deny')}
                          className={ONCE_OR_DENY}
                        />
                      </div>
                    )}
                  </div>
                </li>
              );
            })}
          </ol>
        )}

        {guard && (
          <p className="flex items-start gap-2 border-t border-ink px-5 py-3 text-[13px] leading-5 text-ink">
            <PixelIcon name="warning" className="mt-[2px] shrink-0" />
            <span className="bg-mark px-1 text-on-mark [box-decoration-break:clone] [-webkit-box-decoration-break:clone]">
              Step {plan.steps.indexOf(guard) + 1} would {RISK_WORD[guard.risk].toLowerCase()} without stopping to ask, so {FLOW} will not run this plan.
            </span>
          </p>
        )}

        {error && (
          <p role="alert" className="flex items-start gap-2 border-t border-ink px-5 py-3 text-[13px] leading-5 text-ink">
            <PixelIcon name="warning" className="mt-[2px] shrink-0" />
            <span className="bg-mark px-1 text-on-mark [box-decoration-break:clone] [-webkit-box-decoration-break:clone]">{error}</span>
          </p>
        )}

        {primary && (
          <footer className="flex flex-col gap-3 border-t border-ink px-5 py-4">
            <div className="flex flex-wrap items-center gap-3">
              {primary}
              {stage === 'running' && (
                <Button
                  variant="secondary"
                  icon={<PixelIcon name="stop" />}
                  loading={stopping || stopped}
                  aria-keyshortcuts={execution === 'watch' ? 'Escape' : undefined}
                  onClick={() => void stop().then(() => primaryRef.current?.focus())}
                >
                  {stopping || stopped ? 'Stopping' : 'Stop'}
                </Button>
              )}
              {(stage === 'ready' || stage === 'paused') && (
                <Button variant="ghost" onClick={discard}>
                  Discard plan
                </Button>
              )}
            </div>
            {choosing && (
              <div className="flex flex-col gap-3 border-t border-rule pt-3">
                <div className="flex flex-wrap items-center gap-x-6 gap-y-3">
                  <ExecutionPicker value={execution} onChange={setExecution} disabled={stage === 'running'} />
                  <PermissionPicker
                    permission={permission}
                    label="Pauses"
                    disabled={stage === 'running'}
                    extra={
                      permission.mode === 'custom' ? (
                        <Button ref={rulesRef} size="sm" variant="ghost" icon={<PixelIcon name="sliders" />} disabled={stage === 'running'} onClick={() => setRulesOpen(true)}>
                          Edit rules
                        </Button>
                      ) : null
                    }
                  />
                </div>
                <p className="text-[13px] leading-5 text-ink-muted">
                  {EXECUTION_LINE[execution]} {HONEST_NOTE}
                </p>
                <PermissionLine mode={permission.mode} />
              </div>
            )}
          </footer>
        )}
        <CustomRulesDialog
          open={rulesOpen}
          onOpenChange={setRulesOpen}
          origin={rulesRef}
          rules={permission.rules}
          onChange={permission.setRules}
          seenTools={agent.seenTools()}
        />
      </div>
    </Panel>
  );
}

export function PlanningCard({ request }: { request: string }) {
  return (
    <Panel className="flex items-center gap-3 px-5 py-4">
      <div role="status" className="flex min-w-0 items-center gap-3">
        <StatusOrb variant="globe" size={24} label="Planning" className="shrink-0 text-moss" />
        <span className="min-w-0 text-[14px] leading-5 text-ink">
          {FLOW} is planning: <span className="text-ink-muted">{request}</span>
        </span>
      </div>
    </Panel>
  );
}
