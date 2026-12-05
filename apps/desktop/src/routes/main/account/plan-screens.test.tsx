// Idea 8: the real screens, not their small parts. The Sidebar and the Account
// section are rendered whole for a Free and a Premium account, and the Premium
// logo is found by its accessible name. The words shown while a payment is
// processing, and the sentence that Code mode stays on the user's own key,
// are checked in the app and on the site.
//   pnpm --filter @flowship/desktop test -- plan-screens
import { renderToStaticMarkup } from 'react-dom/server';
import { describe, expect, it, vi } from 'vitest';
import type { AccountView } from '@/bridge/areas/plan';
import { AccountNumber as SiteAccountNumber, AccountProfile as SiteAccountProfile, PremiumAction, Pricing } from '@site/sections/pricing';
import { MainContext, type MainContextValue } from '../context';
import { Sidebar, type SidebarProps } from '../sidebar';
import { AccountSection } from './account-section';

// The plan the screens see. A static render runs no effects, so the account
// would never arrive from the bridge; this stands in for what usePlan has heard.
const plan = vi.hoisted(() => ({ view: null as AccountView | null }));
vi.mock('./use-plan', () => ({
  usePlan: () => ({ view: plan.view, setView: () => {}, refresh: async () => {} }),
}));

const account = (over: Partial<AccountView>): AccountView => ({
  signedIn: true,
  plan: 'free',
  status: null,
  canManage: false,
  pace: null,
  available: true,
  checkedAt: 1,
  accountId: null,
  grant: false,
  username: null,
  hasPhoto: false,
  ...over,
});
const FREE = account({});
const PREMIUM = account({ plan: 'premium', status: 'active', canManage: true });
const PROCESSING = account({ status: 'processing', canManage: true });
const ID = 'acct_0f1e2d3c4b5a69788796a5b4c3d2e1f0';
const GRANTED = account({ plan: 'premium', grant: true, accountId: ID });
const NUMBER_LINE = 'FlowShip finds your account by this number, for example to give it Premium. It holds no name or email.';

