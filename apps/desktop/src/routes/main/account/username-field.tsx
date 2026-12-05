/*
 * Change the @username (idea 8, profiles): the setup's account step and the
 * Account section. The app checks the rule first; the service checks it
 * again and whether the name is free, and its plain sentence is shown.
 */
import { useState } from 'react';
import { Button } from '@ui/components/button';
import { Field, Input } from '@ui/components/input';
import { normalizeUsername, usernameProblem, type AccountView } from '@/bridge/areas/plan';

/** When the service gives no sentence of its own. */
export const USERNAME_NOT_SAVED = 'That name could not be saved. Try again.';

const messageOf = (error: unknown): string => {
  if (typeof error === 'string' && error.trim()) return error;
  if (error instanceof Error && error.message) return error.message;
  return USERNAME_NOT_SAVED;
};

/** Checks then saves a typed username. Never throws: a refusal comes back as one plain sentence. */
export async function saveUsername(save: (username: string) => Promise<AccountView>, raw: string): Promise<{ view: AccountView | null; problem: string | null }> {
  const problem = usernameProblem(raw);
  if (problem) return { view: null, problem };
  try {
    return { view: await save(normalizeUsername(raw)), problem: null };
  } catch (error) {
    return { view: null, problem: messageOf(error) };
  }
}

export function UsernameField({
  username,
  onSave,
  onSaved,
  problem: shownProblem = null,
}: {
  username: string | null;
  onSave: (username: string) => Promise<AccountView>;
  onSaved: (view: AccountView) => void;
  /** A sentence to show from the start (tests and previews). */
  problem?: string | null;
}) {
  const [draft, setDraft] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  const [problem, setProblem] = useState<string | null>(shownProblem);
  const value = draft ?? username ?? '';
  const changed = draft !== null && normalizeUsername(draft) !== (username ?? '');

  const submit = async () => {
    if (!changed || busy) return;
    setBusy(true);
    const result = await saveUsername(onSave, value);
    setBusy(false);
    setProblem(result.problem);
    if (result.view) {
      setDraft(null);
      onSaved(result.view);
    }
  };

  return (
    <form
      className="flex flex-wrap items-start gap-2"
      onSubmit={(event) => {
        event.preventDefault();
        void submit();
      }}
    >
      <Field label="Username" error={problem ?? undefined} hint="3 to 20 letters, digits or underscores." className="max-w-72 flex-1">
        <Input
          value={value}
          onChange={(event) => {
            setDraft(event.target.value);
            setProblem(null);
          }}
          leading={<span className="font-pixel text-px-1 text-ink-muted">@</span>}
          maxLength={21}
          autoComplete="off"
          autoCapitalize="none"
          spellCheck={false}
        />
      </Field>
      <Button type="submit" disabled={!changed} loading={busy} className="mt-7">
        Save name
      </Button>
    </form>
  );
}
