// Idea 2: the "Try again" button for keys the keychain refused once. It asks
// the keychain once more, and says so in one line when the answer is no again.
//   pnpm --filter @flowship/desktop exec vitest run old-keys
import { renderToStaticMarkup } from 'react-dom/server';
import { describe, expect, it } from 'vitest';
import { OldKeysView, tryHeldAgain } from './old-keys';

const noop = () => undefined;

describe('old keys: Try again', () => {
  it('shows the line with a Try again button, and nothing when no key waits', () => {
    const html = renderToStaticMarkup(<OldKeysView held={['anthropic']} busy={false} note={null} onTryAgain={noop} />);
    expect(html).toContain('Your Anthropic key from an earlier FlowShip was not moved in, because the keychain said no.');
    expect(html).toMatch(/<button[^>]*>.*Try again.*<\/button>/s);
    expect(html).not.toMatch(/<button[^>]* disabled=""/);
    expect(renderToStaticMarkup(<OldKeysView held={[]} busy={false} note={null} onTryAgain={noop} />)).toBe('');
  });

  it('cannot be pressed twice while it asks, and shows the note after', () => {
    const asking = renderToStaticMarkup(<OldKeysView held={['anthropic']} busy note={null} onTryAgain={noop} />);
    expect(asking).toMatch(/<button[^>]* disabled=""/);
    const refused = renderToStaticMarkup(<OldKeysView held={['anthropic']} busy={false} note="The keychain still said no." onTryAgain={noop} />);
    expect(refused).toContain('The keychain still said no.');
  });

  it('asks the keychain once and keeps what is still not moved', async () => {
    let asked = 0;
    // The keychain says yes for one key and no for the other.
    const some = await tryHeldAgain(async () => {
      asked += 1;
      return ['groq'];
    }, ['anthropic', 'groq']);
    expect(asked).toBe(1);
    expect(some).toEqual({ held: ['groq'], note: 'The keychain still said no.' });
    // Everything moved: the line goes away, with no note.
    expect(await tryHeldAgain(async () => [], ['anthropic'])).toEqual({ held: [], note: null });
    // The try itself failed: the keys are still listed, with the reason.
    const failed = await tryHeldAgain(async () => {
      throw new Error('The keychain is not available.');
    }, ['anthropic']);
    expect(failed.held).toEqual(['anthropic']);
    expect(failed.note).toContain('The keychain is not available.');
  });
});
