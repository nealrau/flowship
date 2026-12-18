/*
 * A question Flow asks the person (src-tauri agent/ask.rs): the pure parts
 * the notch's card and the Agent screen share. The keys mirror
 * flowship-core ask.rs `key_choice`: once Tab has opened the card, A to D or
 * 1 to 4 pick a choice while the field is empty; anything else is typing,
 * Return sends what is typed, Esc skips.
 */
import type { AskCard } from '@/bridge/areas/ask';

/** A, B, C, D. */
export function letterOf(index: number): string {
  return String.fromCharCode(65 + index);
}

/** The choice a key picks: A to D or 1 to 4, an existing choice, only while the field is empty. */
export function askKey(key: string, options: number, fieldEmpty: boolean): number | null {
  if (!fieldEmpty || key.length !== 1) return null;
  const c = key.toLowerCase();
  const index = c >= 'a' && c <= 'd' ? c.charCodeAt(0) - 97 : c >= '1' && c <= '4' ? c.charCodeAt(0) - 49 : -1;
  return index >= 0 && index < options ? index : null;
}

export type AskKeyAction = { kind: 'choose'; index: number } | { kind: 'send' } | { kind: 'skip' } | { kind: 'type' } | { kind: 'none' };

/** What one key does in the open card (it has the keyboard after Tab). */
export function askKeyAction(key: string, card: Pick<AskCard, 'options' | 'allowTyped'>, draft: string, modified = false): AskKeyAction {
  if (key === 'Escape') return { kind: 'skip' };
  if (modified) return { kind: 'none' };
  if (key === 'Enter') return card.allowTyped && draft.trim() ? { kind: 'send' } : { kind: 'none' };
  const index = askKey(key, card.options.length, draft === '');
  if (index !== null) return { kind: 'choose', index };
  return card.allowTyped && key.length === 1 ? { kind: 'type' } : { kind: 'none' };
}

/**
 * The notch card's rows, in points: the question (two lines at most), the
 * reason (one line), the choices two to a row, the typed field, and the key
 * line. The card draws at these heights, so `askCardHeight` is its height.
 */
export const ASK_ROWS = { question: 40, why: 16, option: 24, field: 28, hint: 20, gap: 4 } as const;

/** The notch card's height for this question. */
export function askCardHeight(card: Pick<AskCard, 'options' | 'allowTyped' | 'why'>): number {
  const optionRows = Math.ceil(card.options.length / 2);
  const rows = [ASK_ROWS.question, card.why ? ASK_ROWS.why : 0, optionRows * ASK_ROWS.option + (optionRows - 1) * ASK_ROWS.gap, card.allowTyped ? ASK_ROWS.field : 0, ASK_ROWS.hint].filter((h) => h > 0);
  return rows.reduce((a, b) => a + b, 0) + ASK_ROWS.gap * (rows.length - 1);
}