/** Every element with role="img" and its accessible name, from static markup. */
const images = (html: string) => [...html.matchAll(/<[^>]*role="img"[^>]*aria-label="([^"]*)"[^>]*>/g)].map((m) => m[1]);
/** The words a reader sees: tags removed, entities read, spaces joined. */
const words = (html: string) =>
  html
    .replace(/<[^>]*>/g, ' ')
    .replace(/&#x27;|&#39;/g, "'")
    .replace(/&amp;/g, '&')
    .replace(/\s+/g, ' ')
    .trim();

const noop = () => {};
const sidebarProps: SidebarProps = {
  view: 'home',
  mode: 'scribe',
  onModeChange: noop,
  onModeReselect: noop,
  onNavigate: noop,
  settingsSection: 'keyboard',
  onSettingsSection: noop,
  backView: 'home',
  onOpenPalette: noop,
  paletteOpen: false,
  apple: true,
  talkKeys: [],
  deviceWord: 'Mac',
};
const main: MainContextValue = {
  settings: null,
  updateSettings: async () => {},
  system: null,
  go: noop,
  requestToken: 0,
  takeRequest: () => null,
  notify: () => '',
  dismissNotice: noop,
  openUpdate: noop,
};

function renderSidebar(view: AccountView | null) {
  plan.view = view;
  return renderToStaticMarkup(<Sidebar {...sidebarProps} />);
}
function renderAccount(view: AccountView | null) {
  plan.view = view;
  return renderToStaticMarkup(
    <MainContext.Provider value={main}>
      <AccountSection />
    </MainContext.Provider>,
  );
}

const CODE_STAYS = 'Premium covers Agent and Flow; Code mode stays on your own key.';

describe('the real Sidebar', () => {
  it('shows the Premium logo, by its accessible name, for a Premium account only', () => {
    expect(images(renderSidebar(PREMIUM))).toContain('FlowShip Premium');
    for (const view of [FREE, PROCESSING, account({ signedIn: false }), null]) {
      const html = renderSidebar(view);
      expect(images(html)).not.toContain('FlowShip Premium');
      // A Free user keeps the normal logo.
      expect(images(html)).toContain('FlowShip');
    }
  });
});

describe('the real Account section', () => {
  it('shows the pixel avatar, the @username and a field to change it when signed in', () => {
    const html = renderAccount(account({ username: 'sam_writes' }));
    expect(images(html)).toContain('@sam_writes');
    expect(words(html)).toContain('@sam_writes');
    expect(html).toMatch(/<input[^>]*value="sam_writes"/);
    expect(images(renderAccount(account({ signedIn: false })))).not.toContain('@sam_writes');
  });

  it('shows the Premium logo, by its accessible name, for a Premium account only', () => {
    expect(images(renderAccount(PREMIUM))).toContain('FlowShip Premium');
    for (const view of [FREE, PROCESSING, account({ status: 'canceled' }), account({ signedIn: false }), null]) {
      expect(images(renderAccount(view))).not.toContain('FlowShip Premium');
    }
  });

  it('says a payment is being processed, and offers no second purchase meanwhile', () => {
    const text = words(renderAccount(PROCESSING));
    expect(text).toContain('Your payment is being processed. Premium turns on as soon as it clears, which can take a few days.');
    expect(text).not.toContain('Get Premium');
    expect(text).toContain('Manage plan');
    // Not shown in the other states.
    for (const view of [FREE, PREMIUM]) expect(words(renderAccount(view))).not.toContain('being processed');
  });

  it('says that Code mode stays on the user’s own key', () => {
    for (const view of [FREE, PREMIUM, account({ signedIn: false }), null]) expect(words(renderAccount(view))).toContain(CODE_STAYS);
  });

  it('shows the account number with a copy button and what it is for, once signed in', () => {
    for (const view of [account({ accountId: ID }), account({ plan: 'premium', status: 'active', canManage: true, accountId: ID }), GRANTED]) {
      const html = renderAccount(view);
      expect(words(html)).toContain(`Account number ${ID}`);
      expect(words(html)).toContain(NUMBER_LINE);
      expect(html).toContain('aria-label="Copy your account number"');
    }
    for (const view of [account({ signedIn: false }), null]) expect(words(renderAccount(view))).not.toContain('Account number');
  });

  it('a granted account: Premium, the logo, says it is given by FlowShip, and offers no Manage plan or purchase', () => {
    const html = renderAccount(GRANTED);
    const text = words(html);
    expect(text).toContain('Premium is active, given by FlowShip.');
    expect(images(html)).toContain('FlowShip Premium');
    expect(text).not.toContain('Manage plan');
    expect(text).not.toContain('Get Premium');
    expect(images(renderSidebar(GRANTED))).toContain('FlowShip Premium');
  });

  it('after a failed renewal, says to fix the card in Manage plan and offers no second purchase', () => {
    for (const status of ['past_due', 'unpaid']) {
      const text = words(renderAccount(account({ status, canManage: true })));
      expect(text).toContain('Your last payment did not go through. Update your card in Manage plan, and Premium turns back on.');
      expect(text).toContain('Manage plan');
      expect(text).not.toContain('Get Premium');
    }
  });
});

describe('the Google icon on the sign in buttons', () => {
  const buttonOf = (html: string) => html.match(/<button[^>]*>(?:(?!<\/button>).)*Sign in with Google.*?<\/button>/s)?.[0] ?? '';
  const check = (html: string) => {
    const button = buttonOf(html);
    expect(button, 'a Sign in with Google button').not.toBe('');
    // The icon is the Google icon, hidden from screen readers, and it comes before the words.
    const icon = button.indexOf('data-pixel-icon="app-google"');
    expect(icon).toBeGreaterThan(-1);
    expect(icon).toBeLessThan(button.indexOf('Sign in with Google'));
    expect(button.match(/<svg[^>]*data-pixel-icon="app-google"[^>]*>/)?.[0]).toContain('aria-hidden="true"');
    // Whole pixels (16 px, the icon grid), and no role or title of its own.
    expect(button).toContain('width="16"');
    expect(button).not.toContain('role="img"');
    // The words are unchanged, so the accessible name is still "Sign in with Google".
    expect(words(button)).toBe('Sign in with Google');
  };

  it('the site Premium action shows it before the words', () => {
    check(renderToStaticMarkup(<PremiumAction reach="ready" account={null} busy={false} onSignIn={noop} onPost={noop} />));
  });

  it('the Account section shows it before the words', () => {
    check(renderAccount(account({ signedIn: false })));
  });
});

describe('the site', () => {
  const action = (signedIn: boolean, status: string | null, which: 'free' | 'premium' = 'free') =>
    words(renderToStaticMarkup(<PremiumAction reach="ready" account={{ signedIn, plan: which, status }} busy={false} onSignIn={noop} onPost={noop} />));

  it('says a payment is being processed, and offers no second purchase meanwhile', () => {
    expect(action(true, 'processing')).toBe('Your payment is being processed. Premium turns on as soon as it clears.');
    expect(action(true, null)).toContain('Get Premium');
    expect(action(true, 'active', 'premium')).toContain('Manage plan');
    for (const text of [action(true, null), action(true, 'active', 'premium'), action(false, null)]) expect(text).not.toContain('being processed');
  });

  it('says that Code mode stays on the user’s own key', () => {
    expect(words(renderToStaticMarkup(<Pricing />))).toContain(CODE_STAYS);
  });

  it('a granted account: says it is given by FlowShip, with no Manage plan; the account number has a copy button', () => {
    const granted = words(renderToStaticMarkup(<PremiumAction reach="ready" account={{ signedIn: true, plan: 'premium', status: null, grant: true, canManage: false }} busy={false} onSignIn={noop} onPost={noop} />));
    expect(granted).toBe('Premium is active on this account, given by FlowShip.');
    const number = renderToStaticMarkup(<SiteAccountNumber id={ID} />);
    expect(words(number)).toContain(`Account number ${ID} Copy`);
    expect(words(number)).toContain(NUMBER_LINE);
    expect(number).toContain('aria-label="Copy your account number"');
  });

  it('a signed-in account shows the pixel avatar and the @username', () => {
    const html = renderToStaticMarkup(<SiteAccountProfile username="sam_writes" hasPhoto={false} cloud="" />);
    expect(images(html)).toEqual(['@sam_writes']);
    expect(html).toContain('data-pixel-avatar="letter"');
    expect(words(html)).toBe('@sam_writes');
  });

  it('after a failed renewal, offers Manage plan to fix the card and no second purchase', () => {
    for (const status of ['past_due', 'unpaid']) {
      const text = action(true, status);
      expect(text).toContain('Manage plan');
      expect(text).toContain('Your last payment did not go through. Update your card here, and Premium turns back on.');
      expect(text).not.toContain('Get Premium');
    }
  });
});
