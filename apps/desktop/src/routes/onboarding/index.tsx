/*
 * First launch onboarding. Flow, the assistant, introduces itself and sets
 * FlowShip up with the person in eight steps: hello, an account (sign in with
 * Google, or continue free), every permission in one
 * pass, the talk key, this computer (StepDevice, owned by the device area: the
 * performance choice, then the one pass that downloads everything it needs,
 * the speech model and the voices included), getting to know you (the
 * interview, ending with the wake word choice), one task per mode, and ready.
 *
 * Layout: a rail with the stepper beside the step (a 760 x 600 window in the
 * app), or the stepper on top on narrow screens; Back and Continue are always
 * in the footer, and every visited step can be revisited from the stepper.
 * A visited step that still needs something (a permission, the Globe key, a
 * download of the pass) is marked "needs attention" instead of done. The
 * downloads count only through the pass's plan (device_install_plan).
 *
 * In the browser preview everything comes from the mock bridge, and each step
 * says what is simulated. The browser preview also shows the speech bubble in
 * the window; in the app the real bubble panel appears at the bottom of the
 * screen. Preview extras: /onboarding/<step> opens a step directly, and
 * ?platform=windows shows the Windows wording.
 */
import { useCallback, useEffect, useRef, useState, type ReactNode } from 'react';
import { bridge } from '@/bridge';
import type { PermissionStatus } from '@/bridge/types';
import { SpeechBubble } from '@/components/speech-bubble';
import { currentRoute, navigate } from '@/lib/router';
import { useModels, useSystemInfo } from '@/lib/use-bridge';
import type { Settings } from '@/bridge/types';
import { LogoLockup } from '@art/ShipLogo';
import { Button } from '@ui/components/button';
import { cn } from '@ui/components/cn';
import { useReducedMotion } from '@ui/components/hooks';
import { Stepper, type StepItem } from '@ui/components/stepper';
import { PixelIcon } from '@ui/icons/PixelIcon';
import { initialMemory, OnboardingContext, type Memory, type OnboardingEnv, type Remember } from './context';
import { Problem, useMediaQuery } from './kit';
import { HelloStep } from './step-hello';
import { AccountStep } from './step-account';
import { KeyStep } from './step-key';
import { ModesStep } from './step-modes';
import { PermissionsStep } from './step-permissions';
import { ChatStep } from './step-chat';
import { StepDevice } from './step-device';
import { ReadyStep } from './step-ready';
import { useInstallPlan } from '@/routes/main/install-pass';
import { usePractice } from './use-practice';
import { APP, appendText, copyPlan, stepAttention, stepFromRoute, STEPS, stepTitle, type Platform, type StepId } from './steps';

/** Permissions from the bridge, re-checked whenever the window comes back to the front (after System Settings). */
function useLivePermissions(): PermissionStatus | null {
  const [status, setStatus] = useState<PermissionStatus | null>(null);
  useEffect(() => {
    let live = true;
    const refresh = () => {
      bridge.system
        .permissions()
        .then((next) => {
          if (live) setStatus(next);
        })
        .catch(() => {});
    };
    const onVisible = () => {
      if (document.visibilityState === 'visible') refresh();
    };
    refresh();
    const off = bridge.on('permissions', setStatus);
    window.addEventListener('focus', refresh);
    document.addEventListener('visibilitychange', onVisible);
    return () => {
      live = false;
      off();
      window.removeEventListener('focus', refresh);
      document.removeEventListener('visibilitychange', onVisible);
    };
  }, []);
  return status;
}

/** Settings, with a reload for changes the app made itself (the interview saves its answers in Rust). */
function useOnboardingSettings() {
  const [settings, setSettings] = useState<Settings | null>(null);
  const reload = useCallback(async () => {
    setSettings(await bridge.settings.get());
  }, []);
  useEffect(() => {
    void reload();
  }, [reload]);
  const update = useCallback(async (patch: Partial<Settings>) => {
    setSettings((s) => (s ? { ...s, ...patch } : s));
    setSettings(await bridge.settings.set(patch));
  }, []);
  return { settings, update, reload };
}

/** Browser preview only: ?platform=windows previews the Windows wording. */
function previewPlatform(): Platform | null {
  if (bridge.native) return null;
  const value = new URLSearchParams(window.location.search).get('platform');
  return value === 'windows' || value === 'macos' ? value : null;
}

function StepView({ step, onDeviceDone }: { step: StepId; onDeviceDone: () => void }): ReactNode {
  switch (step) {
    case 'hello':
      return <HelloStep />;
    case 'account':
      return <AccountStep />;
    case 'permissions':
      return <PermissionsStep />;
    case 'key':
      return <KeyStep />;
    case 'device':
      return <StepDevice onDone={onDeviceDone} />;
    case 'chat':
      return <ChatStep />;
    case 'modes':
      return <ModesStep />;
    case 'ready':
      return <ReadyStep />;
  }
}

