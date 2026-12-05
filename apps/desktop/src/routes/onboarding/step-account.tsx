/*
 * Step 2, Account: sign in with Google, or continue free (idea 8, profiles).
 * Two choices of equal standing. Continue free makes no account and sends
 * nothing. Signing in uses the same browser sign-in as Settings; after it the
 * step shows the pixel avatar (the Google photo, through the service), the
 * @username with a field to change it, and Continue in the footer. Nothing
 * here blocks the setup: a failed sign-in, or a service that cannot be
 * reached, still lets the person continue free.
 */
import { useEffect, useState } from 'react';
import { bridge } from '@/bridge';
import type { AccountView, PlanBridge } from '@/bridge/areas/plan';
import { Button } from '@ui/components/button';
import { PixelIcon } from '@ui/icons/PixelIcon';
import { AccountBadge } from '../main/account/account-badge';
import { usePhoto } from '../main/account/use-photo';
import { UsernameField } from '../main/account/username-field';
import { useOnboarding } from './context';
import { FlowSays } from './flow-says';
import { Card, Problem } from './kit';
import { APP, STEPS, type StepId } from './steps';

/** Every sentence of the step, in one place. */
export const ACCOUNT_LINES = {
  title: 'An account, or free.',
  muted: 'Your choice.',
  say: 'Sign in to keep your username and photo on every computer. Free needs no account and sends nothing.',
  signIn: 'Sign in with Google',
  free: 'Continue free',
  waiting: 'Finish in your browser, then come back.',
  failed: 'Could not sign in. You can continue free and sign in later in Settings.',
  closed: 'Accounts are not open yet in this version. You can continue free.',
  done: `You are signed in. Signing in to ${APP} on another computer brings this back.`,
} as const;

/** The step after this one: Continue free goes straight there. */
export const AFTER_ACCOUNT: StepId = STEPS[STEPS.indexOf('account') + 1]!;

/** Runs the browser sign-in. Never throws: a failure is one plain sentence, and the person can still continue free. */
export async function trySignIn(plan: Pick<PlanBridge, 'signIn'>): Promise<{ view: AccountView | null; problem: string | null }> {
  try {
    const view = await plan.signIn();
    return view.signedIn ? { view, problem: null } : { view: null, problem: ACCOUNT_LINES.failed };
  } catch {
    return { view: null, problem: ACCOUNT_LINES.failed };
  }
}

export interface AccountStepViewProps {
  view: AccountView | null;
  photo: Uint8Array | null;
  busy: boolean;
  problem: string | null;
  onSignIn: () => void;
  onFree: () => void;
  onSaveUsername: (username: string) => Promise<AccountView>;
  onSaved: (view: AccountView) => void;
}

/** What the step shows. No hooks of its own, so the tests can read and press it. */
export function AccountStepView({ view, photo, busy, problem, onSignIn, onFree, onSaveUsername, onSaved }: AccountStepViewProps) {
  const signedIn = Boolean(view?.signedIn);
  const closed = view?.available === false;
  return (
    <div className="flex flex-col gap-6">
      <FlowSays id="account" title={ACCOUNT_LINES.title} muted={ACCOUNT_LINES.muted} say={[ACCOUNT_LINES.say]} />
      {signedIn ? (
        <Card as="section" className="flex flex-col gap-4 p-5" lg>
          <AccountBadge view={view} photo={photo} size={64} />
          <p className="text-[14px] leading-5 text-ink-muted">{ACCOUNT_LINES.done}</p>
          <UsernameField username={view?.username ?? null} onSave={onSaveUsername} onSaved={onSaved} />
        </Card>
      ) : (
        <Card as="section" className="flex flex-col gap-4 p-5" lg>
          <h2 className="sr-only">Choose</h2>
          <div className="flex flex-wrap items-center gap-3">
            <Button variant="secondary" size="lg" disabled={busy || closed} loading={busy} onClick={onSignIn} icon={<PixelIcon name="app-google" />}>
              {ACCOUNT_LINES.signIn}
            </Button>
            <Button variant="secondary" size="lg" onClick={onFree}>
              {ACCOUNT_LINES.free}
            </Button>
          </div>
          {busy && <p className="text-[13px] leading-5 text-ink-muted">{ACCOUNT_LINES.waiting}</p>}
          {closed && !problem && <p className="text-[13px] leading-5 text-ink-muted">{ACCOUNT_LINES.closed}</p>}
          {problem && <Problem>{problem}</Problem>}
        </Card>
      )}
    </div>
  );
}

export function AccountStep() {
  const { goTo } = useOnboarding();
  const [view, setView] = useState<AccountView | null>(null);
  const [busy, setBusy] = useState(false);
  const [problem, setProblem] = useState<string | null>(null);
  const photo = usePhoto(view);

  // What the app last heard, without asking the service (nothing is sent before the person chooses).
  useEffect(() => {
    let live = true;
    void bridge.plan
      .status()
      .then((v) => {
        if (live) setView(v);
      })
      .catch(() => {});
    const off = bridge.on('plan', (v) => setView(v));
    return () => {
      live = false;
      off();
    };
  }, []);

  const signIn = async () => {
    setBusy(true);
    setProblem(null);
    const result = await trySignIn(bridge.plan);
    setBusy(false);
    if (result.view) setView(result.view);
    setProblem(result.problem);
  };

  return (
    <AccountStepView
      view={view}
      photo={photo}
      busy={busy}
      problem={problem}
      onSignIn={() => void signIn()}
      onFree={() => goTo(AFTER_ACCOUNT)}
      onSaveUsername={(username) => bridge.plan.setUsername(username)}
      onSaved={setView}
    />
  );
}
