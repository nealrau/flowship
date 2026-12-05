/*
 * The bridge for the account and the Free and Premium tiers (idea 8). Owner: builder-paid.
 * One file per area (docs/flow-upgrade/contracts.md): its settings (mirroring
 * src-tauri/src/settings/plan.rs, camelCase JSON, same defaults), the events
 * it sends to the webviews, its commands, and both implementations of them.
 *
 * The session token never reaches the webview: it stays in the vault, and
 * these commands only report what the service said.
 */
import { invoke } from '@tauri-apps/api/core';

export type PlanTier = 'free' | 'premium';

export interface PlanSettings {
  /** A development override for the FlowShip cloud service, honored only in debug builds and only as an exact loopback address (http://127.0.0.1:<port>). Release builds always use the address built into the app. */
  serviceUrl: string;
  /** Signed in to a FlowShip account. */
  signedIn: boolean;
  /** As the service last said. */
  tier: PlanTier;
  /** When the service last answered (ms since 1970), 0 for never. */
  checkedAt: number;
  /** Premium given by FlowShip without a purchase, as the service last said. */
  grant: boolean;
}

export const planDefaults: PlanSettings = { serviceUrl: '', signedIn: false, tier: 'free', checkedAt: 0, grant: false };

/** What the Account screen and the plan badge show. */
export interface AccountView {
  signedIn: boolean;
  plan: PlanTier;
  /** The Stripe subscription state, when there is one. */
  status: string | null;
  /** True when there is a plan to change or cancel. */
  canManage: boolean;
  /** One plain sentence when Flow is pacing itself or on its fast model. */
  pace: string | null;
  /** False when this build has no service address yet. */
  available: boolean;
  checkedAt: number;
  /** The account number (acct_ and 32 letters and digits), shown so its owner can give it when asked. No name or email. */
  accountId: string | null;
  /** Premium given by FlowShip, not bought: nothing to manage. */
  grant: boolean;
}

export const signedOut: AccountView = { signedIn: false, plan: 'free', status: null, canManage: false, pace: null, available: true, checkedAt: 0, accountId: null, grant: false };

/** The account number the browser preview shows (a made-up one). */
export const MOCK_ACCOUNT_ID = 'acct_0f1e2d3c4b5a69788796a5b4c3d2e1f0';

/** Events this area sends to the webviews: name to payload. */
export interface PlanEvents {
  /** The account or the plan changed (sign-in, sign-out, a refresh). */
  plan: AccountView;
}

/** Commands of this area, as `bridge.plan`. */
export interface PlanBridge {
  /** What the app last heard, without asking the service. */
  status(): Promise<AccountView>;
  /** Asks the service again. */
  refresh(): Promise<AccountView>;
  /** Signs in with Google in the system browser. Resolves when the browser comes back. */
  signIn(): Promise<AccountView>;
  signOut(): Promise<AccountView>;
  /** Opens Stripe Checkout for Premium in the browser. Needs an account. */
  checkout(): Promise<void>;
  /** Opens the page to change or cancel the plan. */
  manage(): Promise<void>;
}

/** Native: each method calls a Tauri command (snake_case) in src-tauri. */
export const call = <T>(cmd: string, args?: Record<string, unknown>) => invoke<T>(cmd, args);
export const planTauri: PlanBridge = {
  status: () => call<AccountView>('plan_status'),
  refresh: () => call<AccountView>('plan_refresh'),
  signIn: () => call<AccountView>('plan_sign_in'),
  signOut: () => call<AccountView>('plan_sign_out'),
  checkout: () => call<void>('plan_checkout'),
  manage: () => call<void>('plan_manage'),
};

/**
 * Browser preview: answers from memory, so every screen works in a plain
 * browser. Signing in takes a moment; "checkout" turns Premium on at once,
 * and "manage" turns it off again, so both looks can be checked.
 * `?plan=premium` in the address starts signed in with Premium, `?plan=grant`
 * with Premium given by FlowShip.
 */
export function planMock(emit: <K extends keyof PlanEvents>(event: K, payload: PlanEvents[K]) => void): PlanBridge {
  const start = typeof location !== 'undefined' ? new URLSearchParams(location.search).get('plan') : null;
  let view: AccountView =
    start === 'premium'
      ? { ...signedOut, signedIn: true, plan: 'premium', status: 'active', canManage: true, checkedAt: Date.now(), accountId: MOCK_ACCOUNT_ID }
      : start === 'grant'
        ? { ...signedOut, signedIn: true, plan: 'premium', grant: true, checkedAt: Date.now(), accountId: MOCK_ACCOUNT_ID }
        : start === 'free'
          ? { ...signedOut, signedIn: true, checkedAt: Date.now(), accountId: MOCK_ACCOUNT_ID }
          : { ...signedOut };
  const set = (next: AccountView) => {
    view = { ...next, checkedAt: Date.now() };
    emit('plan', view);
    return view;
  };
  const wait = (ms: number) => new Promise((r) => setTimeout(r, ms));
  return {
    status: async () => view,
    refresh: async () => view,
    signIn: async () => {
      await wait(600);
      return set({ ...view, signedIn: true, accountId: MOCK_ACCOUNT_ID });
    },
    signOut: async () => set({ ...signedOut }),
    checkout: async () => {
      if (!view.signedIn) throw new Error('Sign in with Google first.');
      await wait(400);
      set({ ...view, plan: 'premium', status: 'active', canManage: true });
    },
    manage: async () => {
      if (!view.canManage) throw new Error('There is no plan to manage yet.');
      set({ ...view, plan: 'free', status: 'canceled', canManage: true });
    },
  };
}
