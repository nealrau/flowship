/*
 * The Agent task: "Use my settings and install an extension that is the best
 * ad blocker." Flow plans first (bridge.agent.plan), shows every step with its
 * risk in words, runs the safe steps (bridge.agent.run), and stops at the
 * install, which always waits for the person (ApprovalCard).
 *
 * Installs always ask (flowship-core agent.rs: anything but a read needs
 * approval), so this card offers Allow once and Deny only. ApprovalCard has no
 * prop to leave out "Always allow" yet, so it is hidden here with a selector;
 * if it ever shows, choosing it still counts as once.
 */
import { bridge } from '@/bridge';
import type { PlanStep, RiskLevel } from '@/bridge/types';
import { ApprovalCard, type ApprovalDecision } from '@ui/components/approval-card';
import { Button } from '@ui/components/button';
import { cn } from '@ui/components/cn';
import { FrameLayer, PixelGlyph, PixelSpinner } from '@ui/components/pixel';
import { PixelIcon } from '@ui/icons/PixelIcon';
import { useOnboarding } from './context';
import { Card, Label, Problem, SimulatedNote } from './kit';
import { copyPlan, FLOW } from './steps';

const RISK_WORDS: Record<RiskLevel, string> = {
  // flowship-core agent.rs: "Looks something up or opens something the user can close."
  read: 'changes nothing',
  change: 'changes something',
  install: 'installs',
  delete: 'deletes',
  send: 'sends',
  spend: 'spends money',
  settings: 'changes settings',
};

const STATUS_WORDS: Record<PlanStep['status'], string> = {
  pending: 'Not started',
  running: 'Running',
  'waiting-approval': 'Waiting for you',
  done: 'Done',
  skipped: 'Skipped',
  failed: 'Failed',
};

function errorText(error: unknown, fallback: string): string {
  return error instanceof Error && error.message ? error.message : typeof error === 'string' && error ? error : fallback;
}

/** A 24 px step marker whose shape carries the state, like the Stepper's. */
function StepMark({ step, index }: { step: PlanStep; index: number }) {
  const s = step.status;
  const frame =
    s === 'done'
      ? '[--frame-fill:var(--ink)]'
      : s === 'waiting-approval' || s === 'failed'
        ? '[--frame-fill:var(--mark)]'
        : s === 'pending' || s === 'skipped'
          ? '[--frame-fill:var(--paper-sunken)] [--frame-color:var(--ink-faint)]'
          : undefined;
  return (
    <span
      className={cn(
        'relative isolate grid size-6 shrink-0 place-items-center font-pixel text-px-1',
        s === 'done' ? 'text-paper' : s === 'waiting-approval' || s === 'failed' ? 'text-on-mark' : s === 'running' ? 'text-ink' : 'text-ink-faint',
      )}
    >
      <FrameLayer className={frame} />
      {s === 'done' ? (
        <PixelIcon name="check" />
      ) : s === 'running' ? (
        <PixelSpinner />
      ) : s === 'waiting-approval' || s === 'failed' ? (
        <PixelGlyph name="bang" />
      ) : s === 'skipped' ? (
        <PixelIcon name="minus" />
      ) : (
        <span aria-hidden>{index + 1}</span>
      )}
      <span className="sr-only">{STATUS_WORDS[s]}</span>
    </span>
  );
}

function RiskWords({ step }: { step: PlanStep }) {
  const words = RISK_WORDS[step.risk];
  if (!step.needsApproval) return <span className="font-pixel text-px-1 text-ink-muted">{words}</span>;
  return (
    <span className="flex items-center gap-1 font-pixel text-px-1 text-ink">
      <PixelIcon name="warning" />
      <span className="bg-mark px-1 text-on-mark">{words}, asks you first</span>
    </span>
  );
}

