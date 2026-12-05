/*
 * One line in Settings > Privacy when keys saved by an earlier FlowShip could
 * not be moved into the one keychain item, because the keychain said no
 * (idea 2). FlowShip does not ask for them again at launch; "Try again" asks
 * once more. Removing or replacing such a key in Code also ends the wait.
 * Owner: builder-shell.
 */
import { useEffect, useState } from 'react';
import { bridge } from '@/bridge';
import { heldKeysLine } from '@/bridge/areas/privacy';
import type { ProviderId } from '@/bridge/types';
import { Button } from '@ui/components/button';
import { errorText } from './agent/panel';
import { providerName } from './code/key-setup';

/** What "Try again" leaves: the keys still not moved in, and one line when the keychain said no again or the try failed. */
export async function tryHeldAgain(retry: () => Promise<string[]>, held: readonly string[]): Promise<{ held: string[]; note: string | null }> {
  try {
    const still = await retry();
    return { held: still, note: still.length > 0 ? 'The keychain still said no.' : null };
  } catch (e) {
    return { held: [...held], note: errorText(e) };
  }
}

/** The line with its "Try again" button. Nothing when no old key waits. */
export function OldKeysView({ held, busy, note, onTryAgain }: { held: readonly string[]; busy: boolean; note: string | null; onTryAgain: () => void }) {
  const line = heldKeysLine(held.map((id) => providerName(id as ProviderId)));
  if (!line) return null;
  return (
    <p className="flex flex-wrap items-center gap-2 text-[13px] leading-5 text-ink-muted" role="status">
      <span>{line}</span>
      <Button size="sm" disabled={busy} onClick={onTryAgain}>
        Try again
      </Button>
      {note && <span>{note}</span>}
    </p>
  );
}

export function OldKeysLine() {
  const [held, setHeld] = useState<string[]>([]);
  const [busy, setBusy] = useState(false);
  const [note, setNote] = useState<string | null>(null);
  useEffect(() => {
    let live = true;
    void bridge.privacy
      .heldKeys()
      .then((ids) => live && setHeld(ids))
      .catch(() => {});
    return () => {
      live = false;
    };
  }, []);
  const tryAgain = async () => {
    setBusy(true);
    setNote(null);
    const after = await tryHeldAgain(() => bridge.privacy.retryHeldKeys(), held);
    setHeld(after.held);
    setNote(after.note);
    setBusy(false);
  };

  return <OldKeysView held={held} busy={busy} note={note} onTryAgain={() => void tryAgain()} />;
}
