import { describe, expect, it } from 'vitest';
import { WORDS, onWindows, systemWords } from './system-words';

describe('words for the system FlowShip runs on', () => {
  it('reads Windows from the WebView2 user agent only', () => {
    expect(onWindows('Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0.0.0 Safari/537.36 Edg/131.0.0.0')).toBe(true);
    expect(onWindows('Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/605.1.15 (KHTML, like Gecko)')).toBe(false);
    expect(onWindows('')).toBe(false);
  });

  it('names the PC and its key store on Windows, and keeps the Mac words on the Mac', () => {
    // Windows keeps keys in the vault's file, protected for the user's account (W24), no longer in Credential Manager.
    expect(systemWords(true)).toEqual({ computer: 'PC', keyStore: 'the protected key file on this PC', saveKey: 'Save the key' });
    expect(systemWords(false)).toEqual({ computer: 'Mac', keyStore: 'Keychain', saveKey: 'Save to Keychain' });
    // The tests and the browser preview read as a Mac.
    expect(WORDS.computer).toBe('Mac');
  });
});
