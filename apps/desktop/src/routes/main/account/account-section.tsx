/*
 * Settings, Account and plan (idea 8). Owner: builder-paid.
 * Free needs no account. Signing in (with Google, in the browser) is only
 * needed to buy Premium; the purchase happens on Stripe's page.
 */
import { useState, type ReactNode } from 'react';
import { Button } from '@ui/components/button';
import { PixelIcon } from '@ui/icons/PixelIcon';
import { PLANS, PlanBadge } from '@ui/PlanBadge';
import { bridge } from '@/bridge';
import { useMain } from '../context';
import { CopyButton, MarkNote, Note, Panel, Rule, copyText } from '../kit';
import { SettingsPageBody } from '../pages';
import { pageTitleId } from '../routes';
import { RunsWhere } from '../runs-where';
import { usePlan } from './use-plan';
import { PREMIUM, PREMIUM_ROUTE, PREMIUM_ROUTE_WORDS, premiumRunsOn } from '@/lib/model-names';
import { NameWithPlan } from './name-with-plan';
import { AccountPlanLogo } from './plan-logo';
import { AccountBadge } from './account-badge';
import { UsernameField } from './username-field';
import { usePhoto } from './use-photo';

/** The account number, with a copy button and what it is for. The service keeps no name or email. */
export function AccountNumber({ id }: { id: string }) {
  return (
    <div className="flex flex-col gap-1.5">
      <div className="flex flex-wrap items-center gap-2">
        <span className="text-[13px] leading-5 text-ink-muted">Account number</span>
        <code className="font-mono text-[13px] leading-5 text-ink">{id}</code>
        <CopyButton onCopy={() => copyText(id)} ariaLabel="Copy your account number" />
      </div>
      <p className="text-[13px] leading-5 text-ink-muted">FlowShip finds your account by this number, for example to give it Premium. It holds no name or email.</p>
    </div>
  );
}

function PlanCard({ which, current, children }: { which: 'free' | 'premium'; current: boolean; children?: ReactNode }) {
  const p = PLANS[which];
  return (
    <Panel tone={current ? 'raised' : 'quiet'} className="flex flex-1 basis-64 flex-col gap-3 px-4 py-4">
      <div className="flex items-baseline justify-between gap-3">
        <h3 className="flex items-center gap-2 font-display text-disp-1 text-ink">
          {which === 'premium' ? <PlanBadge plan="premium" /> : p.name}
        </h3>
        <span className="font-pixel text-px-1 text-ink">{p.price}</span>
      </div>
      <ul className="flex flex-col gap-1.5">
        {p.points.map((point) => (
          <li key={point} className="flex items-start gap-2 text-[13px] leading-5 text-ink-muted">
            <PixelIcon name="check" className="mt-[2px] shrink-0 text-ink" />
            <span>{point}</span>
          </li>
        ))}
      </ul>
      {current && <p className="font-pixel text-px-1 text-ink">Your plan</p>}
      {children}
    </Panel>
  );
}

/** Where the Account and plan page runs, after the General heading. */
export function AccountMarker() {
  return <RunsWhere where="cloud" what={`Premium sends Agent and Flow requests ${PREMIUM_ROUTE_WORDS}`} />;
}

