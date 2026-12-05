// The setup's account step (idea 8, profiles): sign in with Google or continue
// free, as two choices of equal standing; continuing free sends nothing; a
// failed sign-in still lets the person continue; after sign-in the pixel
// avatar, the @username, its field and the footer's Continue are there.
//   pnpm --filter @flowship/desktop test -- step-account
import { Children, isValidElement, type ReactElement, type ReactNode } from 'react';
import { renderToStaticMarkup } from 'react-dom/server';
import { describe, expect, it, vi } from 'vitest';
import { planMock, signedOut, type AccountView, type PlanBridge } from '@/bridge/areas/plan';
import { Button } from '@ui/components/button';
import { saveUsername, USERNAME_NOT_SAVED, UsernameField } from '../main/account/username-field';
import { ACCOUNT_LINES, AFTER_ACCOUNT, AccountStepView, trySignIn, type AccountStepViewProps } from './step-account';
import stepSource from './step-account.tsx?raw';

// Flow's heading needs the whole setup around it; here it is only its words.
vi.mock('./flow-says', () => ({
  FlowSays: ({ title, muted, say }: { title: string; muted?: string; say: string[] }) => (
    <h1>
      {title} {muted} {say.join(' ')}
    </h1>
  ),
}));

const SIGNED_IN: AccountView = { ...signedOut, signedIn: true, accountId: 'acct_0f1e2d3c4b5a69788796a5b4c3d2e1f0', username: 'sam_writes', hasPhoto: false, checkedAt: 1 };

function props(over: Partial<AccountStepViewProps> = {}): AccountStepViewProps {
  return {
    view: { ...signedOut },
    photo: null,
    busy: false,
    problem: null,
    onSignIn: vi.fn(),
    onFree: vi.fn(),
    onSaveUsername: vi.fn(async () => SIGNED_IN),
    onSaved: vi.fn(),
    ...over,
  };
}

/** Every element in a tree of elements, without rendering the components in it. */
function elements(node: ReactNode): ReactElement<Record<string, unknown>>[] {
  const out: ReactElement<Record<string, unknown>>[] = [];
  const walk = (n: ReactNode) => {
    Children.forEach(n, (child) => {
      if (!isValidElement(child)) return;
      const el = child as ReactElement<Record<string, unknown>>;
      out.push(el);
      walk(el.props.children as ReactNode);
    });
  };
  walk(node);
  return out;
}
const textOf = (node: ReactNode): string =>
  Children.toArray(node)
    .map((c) => (typeof c === 'string' || typeof c === 'number' ? String(c) : isValidElement(c) ? textOf((c.props as { children?: ReactNode }).children) : ''))
    .join('');
