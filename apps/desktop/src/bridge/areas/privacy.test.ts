// Idea 2: a key from an earlier FlowShip that the keychain refused once is not
// asked for again at launch; Settings says so in one plain line with Try again.
//   pnpm --filter @flowship/desktop exec vitest run privacy
import { describe, expect, it } from 'vitest';
import { heldKeysLine } from './privacy';

describe('the old keys line in Settings', () => {
  it('says nothing when no old key waits', () => {
    expect(heldKeysLine([])).toBeNull();
  });

  it('names the keys in one plain sentence', () => {
    expect(heldKeysLine(['Anthropic'])).toBe('Your Anthropic key from an earlier FlowShip was not moved in, because the keychain said no.');
    expect(heldKeysLine(['Anthropic', 'OpenAI'])).toBe('Your Anthropic and OpenAI keys from an earlier FlowShip were not moved in, because the keychain said no.');
    expect(heldKeysLine(['Anthropic', 'Groq', 'OpenAI'])).toBe('Your Anthropic, Groq and OpenAI keys from an earlier FlowShip were not moved in, because the keychain said no.');
  });
});