export function AccountSection() {
  const { settings } = useMain();
  const { view, setView } = usePlan();
  const photo = usePhoto(view);
  const [busy, setBusy] = useState<'' | 'sign-in' | 'sign-out' | 'checkout' | 'manage'>('');
  const [problem, setProblem] = useState('');
  const [hint, setHint] = useState('');
  const name = settings?.displayName.trim() ?? '';
  const signedIn = view?.signedIn ?? false;
  const premium = view?.plan === 'premium';
  const available = view?.available ?? true;
  // A renewal Stripe could not collect: the plan still exists, so the card is fixed in Manage plan, never bought twice.
  const paymentNeeded = !premium && (view?.status === 'past_due' || view?.status === 'unpaid');

  const run = async (what: typeof busy, action: () => Promise<unknown>, after?: string) => {
    setBusy(what);
    setProblem('');
    setHint('');
    try {
      const result = await action();
      if (result && typeof result === 'object' && 'signedIn' in result) setView(result as never);
      if (after) setHint(after);
    } catch (error) {
      setProblem(error instanceof Error ? error.message : String(error));
    } finally {
      setBusy('');
    }
  };

  return (
    <SettingsPageBody
      titleId={pageTitleId('account')}
      title="Account and plan"
      description="Free needs no account. An account is only for buying Premium."
    >
      <Panel tone="quiet" className="flex flex-col gap-3 px-4 py-4">
        {!view ? (
          <p className="text-[14px] leading-6 text-ink-muted">Checking your plan.</p>
        ) : !signedIn ? (
          <>
            <p className="text-[14px] leading-6 text-ink">You are on Free. You bring your own key, and no account is needed.</p>
            {available ? (
              <div className="flex flex-wrap items-center gap-3">
                <Button variant="primary" disabled={busy !== ''} onClick={() => void run('sign-in', () => bridge.plan.signIn())}>
                  <PixelIcon name="app-google" />
                  {busy === 'sign-in' ? 'Finish in your browser' : 'Sign in with Google'}
                </Button>
                <span className="text-[13px] leading-5 text-ink-muted">Opens your browser. Sign in there, then come back.</span>
              </div>
            ) : (
              <Note>Accounts and Premium open soon in this version of FlowShip.</Note>
            )}
          </>
        ) : (
          <>
            {premium && (
              <div className="flex">
                <AccountPlanLogo plan={view.plan} />
              </div>
            )}
            <div className="flex flex-wrap items-center gap-3">
              <AccountBadge view={view} photo={photo} size={48} />
              <p className="text-[14px] leading-6 text-ink">
                <NameWithPlan name={name || 'Signed in'} plan={view.plan} />
              </p>
            </div>
            <UsernameField username={view.username} onSave={(username) => bridge.plan.setUsername(username)} onSaved={setView} />
            <p className="text-[14px] leading-6 text-ink-muted">
              {premium && view.grant
                ? `Premium is active, given by FlowShip. Agent and Flow use ${PREMIUM.strong.name} and ${PREMIUM.fast.name}, Premium’s models, when no key is marked In use.`
                : premium
                ? `Premium is active. Agent and Flow use ${PREMIUM.strong.name} and ${PREMIUM.fast.name}, Premium’s models, when no key is marked In use.`
                : view.status === 'processing'
                  ? 'Your payment is being processed. Premium turns on as soon as it clears, which can take a few days.'
                  : paymentNeeded
                  ? 'Your last payment did not go through. Update your card in Manage plan, and Premium turns back on.'
                  : view.status === 'canceled'
                  ? 'Your Premium plan ended. You are on Free.'
                  : 'You are on Free. Get Premium to use Agent and Flow without a key.'}
            </p>
            {view.pace && (
              <Note icon="clock">
                {view.pace}
                {view.pace.includes(PREMIUM.fast.name) && <span className="block text-ink-muted">{premiumRunsOn(PREMIUM.fast)}</span>}
              </Note>
            )}
            {view.accountId && <AccountNumber id={view.accountId} />}
            <Rule />
            <div className="flex flex-wrap items-center gap-2">
              {view.canManage ? (
                <Button variant={premium ? 'secondary' : 'primary'} disabled={busy !== ''} onClick={() => void run('manage', () => bridge.plan.manage(), 'Your plan opened in the browser.')}>
                  <PixelIcon name="external" />
                  Manage plan
                </Button>
              ) : null}
              {!premium && view.status !== 'processing' && !paymentNeeded && (
                <Button variant="primary" disabled={busy !== ''} onClick={() => void run('checkout', () => bridge.plan.checkout(), 'Checkout opened in your browser. Premium shows here when the payment is done.')}>
                  <PixelIcon name="external" />
                  Get Premium, {PLANS.premium.price}
                </Button>
              )}
              <Button variant="ghost" disabled={busy !== ''} onClick={() => void run('sign-out', () => bridge.plan.signOut())}>
                Sign out
              </Button>
            </div>
          </>
        )}
        {hint && <Note icon="info">{hint}</Note>}
        {problem && <MarkNote>{problem}</MarkNote>}
      </Panel>

      <div className="flex flex-wrap gap-4">
        <PlanCard which="free" current={Boolean(view) && !premium} />
        <PlanCard which="premium" current={premium} />
      </div>
      {/* Under the cards, not in them: the Premium card keeps its three short lines. */}
      <Note icon="info">{PREMIUM_ROUTE}</Note>
      <Note>
        Premium covers Agent and Flow; Code mode stays on your own key. It never bills more than its price, plus tax where it applies. Heavy use means more than about 170 Agent steps a day, and one step can carry up to 200 KB of text and 6 images. The Pricing part of the FlowShip site shows how pacing works.
      </Note>
    </SettingsPageBody>
  );
}