export function AgentTask() {
  const { memory, remember, native, platform, info, announce } = useOnboarding();
  const agent = memory.agent;
  const plan = agent.plan;
  const waiting = plan?.steps.find((s) => s.status === 'waiting-approval');
  const started = plan?.steps.some((s) => s.status !== 'pending') ?? false;
  const finished = plan ? plan.steps.every((s) => s.status === 'done' || s.status === 'skipped' || s.status === 'failed') : false;
  const decided = plan?.steps.find((s) => s.needsApproval && (s.status === 'done' || s.status === 'skipped'));
  // Agent plans with Apple's on-device model. The preview simulates it everywhere.
  const unavailable =
    native && (platform === 'windows' || (info !== null && info.appleIntelligence !== 'available'))
      ? platform === 'windows'
        ? "Agent plans with Apple's on-device model, which Windows does not have, so this task is Mac only for now."
        : info?.appleIntelligence === 'disabled'
          ? 'Agent plans with Apple Intelligence, which is off on this Mac. Turn it on in System Settings, then come back to this step.'
          : 'Agent plans with Apple Intelligence, which this Mac does not support, so Agent stays off. Scribe and Code still work.'
      : null;

  const ask = async () => {
    remember('agent', { planning: true, error: null, plan: null, decision: null });
    try {
      const next = await bridge.agent.plan(agent.request);
      remember('agent', { plan: copyPlan(next), planning: false });
      announce(`${FLOW} made a plan with ${next.steps.length} steps.`);
    } catch (error) {
      remember('agent', { planning: false, error: errorText(error, `${FLOW} could not make a plan.`) });
    }
  };

  const run = async () => {
    if (!plan) return;
    remember('agent', { running: true, error: null });
    try {
      const next = await bridge.agent.run(plan.id);
      remember('agent', (a) => ({ ...a, running: false, plan: copyPlan(next) }));
      if (next.steps.some((s) => s.status === 'waiting-approval')) announce(`${FLOW} is waiting for your answer before it installs anything.`);
    } catch (error) {
      remember('agent', { running: false, error: errorText(error, 'The plan stopped.') });
    }
  };

  const decide = async (choice: ApprovalDecision) => {
    if (!plan || !waiting) return;
    // Installs always ask, so "always" is never offered; if it is chosen anyway it counts as once.
    const decision: ApprovalDecision = choice === 'deny' ? 'deny' : 'allow-once';
    remember('agent', { deciding: true, error: null });
    try {
      const step = decision === 'deny' ? await bridge.agent.deny(plan.id, waiting.id) : await bridge.agent.approve(plan.id, waiting.id);
      remember('agent', (a) => ({
        ...a,
        deciding: false,
        decision,
        plan: a.plan ? { ...a.plan, steps: a.plan.steps.map((s) => (s.id === step.id ? { ...step } : s)) } : a.plan,
      }));
      announce(decision === 'deny' ? 'Denied. Nothing was installed.' : 'Allowed once.');
    } catch (error) {
      remember('agent', { deciding: false, error: errorText(error, `Your answer did not reach ${FLOW}.`) });
    }
  };

  const reset = () => remember('agent', { plan: null, decision: null, error: null, planning: false, running: false });

  return (
    <div className="flex flex-col gap-4">
      <p className="text-[14px] leading-5 text-ink">
        Ask {FLOW} to do a small job on your Mac. It plans first and never installs anything without you.
      </p>

      <Card quiet className="flex items-start gap-3 p-4">
        <PixelIcon name="user" className="mt-[2px] shrink-0 text-ink-muted" />
        <p className="min-w-0 text-[15px] leading-6 text-ink">
          <span className="sr-only">Your request: </span>
          <q>{agent.request}</q>
        </p>
      </Card>

      {unavailable ? (
        <p className="text-[14px] leading-5 text-ink-muted">{unavailable}</p>
      ) : (
        !plan && (
          <Button variant="secondary" className="self-start" loading={agent.planning} onClick={() => void ask()} icon={<PixelIcon name="agent" />}>
            {agent.planning ? `${FLOW} is planning` : `Ask ${FLOW}`}
          </Button>
        )
      )}

      {plan && (
        <Card lg className="flex flex-col gap-4 p-5">
          <div className="flex flex-col gap-1">
            <Label>{FLOW}'s plan</Label>
            <p className="text-[15px] leading-6 text-ink">{plan.summary}</p>
            {plan.reasoning && <p className="text-[13px] leading-5 text-ink-muted">{plan.reasoning}</p>}
          </div>
          <ol className="flex flex-col gap-3" aria-label="Plan steps">
            {plan.steps.map((step, i) => (
              <li key={step.id} className="flex items-start gap-3">
                <StepMark step={step} index={i} />
                <div className="flex min-w-0 flex-col gap-1 pt-[2px]">
                  <p className="flex flex-wrap items-center gap-x-3 gap-y-1">
                    <span className="text-[14px] leading-5 text-ink">{step.title}</span>
                    <RiskWords step={step} />
                  </p>
                  {step.detail && <p className="text-[13px] leading-5 text-ink-muted">{step.detail}</p>}
                  {step.result && <p className="text-[13px] leading-5 text-ink">{step.result}</p>}
                </div>
              </li>
            ))}
          </ol>
          <p className="text-[13px] leading-5 text-ink-muted">
            {native ? `Planned by the ${plan.model}, on this Mac.` : `In the app, the ${plan.model} plans this on your Mac.`} Steps that change
            nothing run on their own; anything that installs, deletes, sends, spends, or changes settings waits for you.
          </p>
          {!started && (
            <div className="flex flex-col gap-2">
              <Button variant="primary" className="self-start" loading={agent.running} onClick={() => void run()} icon={<PixelIcon name="play" />}>
                Run the plan
              </Button>
              <p className="text-[13px] leading-5 text-ink-muted">
                {native
                  ? "Running it opens your browser's extension store. Nothing installs unless you click Get there yourself."
                  : "In the app, running it opens your browser's extension store. Nothing installs unless you click Get there yourself."}
              </p>
            </div>
          )}
          {started && !waiting && !finished && (
            <p className="flex items-center gap-2 font-pixel text-px-1 text-ink-muted">
              <PixelSpinner />
              Working through the plan
            </p>
          )}
        </Card>
      )}

      {waiting && (
        <Card lg shadow>
          <ApprovalCard
            mode="agent"
            title={waiting.title}
            description={waiting.detail}
            risk="Installing software changes your Mac, so this step always waits for you."
            busy={agent.deciding}
            onDecide={(choice) => void decide(choice)}
            className="[&>div:last-child>button:nth-of-type(2)]:hidden"
          />
        </Card>
      )}

      {decided && agent.decision && (
        <div className="flex flex-col gap-2">
          <ApprovalCard mode="agent" title={decided.title} decision={agent.decision} />
          {/* An allowed step shows its result in the plan above; a denied one has none, so say it here. */}
          {agent.decision === 'deny' && <p className="text-[14px] leading-5 text-ink">Skipped. Nothing was installed.</p>}
        </div>
      )}

      {agent.error && <Problem>{agent.error}</Problem>}

      {finished && (
        <Button size="sm" variant="ghost" className="self-start" onClick={reset} icon={<PixelIcon name="refresh" />}>
          Try it again
        </Button>
      )}

      <SimulatedNote>{FLOW}'s plan and results are canned, no browser opens, and nothing is installed.</SimulatedNote>
    </div>
  );
}
