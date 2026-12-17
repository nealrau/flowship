/*
 * Flow's plan, sized to fit the window: the summary with Run (or Stop, or New
 * request) beside it, the run choices or the live status in one bar, and the
 * numbered steps a page at a time, each with its risk in words and a clear
 * "Needs your OK" marker for anything that installs, deletes, sends, spends,
 * or changes settings. The reasoning swaps in for the steps on request. A
 * step that waits for approval asks in an alert dialog (StepApproval), so the
 * question reaches you on any Agent page.
 */
import { useContext, useEffect, useId, useRef, useState, type ReactNode } from 'react';
import type { AgentPlan, PlanStep, RiskLevel } from '@/bridge/types';
import { KillSwitchButton } from '@/components/kill-switch';
import { ApprovalDetail, ApprovalDialog } from '@ui/components/approval-card';
import { Button } from '@ui/components/button';
import { cn } from '@ui/components/cn';
import { FrameLayer, PixelGlyph, PixelSpinner } from '@ui/components/pixel';
import { StatusOrb } from '@ui/components/orb/status-orb';
import { PixelIcon } from '@ui/icons/PixelIcon';
import { Pager, useMeasuredPages } from '../pages';
import { FLOW } from './flow';
import { Panel, Tag } from './panel';
import { RISK_ICON, RISK_MEANING, RISK_WORD, needsOk } from './risk';
import { planStage, unguardedStep, type AgentController, type Answer, type PlanStage } from './use-agent';
import { EXECUTION_SHORT, ExecutionPicker, GhostRogueWarning, useAgentExecution } from './execution';
import { CustomRulesDialog } from './custom-rules';
import { PERMISSION_INFO, PermissionPicker, useAgentPermission } from './permission';
import { ReplyBubble } from './reply';
import { TaskFeed } from './task-feed';
import { MainContext } from '../context';
import { decide } from '@/lib/permissions';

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