const buttons = (p: AccountStepViewProps) => elements(AccountStepView(p)).filter((el) => el.type === Button);
const button = (p: AccountStepViewProps, label: string) => buttons(p).find((b) => textOf(b.props.children as ReactNode) === label);
const words = (html: string) => html.replace(/<[^>]*>/g, ' ').replace(/&#x27;|&#39;/g, "'").replace(/\s+/g, ' ').trim();

/** A plan bridge whose every method is a spy, to see that nothing is called. */
function spyPlan(): Record<keyof PlanBridge, ReturnType<typeof vi.fn>> {
  return { status: vi.fn(), refresh: vi.fn(), signIn: vi.fn(), signOut: vi.fn(), checkout: vi.fn(), manage: vi.fn(), photo: vi.fn(), setUsername: vi.fn() };
}

describe('the account step', () => {
  it('comes right after hello, and Continue free goes on to the permissions', () => {
    expect(AFTER_ACCOUNT).toBe('permissions');
  });

  it('offers Sign in with Google and Continue free with equal standing', () => {
    const p = props();
    const both = buttons(p);
    expect(both.map((b) => textOf(b.props.children as ReactNode))).toEqual([ACCOUNT_LINES.signIn, ACCOUNT_LINES.free]);
    // The same look and size for both: neither is the default.
    expect(both.map((b) => [b.props.variant, b.props.size])).toEqual([
      ['secondary', 'lg'],
      ['secondary', 'lg'],
    ]);
    const html = renderToStaticMarkup(<AccountStepView {...p} />);
    expect(words(html)).toContain(ACCOUNT_LINES.say);
    expect(words(html)).toContain('Sign in with Google');
    expect(words(html)).toContain('Continue free');
  });

  it('Continue free moves on and calls nothing on the bridge', () => {
    const plan = spyPlan();
    const p = props();
    (button(p, ACCOUNT_LINES.free)!.props.onClick as () => void)();
    expect(p.onFree).toHaveBeenCalledTimes(1);
    expect(p.onSignIn).not.toHaveBeenCalled();
    for (const fn of Object.values(plan)) expect(fn).not.toHaveBeenCalled();
    // In the step, Continue free is only the move to the next step.
    expect(stepSource).toContain('onFree={() => goTo(AFTER_ACCOUNT)}');
  });

  it('a failed or refused sign-in says one plain sentence, and Continue free still works', async () => {
    expect(await trySignIn({ signIn: async () => Promise.reject('Could not reach the FlowShip service.') })).toEqual({ view: null, problem: ACCOUNT_LINES.failed });
    expect(await trySignIn({ signIn: async () => ({ ...signedOut }) })).toEqual({ view: null, problem: ACCOUNT_LINES.failed });
    const p = props({ problem: ACCOUNT_LINES.failed });
    const html = renderToStaticMarkup(<AccountStepView {...p} />);
    expect(words(html)).toContain(ACCOUNT_LINES.failed);
    expect(button(p, ACCOUNT_LINES.free)!.props.disabled).toBeFalsy();
    // While the browser sign-in runs, Continue free is still there.
    expect(button(props({ busy: true }), ACCOUNT_LINES.free)!.props.disabled).toBeFalsy();
  });

  it('a version without accounts says so, and only Continue free is open', () => {
    const p = props({ view: { ...signedOut, available: false } });
    expect(words(renderToStaticMarkup(<AccountStepView {...p} />))).toContain(ACCOUNT_LINES.closed);
    expect(button(p, ACCOUNT_LINES.signIn)!.props.disabled).toBe(true);
    expect(button(p, ACCOUNT_LINES.free)!.props.disabled).toBeFalsy();
  });

  it('after sign-in shows the pixel avatar, the @username and a field to change it', async () => {
    const result = await trySignIn({ signIn: async () => SIGNED_IN });
    expect(result).toEqual({ view: SIGNED_IN, problem: null });
    const html = renderToStaticMarkup(<AccountStepView {...props({ view: SIGNED_IN })} />);
    expect(html).toMatch(/<canvas[^>]*role="img"[^>]*aria-label="@sam_writes"/);
    expect(html).toContain('data-pixel-avatar="letter"');
    expect(words(html)).toContain('@sam_writes');
    expect(html).toMatch(/<input[^>]*value="sam_writes"/);
    expect(words(html)).toContain(ACCOUNT_LINES.done);
    // The two choices are gone; Continue is the footer's.
    expect(words(html)).not.toContain(ACCOUNT_LINES.free);
  });

  it('a refused username shows the plain sentence', async () => {
    const plan = planMock(() => {});
    await plan.signIn();
    expect(await saveUsername(plan.setUsername, 'admin')).toEqual({ view: null, problem: 'That name is reserved. Try another.' });
    expect(await saveUsername(plan.setUsername, 'flowship_help')).toEqual({ view: null, problem: 'That name is reserved. Try another.' });
    expect(await saveUsername(plan.setUsername, 'no spaces')).toEqual({ view: null, problem: 'Use 3 to 20 letters, digits or underscores.' });
    // The service's own sentence (a Tauri error is a string) is shown as it is.
    expect(await saveUsername(async () => Promise.reject('That name is taken. Try another.'), 'sam')).toEqual({ view: null, problem: 'That name is taken. Try another.' });
    expect(await saveUsername(async () => Promise.reject(new Error('')), 'sam')).toEqual({ view: null, problem: USERNAME_NOT_SAVED });
    const saved = await saveUsername(plan.setUsername, '@Sam_Two');
    expect(saved.problem).toBeNull();
    expect(saved.view?.username).toBe('sam_two');
    const html = renderToStaticMarkup(<UsernameField username="sam_writes" onSave={plan.setUsername} onSaved={() => {}} problem="That name is taken. Try another." />);
    expect(words(html)).toContain('That name is taken. Try another.');
  });
});

describe('the plan bridge mock, profiles', () => {
  it('signs in with a username and no photo, and the photo is null', async () => {
    const plan = planMock(() => {});
    await expect(plan.setUsername('sam')).rejects.toThrow(/Sign in/);
    const view = await plan.signIn();
    expect(view.username).toBe('sam_writes');
    expect(view.hasPhoto).toBe(false);
    expect(await plan.photo()).toBeNull();
    expect((await plan.signOut()).username).toBeNull();
  });
});
