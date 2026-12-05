/*
 * Pricing (idea 8): the two plans, and the sign-in and manage-plan flow.
 * Free needs no account. Premium needs an account (Sign in with Google), and
 * the purchase happens on Stripe's own checkout page. The site talks to the
 * FlowShip cloud service (services/cloud): the one at VITE_CLOUD_URL if a build
 * sets it, the local one while developing, FlowShip's own otherwise. While the
 * service says Premium is closed, the buttons say Premium opens soon.
 * Plan text is shared with the app (PLANS in @ui/PlanBadge). Owner: builder-paid.
 */
import { useEffect, useState, type ReactNode } from 'react';
import { PLANS } from '@ui/PlanBadge';
import { PixelAvatar } from '@ui/components/pixel-avatar';
import { PremiumLogo } from '@art/PremiumLogo.tsx';
import { brand, CLOUD_URL, links, models, premiumRoute } from '@site/brand';
import { useSound } from '@site/lib/sound';
import { PxButton, PxLink } from '@site/components/px';
import { Icon } from '@site/components/icon';

const CLOUD: string = (import.meta.env.VITE_CLOUD_URL as string | undefined)?.replace(/\/$/, '') || (import.meta.env.DEV ? 'http://localhost:8787' : CLOUD_URL);
const PRICING_DOC = `${links.source}/blob/${brand.channels.stable.branch}/docs/pricing.md`;

interface Account {
  signedIn: boolean;
  plan: 'free' | 'premium';
  status?: string | null;
  canManage?: boolean;
  /** The account number (acct_ and 32 letters and digits); FlowShip gives Premium by it. */
  account?: string;
  /** Premium given by FlowShip, not bought. */
  grant?: boolean;
  /** The @username without "@". */
  username?: string | null;
  /** True when the service can show the account's Google photo (GET /account/photo). */
  hasPhoto?: boolean;
}

/**
 * The signed-in account: the pixel avatar and the @username. The photo comes
 * from the service with the session cookie (it fetches it from Google and
 * keeps no copy), as an object URL that is let go when this leaves the page.
 * No photo, a 204 or any failure shows the letter tile.
 */
export function AccountProfile({ username, hasPhoto, cloud = CLOUD }: { username: string | null; hasPhoto: boolean; cloud?: string }) {
  const [src, setSrc] = useState<string | null>(null);
  useEffect(() => {
    if (!hasPhoto || !cloud) return;
    let live = true;
    let url: string | null = null;
    (async () => {
      try {
        const res = await fetch(`${cloud}/account/photo`, { credentials: 'include' });
        if (!res.ok || res.status === 204) return;
        const blob = await res.blob();
        if (!live || !blob.size) return;
        url = URL.createObjectURL(blob);
        setSrc(url);
      } catch {
        /* the letter tile stays */
      }
    })();
    return () => {
      live = false;
      if (url) URL.revokeObjectURL(url);
    };
  }, [hasPhoto, cloud]);
  return (
    <div className="flex items-center gap-3">
      <PixelAvatar src={src} username={username} size={48} />
      {username && <span className="font-pixel text-[16px] text-ink">@{username}</span>}
    </div>
  );
}

/** The account number with a copy button and what it is for. The service keeps no name or email. */
export function AccountNumber({ id }: { id: string }) {
  const [copied, setCopied] = useState('');
  const copy = async () => {
    try {
      await navigator.clipboard.writeText(id);
      setCopied('Copied.');
    } catch {
      // The clipboard can be unavailable: select the number so Command C still works.
      const node = document.getElementById('flowship-account-number');
      const range = document.createRange();
      if (node) {
        range.selectNodeContents(node);
        window.getSelection()?.removeAllRanges();
        window.getSelection()?.addRange(range);
      }
      setCopied('Selected. Press Command C to copy.');
    }
  };
  return (
    <div className="grid gap-2">
      <div className="flex flex-wrap items-center gap-3">
        <span className="text-[14px] leading-5 text-ink-muted">Account number</span>
        <code id="flowship-account-number" className="font-mono text-[14px] leading-5 text-ink">
          {id}
        </code>
        <PxButton variant="secondary" size="sm" onClick={() => void copy()} aria-label="Copy your account number">
          Copy
        </PxButton>
        <span role="status" className="text-[14px] leading-5 text-ink-muted">
          {copied}
        </span>
      </div>
      <p className="text-[14px] leading-5 text-ink-muted">FlowShip finds your account by this number, for example to give it Premium. It holds no name or email.</p>
    </div>
  );
}

