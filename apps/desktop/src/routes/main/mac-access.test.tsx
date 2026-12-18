// The Mac access page keeps what was checked apart from what Apple suggests, and never judges an app.
import { renderToStaticMarkup } from 'react-dom/server';
import { describe, expect, it } from 'vitest';
import type { Held } from '@/bridge/areas/restricted';
import { HeldPanel } from './mac-access';

const held: Held = { line: 'Flow is paused while Example has this Mac in a controlled session.', facts: 'Example has turned off app switching. It is not notarized by Apple.', advice: ['Restart.'], supportUrl: 'https://support.apple.com/x' };

describe('a controlled session on the Mac access page', () => {
  it('shows the facts and the advice as two parts', () => {
    const html = renderToStaticMarkup(<HeldPanel held={held} />);
    const [facts, advice] = html.split('data-held="advice"');
    expect(facts).toContain(held.facts);
    expect(facts).not.toContain('If you did not start this');
    expect(advice).toContain('If you did not start this');
    expect(advice).not.toContain('notarized');
    expect(html.toLowerCase()).not.toMatch(/malicious|malware|virus|scam|suspicious/);
  });

  it('gives no advice for an app Apple has checked', () => {
    const html = renderToStaticMarkup(<HeldPanel held={{ ...held, facts: 'Example has turned off app switching.', advice: [], supportUrl: undefined }} />);
    expect(html).not.toContain('data-held="advice"');
  });
});