function StepStatus({ status, quiet, blocked, denied }: { status: PlanStep['status']; quiet: boolean; blocked: boolean; denied: boolean }) {
  const base = 'flex shrink-0 items-center gap-1.5 font-pixel text-px-1';
  if (denied && status === 'skipped')
    return (
      <span className={cn(base, 'text-ink')}>
        <PixelIcon name="close" />
        you said no
      </span>
    );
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

/** "Name: reason" results (the chosen extension) split into what and why. */
function splitChoice(result: string): { name: string; why: string } | null {
  const m = /^([^:]{2,80}):\s+(.+)$/s.exec(result.trim());
  if (!m?.[1] || !m[2]) return null;
  const why = m[2].trim();
  return { name: m[1].trim(), why: why.charAt(0).toUpperCase() + why.slice(1) };
}

/** A step's result as one short line: "Browser: Safari", "Chosen: uBlock Origin Lite. Why: ...". */
function resultText(step: PlanStep): string | null {
  const result = step.result?.trim();
  if (!result) return null;
  if (step.tool === 'system.default_browser') return `Browser: ${result}`;
  const choice = step.tool === 'knowledge.extensions' ? splitChoice(result) : null;
  if (choice) return `Chosen: ${choice.name}. ${choice.why}`;
  return result;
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
      return { text: 'Not run yet.' };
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

/** The line under a step: what stopped it, what it found, why it waits, or what it does. */
function stepLine(step: PlanStep): { text: string; blocked: boolean } | null {
  if (step.verdict === 'block' && step.reason) return { text: step.reason, blocked: true };
  const result = resultText(step);
  if (result) return { text: result, blocked: false };
  if (step.verdict === 'pause' && step.reason && step.status === 'pending') return { text: step.reason, blocked: false };
  if (step.detail) return { text: step.detail, blocked: false };
  return null;
}

function StepRow({ step, n, total, stage, answer }: { step: PlanStep; n: number; total: number; stage: PlanStage; answer: Answer | undefined }) {
  const waiting = step.status === 'waiting-approval';
  const blocked = step.verdict === 'block';
  const line = stepLine(step);
  const pending = step.status === 'pending';
  return (
    <li className={cn('mx-px flex gap-3 border-t border-rule px-4 py-2.5 first:border-t-0', waiting && 'bg-paper')}>
      <StepNumber n={n} status={step.status} />
      <div className="flex min-w-0 flex-1 flex-col gap-1">
        <div className="flex items-start justify-between gap-x-3">
          <p className="line-clamp-1 min-w-0 flex-1 pt-1 text-[15px] leading-6 text-ink" title={step.title}>
            <span className="sr-only">
              Step {n} of {total}:{' '}
            </span>
            {step.title}
            <span className="sr-only">. Tool: {step.tool}.</span>
          </p>
          <span className="flex shrink-0 items-center gap-2 pt-1">
            <RiskTag risk={step.risk} />
            {pending && !blocked && needsOk(step) ? <NeedsOk /> : <StepStatus status={step.status} quiet={stage === 'ready' || stage === 'empty'} blocked={blocked} denied={answer === 'denied'} />}
          </span>
        </div>
        {line && (
          <p className={cn('line-clamp-2 text-[13px] leading-5', line.blocked ? 'text-ink' : 'text-ink-muted')} title={line.text}>
            {line.blocked && (
              <span className="mr-1.5 inline-flex items-center gap-1 font-pixel text-px-1 align-[-2px]">
                <PixelIcon name="lock" />
                Blocked
              </span>
            )}
            {line.text}
          </p>
        )}
      </div>
    </li>
  );
}

/** Steps follow the permission mode as it is now until they start (the executor re-checks them on Run). */
function usePlanView(raw: AgentPlan | null): AgentPlan | null {
  const permission = useAgentPermission();
  if (!raw || !permission.ready || !raw.steps.some((s) => s.verdict)) return raw;
  return {
    ...raw,
    steps: raw.steps.map((s) => {
      if (s.status !== 'pending') return s;
      const d = decide(s, permission.mode, permission.rules);
      return { ...s, verdict: d.verdict, reason: d.reason, needsApproval: d.verdict === 'pause' };
    }),
  };
}

export function PlanCard({ agent, onNewRequest }: { agent: AgentController; onNewRequest: () => void }) {
  const main = useContext(MainContext);
  const { runInFlight, answers, answering, error, run, discard, stop, stopping, stopped } = agent;
  const [execution, setExecution] = useAgentExecution();
  const permission = useAgentPermission();
  const [rulesOpen, setRulesOpen] = useState(false);
  const [why, setWhy] = useState(false);
  const rulesRef = useRef<HTMLButtonElement | null>(null);
  const plan = usePlanView(agent.plan);
  const headingId = useId();
  const reasoningId = useId();
  const stepsId = useId();
  const choicesLineId = useId();
  const cardRef = useRef<HTMLDivElement | null>(null);
  const headingRef = useRef<HTMLHeadingElement | null>(null);
  const primaryRef = useRef<HTMLButtonElement | null>(null);
  const listRef = useRef<HTMLOListElement | null>(null);
  const measureRef = useRef<HTMLOListElement | null>(null);
  const stage = plan ? planStage(plan, runInFlight) : 'empty';
  const steps = plan?.steps ?? [];
  // Rows differ in height (a result or a reason adds a line), so the pages come from measuring them.
  const paging = useMeasuredPages(steps.length, {
    listRef,
    measureRef,
    // The pager row, the card's frame, and the page's bottom padding.
    reserve: 24 + 8 + 46,
    resetKey: plan?.id ?? null,
    version: steps.map((s) => `${s.status}${s.verdict ?? ''}${s.result ?? ''}`).join('|') + permission.mode,
  });
  const at = steps.findIndex((s) => s.status === 'running' || s.status === 'waiting-approval');

  // Focus follows changes that happen while the card is on screen, never its
  // first render: coming back to this page leaves focus where the user put it.

  // A new plan: move focus to its summary so it is read out, and Tab reaches Run next.
  const planId = plan?.id;
  const shownPlan = useRef(planId);
  useEffect(() => {
    if (planId === shownPlan.current) return;
    shownPlan.current = planId;
    setWhy(false);
    if (planId) headingRef.current?.focus();
  }, [planId]);

  // The page of steps follows the step that is running or waiting.
  const { setPage, start: pageStart, end: pageEnd, page: pageNow } = paging;
  useEffect(() => {
    if (at < 0 || (at >= pageStart && at < pageEnd)) return;
    setPage(at < pageStart ? Math.max(1, pageNow - 1) : pageNow + 1);
  }, [at, pageStart, pageEnd, pageNow, setPage]);

  // After an answer or a stop the header's buttons change; keep focus in the card.
  const wasBusy = useRef(false);
  const busy = Boolean(answering) || stage === 'running';
  useEffect(() => {
    if (wasBusy.current && !busy) {
      const active = document.activeElement;
      if (!active || active === document.body || cardRef.current?.contains(active)) primaryRef.current?.focus();
    }
    wasBusy.current = busy;
  }, [busy]);

  if (!plan) return null;
  const total = steps.length;
  const guard = unguardedStep(plan);
  const line = stageLine(plan, stage, answers, stopped);
  const choosing = stage === 'ready' || stage === 'paused';
  const askCount = steps.filter((s) => s.verdict !== 'block' && needsOk(s)).length;
  const blockCount = steps.filter((s) => s.verdict === 'block').length;
  const made = new Date(plan.createdAt).toLocaleTimeString([], { hour: 'numeric', minute: '2-digit' });

  let actions: ReactNode = null;
  if (choosing)
    actions = (
      <>
        <Button ref={primaryRef} variant="primary" icon={<PixelIcon name="play" />} disabled={Boolean(guard)} onClick={() => void run(plan.id)}>
          {stage === 'ready' ? 'Run plan' : 'Run the rest'}
        </Button>
        <Button variant="ghost" onClick={discard}>
          Discard
        </Button>
      </>
    );
  else if (stage === 'running' || stage === 'waiting')
    actions = (
      <Button
        ref={primaryRef}
        variant="secondary"
        icon={<PixelIcon name="stop" />}
        loading={stopping || stopped}
        aria-keyshortcuts="Escape"
        onClick={() => void stop()}
      >
        {stopping || stopped ? 'Stopping' : 'Stop'}
      </Button>
    );
  if (stage === 'running' || stage === 'waiting')
    actions = (
      <>
        {actions}
        <KillSwitchButton tone="app" />
      </>
    );
  else
    actions = (
      <>
        {/* Smart Detection said this needs a saved API key (D81): one press to add it. */}
        {stage === 'empty' && main && /Code, Key and folder/.test(plan.summary) && (
          <Button variant="primary" icon={<PixelIcon name="key" />} onClick={() => main.go('code', { page: 'setup', focus: true })}>
            Add a key
          </Button>
        )}
        <Button ref={primaryRef} variant={stage === 'finished' ? 'primary' : 'secondary'} icon={<PixelIcon name="plus" />} onClick={onNewRequest}>
          New request
        </Button>
      </>
    );

  return (
    <Panel as="section" aria-labelledby={headingId}>
      <div ref={cardRef} className="flex flex-col">
        <header className="flex flex-col gap-2 px-4 pt-4 pb-3">
          <div className="flex flex-wrap items-start justify-between gap-x-4 gap-y-2">
            <h2 id={headingId} ref={headingRef} tabIndex={-1} className="min-w-0 flex-1 font-display text-disp-1 text-ink">
              {plan.summary}
            </h2>
            <div className="flex shrink-0 items-center gap-2">{actions}</div>
          </div>
          <p className="text-[13px] leading-5 text-ink-muted">
            {total} {total === 1 ? 'step' : 'steps'}
            {askCount > 0 ? `, ${askCount} ${askCount === 1 ? 'needs' : 'need'} your OK` : ''}
            {blockCount > 0 ? `, ${blockCount} blocked by a hard limit` : ''}. {made}
            <span className="hidden @xl:inline">, {plan.model}</span>.
            {plan.reasoning && (
              <>
                {' '}
                <button
                  type="button"
                  aria-expanded={why}
                  aria-controls={why ? reasoningId : stepsId}
                  onClick={() => setWhy((w) => !w)}
                  className="cursor-pointer text-ink underline decoration-1 underline-offset-4 hover:decoration-2"
                >
                  {why ? 'Show the steps' : 'Why this plan'}
                </button>
              </>
            )}
          </p>
          {plan.reply && <ReplyBubble planId={plan.id} reply={plan.reply} />}
        </header>

        <div className="mx-px flex min-h-11 flex-col justify-center gap-1.5 border-y border-ink bg-paper px-4 py-2">
          {choosing ? (
            <>
              <div className="flex flex-wrap items-center gap-x-5 gap-y-2">
                <ExecutionPicker value={execution} onChange={setExecution} compact="always" describedBy={choicesLineId} />
                <PermissionPicker
                  permission={permission}
                  label="Pauses"
                  compact="always"
                  describedBy={choicesLineId}
                  extra={
                    permission.mode === 'custom' ? (
                      <Button ref={rulesRef} size="sm" variant="ghost" icon={<PixelIcon name="sliders" />} onClick={() => setRulesOpen(true)}>
                        Rules
                      </Button>
                    ) : null
                  }
                />
              </div>
              <p id={choicesLineId} className="text-[13px] leading-5 text-ink-muted">
                {EXECUTION_SHORT[execution]} {PERMISSION_INFO[permission.mode].label}: {PERMISSION_INFO[permission.mode].line.charAt(0).toLowerCase()}
                {PERMISSION_INFO[permission.mode].line.slice(1)}
              </p>
              <GhostRogueWarning execution={execution} permission={permission.mode} />
            </>
          ) : (
            <div role="status" className="flex items-center gap-3">
              {line.orb ? <StatusOrb variant={line.orb} size={24} label={line.orb === 'spark' ? 'Waiting' : 'Working'} className="text-moss" /> : <PixelIcon name="agent" className="shrink-0 text-moss" />}
              <span className="min-w-0 text-[14px] leading-5 text-ink">{line.text}</span>
            </div>
          )}
        </div>

        {why && plan.reasoning ? (
          <p id={reasoningId} className="px-4 py-3 text-[14px] leading-6 text-ink">
            <span className="sr-only">Reasoning: </span>
            {plan.reasoning}
          </p>
        ) : (
          total > 0 && (
            <div className="relative">
              <ol ref={listRef} id={stepsId} role="list" aria-label="Steps" className="flex flex-col">
                {steps.slice(paging.start, paging.end).map((step, i) => (
                  <StepRow key={step.id} step={step} n={paging.start + i + 1} total={total} stage={stage} answer={answers[step.id]} />
                ))}
              </ol>
              {/* Every step once more, unseen and clipped to nothing, to measure where the pages break. */}
              <div aria-hidden className="pointer-events-none invisible absolute inset-x-0 top-0 h-0 overflow-hidden">
                <ol ref={measureRef} inert className="flex flex-col">
                  {steps.map((step, i) => (
                    <StepRow key={step.id} step={step} n={i + 1} total={total} stage={stage} answer={answers[step.id]} />
                  ))}
                </ol>
              </div>
            </div>
          )
        )}

        {plan.steps.some((s) => s.tool === 'screen.task' && s.status !== 'pending') && <TaskFeed planId={plan.id} />}

        {guard && (
          <p className="flex items-start gap-2 border-t border-ink px-4 py-2 text-[13px] leading-5 text-ink">
            <PixelIcon name="warning" className="mt-[2px] shrink-0" />
            <span className="bg-mark px-1 text-on-mark [box-decoration-break:clone] [-webkit-box-decoration-break:clone]">
              Step {steps.indexOf(guard) + 1} would {RISK_WORD[guard.risk].toLowerCase()} without stopping to ask, so {FLOW} will not run this plan.
            </span>
          </p>
        )}

        {error && (
          <p role="alert" className="flex items-start gap-2 border-t border-ink px-4 py-2 text-[13px] leading-5 text-ink">
            <PixelIcon name="warning" className="mt-[2px] shrink-0" />
            <span className="bg-mark px-1 text-on-mark [box-decoration-break:clone] [-webkit-box-decoration-break:clone]">{error}</span>
          </p>
        )}

        {!why && paging.pageCount > 1 && (
          <div className="border-t border-rule px-4 py-2">
            <Pager page={paging.page} pageCount={paging.pageCount} onPage={paging.setPage} label="Steps" />
          </div>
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

/**
 * A step that waits for your OK asks in an alert dialog: what it does, the
 * tool, and why it asks. Focus starts on Deny; Escape denies. Rendered by the
 * Agent screen on every page, so the question is never out of sight.
 */
export function StepApproval({ agent }: { agent: AgentController }) {
  const plan = agent.plan;
  const index = plan ? plan.steps.findIndex((s) => s.status === 'waiting-approval') : -1;
  const step = plan && index >= 0 ? plan.steps[index] : undefined;
  // Keep the last step on screen while the dialog leaves.
  const last = useRef<PlanStep | undefined>(step);
  if (step) last.current = step;
  const shown = step ?? last.current;
  if (!shown || !plan) return null;
  return (
    <ApprovalDialog
      open={Boolean(step)}
      mode="agent"
      title={`Step ${index + 1} of ${plan.steps.length}: ${shown.title}`}
      description={shown.detail ?? RISK_MEANING[shown.risk]}
      detail={<ApprovalDetail label="Tool">{shown.tool}</ApprovalDetail>}
      risk={shown.reason ?? WHY_ASK[shown.risk]}
      allowAlways={false}
      busy={agent.answering === shown.id}
      onDecide={(decision) => {
        if (step) void agent.answer(step, decision !== 'deny');
      }}
    />
  );
}

export function PlanningCard({ request }: { request: string }) {
  return (
    <Panel className="flex items-center gap-3 px-4 py-3">
      <div role="status" className="flex min-w-0 items-center gap-3">
        <StatusOrb variant="globe" size={24} label="Planning" className="shrink-0 text-moss" />
        <span className="min-w-0 text-[14px] leading-5 text-ink">
          {FLOW} is planning: <span className="text-ink-muted">{request}</span>
        </span>
      </div>
    </Panel>
  );
}