export function Onboarding() {
  const native = bridge.native;
  const info = useSystemInfo();
  const permissions = useLivePermissions();
  const { settings, update: updateSettings, reload: reloadSettings } = useOnboardingSettings();
  const models = useModels();
  const install = useInstallPlan();
  const reduced = useReducedMotion();
  const wide = useMediaQuery('(min-width: 640px)');
  const [override] = useState(previewPlatform);
  const platform: Platform = override ?? info?.platform ?? 'macos';

  const [index, setIndex] = useState(() => Math.max(0, STEPS.indexOf(stepFromRoute(currentRoute()) ?? 'hello')));
  const [furthest, setFurthest] = useState(index);
  const [memory, setMemory] = useState<Memory>(initialMemory);
  const [message, setMessage] = useState('');
  const [finishing, setFinishing] = useState(false);
  const [finishProblem, setFinishProblem] = useState<string | null>(null);
  const headingRef = useRef<HTMLHeadingElement | null>(null);
  const scrollRef = useRef<HTMLDivElement | null>(null);
  const stageRef = useRef<HTMLDivElement | null>(null);
  const shownIndex = useRef(index);
  const step: StepId = STEPS[index] ?? 'hello';
  const last = index === STEPS.length - 1;

  const remember = useCallback(<K extends keyof Memory>(key: K, patch: Partial<Memory[K]> | ((previous: Memory[K]) => Memory[K])) => {
    setMemory((m) => {
      const next = typeof patch === 'function' ? (patch as (previous: Memory[K]) => Memory[K])(m[key]) : { ...m[key], ...patch };
      return { ...m, [key]: next };
    });
  }, []) as Remember;

  const announce = useCallback((text: string) => {
    // Clear first so the same words are announced again.
    setMessage('');
    window.setTimeout(() => setMessage(text), 40);
  }, []);

  const goToIndex = useCallback((i: number) => {
    const next = Math.min(STEPS.length - 1, Math.max(0, i));
    setIndex(next);
    setFurthest((f) => Math.max(f, next));
  }, []);
  const goTo = useCallback((id: StepId) => goToIndex(STEPS.indexOf(id)), [goToIndex]);

  // The practice microphone is open for business on the Practice step and the Scribe task.
  const practiceOn = (step === 'chat' && memory.chat.phase === 'ask') || (step === 'modes' && memory.modes.tab === 'scribe');
  const practice = usePractice(practiceOn, {
    onHistory: (entry) => {
      if (step === 'chat') {
        // In the app the words are pasted into the focused reply box; the preview writes them in itself.
        setMemory((m) => ({ ...m, chat: { ...m.chat, heard: entry, answer: native ? m.chat.answer : appendText(m.chat.answer, entry.text) } }));
      } else {
        setMemory((m) => ({ ...m, scribe: { entry, text: native ? m.scribe.text : appendText(m.scribe.text, entry.text) } }));
      }
      announce(`Typed: ${entry.text}`);
    },
    onHandsFree: () => {
      if (step === 'chat') announce('Hands-free is on. Tap again to finish.');
    },
    onCancelled: () => {
      if (step === 'chat') announce('Cancelled. Nothing was typed.');
    },
  });

  // Agent progress arrives as events while a plan runs.
  useEffect(
    () =>
      bridge.on('agent-plan', (plan) => {
        setMemory((m) => (m.agent.plan?.id === plan.id ? { ...m, agent: { ...m.agent, plan: copyPlan(plan) } } : m));
      }),
    [],
  );

  // Back after FlowShip stopped in the middle of setup: its own restart for a permission, macOS's
  // "Quit & Reopen" when Screen Recording is switched on (FlowShip is not told about that one), or
  // the person quitting. The same step again, and Flow says that it is back.
  const [resumed, setResumed] = useState(false);
  const [cameBack, setCameBack] = useState(false);
  useEffect(() => {
    void bridge.privacy
      .resumeStep()
      .then((saved) => {
        if (saved && saved !== 'hello' && (STEPS as readonly string[]).includes(saved)) {
          goTo(saved as StepId);
          setCameBack(true);
          announce(`${APP} restarted. Setup goes on where you left it.`);
        }
      })
      .catch(() => {})
      .finally(() => setResumed(true));
  }, [goTo, announce]);

  // Remember the step each time it changes, once the saved one was read (never before: the first
  // step must not overwrite it).
  useEffect(() => {
    if (!resumed || !native) return;
    void bridge.privacy.rememberStep(step).catch(() => {});
  }, [resumed, native, step]);

  // Keep the address on the current step in the browser preview, so a reload stays put.
  useEffect(() => {
    if (native || window.location.hash.startsWith('#/')) return;
    const path = index === 0 ? '/onboarding' : `/onboarding/${step}`;
    if (window.location.pathname !== path) window.history.replaceState(window.history.state, '', `${path}${window.location.search}`);
  }, [native, index, step]);

  // A new step: start at its top, move focus to its heading, and drop it in with a two-step move.
  useEffect(() => {
    if (shownIndex.current === index) return;
    shownIndex.current = index;
    scrollRef.current?.scrollTo({ top: 0 });
    headingRef.current?.focus({ preventScroll: true });
    if (!reduced) {
      stageRef.current?.animate([{ transform: 'translateY(8px)' }, { transform: 'translateY(0)' }], { duration: 120, easing: 'steps(2, end)' });
    }
  }, [index, reduced]);

  useEffect(() => {
    const previous = document.title;
    document.title = `Welcome to ${APP}`;
    return () => {
      document.title = previous;
    };
  }, []);

  const finish = async () => {
    setFinishing(true);
    setFinishProblem(null);
    try {
      await bridge.system.completeOnboarding();
      navigate('/app');
    } catch (error) {
      setFinishing(false);
      setFinishProblem(error instanceof Error && error.message ? error.message : `${APP} could not save that setup is done. Try again.`);
    }
  };

  // The plan changes with the choice made on the This Mac step: read it again whenever the step changes.
  const refreshPlan = install.refresh;
  useEffect(() => {
    void refreshPlan();
  }, [index, refreshPlan]);
  const attention = stepAttention({ permissions, settings, plan: install.plan, platform });
  const items: StepItem[] = STEPS.map((id, i) => {
    const title = stepTitle(id, platform);
    return {
      title: wide ? title : <span className="sr-only">{title}</span>,
      status: i === index || i > furthest ? undefined : attention[id] === false ? 'error' : 'complete',
    };
  });

  const env: OnboardingEnv = {
    native,
    platform,
    info,
    permissions,
    settings,
    updateSettings,
    reloadSettings,
    models,
    reduced,
    practice,
    memory,
    remember,
    announce,
    goTo,
    headingRef,
    cameBack,
  };

  const stepper = (
    <Stepper
      items={items}
      current={index}
      orientation={wide ? 'vertical' : 'horizontal'}
      clickable
      onStepChange={goToIndex}
      aria-label="Setup steps"
    />
  );

  return (
    <OnboardingContext.Provider value={env}>
      <div className="mx-auto flex h-dvh min-h-[440px] w-full max-w-[1040px] flex-col bg-paper text-ink sm:flex-row">
        {wide ? (
          <aside className="flex w-48 shrink-0 flex-col gap-8 overflow-y-auto border-r border-rule px-5 pt-6 pb-16">
            <LogoLockup />
            <nav aria-label="Onboarding">{stepper}</nav>
          </aside>
        ) : (
          <nav aria-label="Onboarding" className="shrink-0 border-b border-rule px-4 pt-4 pb-3">
            {stepper}
          </nav>
        )}

        <main className="flex min-h-0 min-w-0 flex-1 flex-col">
          <div ref={scrollRef} className="min-h-0 flex-1 overflow-y-auto">
            <div ref={stageRef} className="mx-auto w-full max-w-[640px] px-4 pt-6 pb-4 sm:px-8">
              <StepView step={step} onDeviceDone={() => goTo('chat')} />
            </div>
          </div>

          <footer className={cn('flex shrink-0 flex-col gap-2 border-t border-rule px-4 py-3 sm:px-8 sm:py-4', !native && 'max-sm:pb-12')}>
            {finishProblem && <Problem>{finishProblem}</Problem>}
            <div className="flex items-center gap-3">
              <Button onClick={() => goToIndex(index - 1)} disabled={index === 0} icon={<PixelIcon name="arrow-left" />}>
                Back
              </Button>
              <span aria-hidden className="font-pixel text-px-1 text-ink-faint sm:hidden">
                {index + 1} of {STEPS.length}
              </span>
              <span className="flex-1" />
              {last ? (
                <Button variant="primary" loading={finishing} onClick={() => void finish()} trailing={<PixelIcon name="arrow-right" />}>
                  Open {APP}
                </Button>
              ) : (
                <Button variant="primary" onClick={() => goToIndex(index + 1)} trailing={<PixelIcon name="arrow-right" />}>
                  Continue
                </Button>
              )}
            </div>
          </footer>
        </main>
      </div>

      {/* Browser preview: the bubble that the app shows as its own panel at the bottom of the screen. */}
      {!native && practice.snapshot.state !== 'hidden' && (
        <div className="pointer-events-none fixed inset-x-0 bottom-24 z-50 flex justify-center sm:left-48">
          <div className="pointer-events-auto">
            <SpeechBubble
              snapshot={practice.snapshot}
              getLevel={practice.getLevel}
              onStop={practice.stop}
              onCancel={practice.cancel}
              onUndo={() => void bridge.dictation.undo()}
            />
          </div>
        </div>
      )}

      <p aria-live="polite" className="sr-only">
        {message}
      </p>
    </OnboardingContext.Provider>
  );
}