type Reach = 'checking' | 'ready' | 'no-sign-in' | 'offline';

/** One notice from the address the service sent the browser back to. */
function returnNotice(): string {
  if (typeof window === 'undefined') return '';
  const q = new URLSearchParams(window.location.search);
  if (q.get('premium') === 'welcome') return 'Thank you. Premium turns on as soon as Stripe confirms the payment, usually within seconds.';
  if (q.get('signin') === 'failed') return 'Sign-in did not finish. Try again.';
  return '';
}

/**
 * The Premium logo on the Premium card: variant A (FLOWSHIP and a PREMIUM plate,
 * 351 px) where the card is wide enough, from the lg breakpoint; the stacked
 * variant B (201 px) on narrower cards, where A would not fit.
 */
export function PremiumCardLogo() {
  return (
    <>
      <span className="hidden lg:inline-block">
        <PremiumLogo variant="A" size="md" />
      </span>
      <span className="inline-block lg:hidden">
        <PremiumLogo variant="B" size="md" />
      </span>
    </>
  );
}

/**
 * What the Premium card offers, by the account's state: wait for the service,
 * sign in, wait for a payment that is still processing, manage the plan, or buy it.
 */
export function PremiumAction({
  reach,
  account,
  busy,
  onSignIn,
  onPost,
}: {
  reach: Reach;
  account: Account | null;
  busy: boolean;
  onSignIn: () => void;
  onPost: (path: string) => void;
}): ReactNode {
  if (reach !== 'ready') {
    return <p className="text-[16px] leading-6 text-ink-muted">{reach === 'checking' ? 'Checking.' : 'Premium opens soon. Free works today.'}</p>;
  }
  if (!account?.signedIn) {
    return (
      <div className="grid gap-2">
        <PxButton variant="primary" onClick={onSignIn}>
          <Icon name="app-google" />
          Sign in with Google
        </PxButton>
        <p className="text-[14px] leading-5 text-ink-muted">Buying Premium needs an account. Free does not.</p>
      </div>
    );
  }
  if (account.status === 'processing') {
    return <p className="text-[16px] leading-6 text-ink-muted">Your payment is being processed. Premium turns on as soon as it clears.</p>;
  }
  if (account.plan === 'premium' && account.grant && !account.canManage) {
    return <p className="text-[16px] leading-6 text-ink-muted">Premium is active on this account, given by FlowShip.</p>;
  }
  // A renewal Stripe could not collect: fix the card in Manage plan (never a second purchase).
  const paymentNeeded = account.plan !== 'premium' && (account.status === 'past_due' || account.status === 'unpaid');
  if (account.plan === 'premium' || paymentNeeded) {
    return (
      <div className="grid gap-2">
        <PxButton variant="secondary" disabled={busy} onClick={() => onPost('/billing/portal')}>
          Manage plan
        </PxButton>
        <p className="text-[14px] leading-5 text-ink-muted">
          {paymentNeeded ? 'Your last payment did not go through. Update your card here, and Premium turns back on.' : 'Change your card, see invoices, or cancel.'}
        </p>
      </div>
    );
  }
  return (
    <div className="grid gap-2">
      <PxButton variant="primary" disabled={busy} onClick={() => onPost('/billing/checkout')}>
        Get Premium
      </PxButton>
      <p className="text-[14px] leading-5 text-ink-muted">
        You pay on Stripe&rsquo;s page. Cancel any time. Buying means you agree to the{' '}
        <a href={links.terms} className="px-link">
          terms
        </a>
        .
      </p>
    </div>
  );
}

