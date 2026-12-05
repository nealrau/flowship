/*
 * Words that name the computer and its key store, for screens both systems share (builder-windows, idea 9).
 * FlowShip's Windows window is WebView2, which says "Windows" in its user agent; the browser preview and the
 * tests read as a Mac, so their words do not change.
 */

/** True in FlowShip's Windows window. */
export function onWindows(userAgent: string = typeof navigator === 'undefined' ? '' : navigator.userAgent): boolean {
  return /Windows/.test(userAgent);
}

export interface SystemWords {
  /** "Mac" or "PC", for "on this Mac". */
  computer: string;
  /** Where FlowShip keeps keys: the Keychain, or on Windows the vault's one file, protected for the user's account (W24). */
  keyStore: string;
  /** The button that saves a key. */
  saveKey: string;
}

export function systemWords(windows: boolean): SystemWords {
  return windows
    ? { computer: 'PC', keyStore: 'the protected key file on this PC', saveKey: 'Save the key' }
    : { computer: 'Mac', keyStore: 'Keychain', saveKey: 'Save to Keychain' };
}

/** The words for the system this window runs on. */
export const WORDS: SystemWords = systemWords(onWindows());
