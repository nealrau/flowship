/*
 * Error boundaries for the dictation popup. A page error must never blank the
 * popup for the rest of the session (React would unmount the route, and every
 * later dictation would order in an empty panel): the box falls back to the
 * compact popup, and the whole route to the compact popup too. The line it
 * logs names no word.
 */
import { Component, type ErrorInfo, type ReactNode } from 'react';

/** The one line logged when the popup falls back; it never carries a word. */
export const FALLBACK_LINE = 'The live transcript stopped working, so the popup is compact until it hides.';

interface Props {
  /** What shows instead: the compact popup. */
  fallback: ReactNode;
  children: ReactNode;
}

export class BubbleBoundary extends Component<Props, { failed: boolean }> {
  override state = { failed: false };

  static getDerivedStateFromError(): { failed: boolean } {
    return { failed: true };
  }

  override componentDidCatch(_error: unknown, _info: ErrorInfo): void {
    // Only a fixed line: the error could quote the words.
    console.warn(FALLBACK_LINE);
  }

  override render(): ReactNode {
    return this.state.failed ? this.props.fallback : this.props.children;
  }
}