export function Pricing() {
  const { play } = useSound();
  const [account, setAccount] = useState<Account | null>(null);
  const [reach, setReach] = useState<Reach>(CLOUD ? 'checking' : 'offline');
  const [busy, setBusy] = useState(false);
  const [notice, setNotice] = useState(returnNotice);

  useEffect(() => {
    if (!CLOUD) return;
    let live = true;
    (async () => {
      try {
        // The service says only whether Premium can be bought now; what is missing stays on its own page.
        const health: { premium?: boolean } = await (await fetch(`${CLOUD}/health`)).json();
        const a: Account = await (await fetch(`${CLOUD}/account`, { credentials: 'include' })).json();
        if (!live) return;
        setAccount(a);
        setReach(health.premium === true ? 'ready' : 'no-sign-in');
      } catch {
        if (live) setReach('offline');
      }
    })();
    return () => {
      live = false;
    };
  }, []);

  const post = async (path: string) => {
    setBusy(true);
    setNotice('');
    try {
      const res = await fetch(`${CLOUD}${path}`, { method: 'POST', credentials: 'include', headers: { 'content-type': 'application/json' }, body: '{}' });
      const body = await res.json();
      if (res.ok && typeof body.url === 'string') window.location.assign(body.url);
      else setNotice(body?.error?.message ?? 'That did not work. Try again.');
    } catch {
      setNotice('The FlowShip service did not answer. Try again in a moment.');
    } finally {
      setBusy(false);
    }
  };

  const signIn = () => {
    play('tick');
    window.location.assign(`${CLOUD}/auth/google/start?client=site`);
  };

  const premium = account?.signedIn && account.plan === 'premium';
  const action = <PremiumAction reach={reach} account={account} busy={busy} onSignIn={signIn} onPost={(path) => void post(path)} />;

  return (
    <section id="pricing" aria-labelledby="pricing-title" className="relative bg-paper py-20 sm:py-28">
      <div className="mx-auto grid max-w-6xl gap-12 px-4 sm:px-6">
        <div className="grid max-w-3xl gap-4">
          <h2 id="pricing-title" className="h-disp-2 text-ink">
            Pricing. <span className="text-ink-muted">Everything is free. Premium adds the models, so no key is needed.</span>
          </h2>
          {notice && (
            <p role="status" className="text-[16px] leading-6 text-ink">
              {notice}
            </p>
          )}
        </div>

        <ul className="grid gap-6 md:grid-cols-2">
          <li className="px-shadow">
            <div className="px-frame-lg flex h-full flex-col gap-5 p-6">
              <div className="flex items-baseline justify-between gap-4">
                <h3 className="h-disp-1 text-ink">{PLANS.free.name}</h3>
                <span className="font-pixel text-[16px] text-ink">{PLANS.free.price}</span>
              </div>
              <ul className="grid gap-2">
                {PLANS.free.points.map((p) => (
                  <li key={p} className="flex items-start gap-2 text-[16px] leading-6 text-ink-muted">
                    <span className="mt-1 shrink-0 text-ink">
                      <Icon name="check" />
                    </span>
                    {p}
                  </li>
                ))}
              </ul>
              <div className="mt-auto">
                <PxLink href="#download" variant="secondary" onClick={() => play('tick')}>
                  <Icon name="download" />
                  Download {brand.name}
                </PxLink>
              </div>
            </div>
          </li>
          <li className="px-shadow">
            <div className="px-frame-lg flex h-full flex-col gap-5 p-6">
              <div className="flex flex-wrap items-center justify-between gap-x-4 gap-y-3">
                <h3 className="h-disp-1 text-ink">
                  <PremiumCardLogo />
                </h3>
                <span className="font-pixel text-[16px] text-ink">{PLANS.premium.price}</span>
              </div>
              <ul className="grid gap-2">
                {PLANS.premium.points.map((p) => (
                  <li key={p} className="flex items-start gap-2 text-[16px] leading-6 text-ink-muted">
                    <span className="mt-1 shrink-0 text-ink">
                      <Icon name="check" />
                    </span>
                    {p}
                  </li>
                ))}
              </ul>
              {premium && <p className="font-pixel text-[16px] text-ink">Your plan</p>}
              <div className="mt-auto grid gap-4">
                {action}
                {account?.signedIn ? <AccountProfile username={account.username ?? null} hasPhoto={Boolean(account.hasPhoto)} /> : null}
                {account?.signedIn && account.account ? <AccountNumber id={account.account} /> : null}
              </div>
            </div>
          </li>
        </ul>
        {/* Under the cards, not in them: the Premium card keeps its three short lines. */}
        <p data-premium-route className="max-w-3xl text-[16px] leading-6 text-ink-muted">
          {premiumRoute}
        </p>

        <div className="grid gap-10 lg:grid-cols-3 lg:gap-12">
          <div className="grid content-start gap-3">
            <h3 id="pacing" className="h-disp-1 text-ink">How pacing works</h3>
            <p className="text-[16px] leading-7 text-ink">
              Premium covers Agent and Flow; Code mode stays on your own key. No monthly cap and no extra charges. Each Premium account has
              an allowance of model time that refills every minute and holds enough for a busy hour. Flow does the step-by-step work on{' '}
              {models.clipper.name}, the fast model (it runs on {models.clipper.runsOn}), and asks {models.flagship.name}, the strong one (it
              runs on {models.flagship.runsOn}), for plans and hard moments, while the allowance can pay for it. Heavy use means more than
              about 170 Agent steps a day, day after day; a busy day of 10 Agent tasks is about 72 steps. One step can carry up to 200 KB of
              text and 6 images; a larger one needs your own key. After very heavy use, each step waits for the allowance to refill: about 8
              minutes per Agent step of a usual size (less with prompt caching), and about 95 minutes per step for the largest requests. The
              first step after the allowance runs out waits about 20 minutes for a usual one, and up to about 225 minutes per step for the
              largest. Steps that wait at the same time (the planner or a Buddy) go one after another, each with its own wait. A request
              billed above its estimate is paid back by waiting too; in the most extreme case, up to about 81 hours.
            </p>
          </div>
          <div className="grid content-start gap-3">
            <h3 className="h-disp-1 text-ink">What a day holds</h3>
            <p className="text-[16px] leading-7 text-ink">
              Each day holds about 8 Agent steps on the strongest model ({models.flagship.name}), or about 170 on the fast one (
              {models.clipper.name}), or about 780 dictations polished by Flow, plus a burst on top. Prompt caching usually triples these.
            </p>
          </div>
          <div className="grid content-start gap-3">
            <h3 className="h-disp-1 text-ink">Why $12 a month pays for it</h3>
            <p className="text-[16px] leading-7 text-ink">
              Tax is added on top where it applies. After the highest card fee and Stripe&rsquo;s 3.5 percent for Managed Payments, both
              counted on $15.24, the price with the highest tax rate assumed (27 percent), $10.24 is left. One account is charged at most
              $5.39 of model time for each month paid, counting the 3 days Premium stays after a failed renewal, plus at most $0.41 for
              requests that cost more than their estimate: $5.80, or $6.12 with the provider&rsquo;s fee, at most 60 percent of what is
              left, whatever it does. The rest keeps FlowShip running. The{' '}
              <a href={PRICING_DOC} rel="noopener" className="px-link">
                full calculation
              </a>{' '}
              is in the repository, with the prices it uses.
            </p>
          </div>
        </div>
      </div>
    </section>
  );
}
