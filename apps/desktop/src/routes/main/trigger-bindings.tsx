/*
 * Settings > Keyboard > Shortcuts (idea 1): the trigger key alone, or held
 * with one more key, starts a function the user picks. One row per chord;
 * a key already in use is refused with the reason; a key that already does
 * something (fn + A moves the focus to the Dock, Right Command + A selects
 * all) is added only after the user reads what it replaces; Reset brings
 * back the defaults. Keys are the letters the user sees on their own
 * keyboard. The rules match flowship_core::bindings.
 */
import { ModeBadge, kindOfFunction } from '@/components/voice-mode';
import { useState } from 'react';
import { Button } from '@ui/components/button';
import { Input, Select, type SelectOption } from '@ui/components/input';
import {
  add, assign, chordFor, chordKey, effective, FUNCTIONS, remove, replaces, resetBindings, triggerDefaults, type BindingSetting, type BindResult, type BoundFunction,
} from '@/bridge/areas/triggers';
import type { PushKey, Settings } from '@/bridge/types';
import { MarkNote, Note, Rule } from './kit';

/** What a bound key costs with Right Alt as the trigger on Windows, where Right Alt is AltGr on many layouts. */
export const ALTGR_NOTE = 'On keyboards that type characters with Right Alt (AltGr), those characters are not typed while a key is bound. Choose another trigger if you use them.';

/**
 * The AltGr line, on Windows only, when the saved trigger is Right Alt. Windows offers Ctrl + Win here and starts
 * with it; Right Alt is never the default there, but a saved setting can name it, and the key hook honors it.
 */
export function altGrNote(windows: boolean, saved: PushKey | undefined): string | null {
  return windows && saved === 'right-option' ? ALTGR_NOTE : null;
}

const ALL: SelectOption<BoundFunction>[] = FUNCTIONS.map((f) => ({ value: f.id, label: f.label }));
const ALONE: SelectOption<BoundFunction>[] = FUNCTIONS.filter((f) => f.alone).map((f) => ({ value: f.id, label: f.label }));

export function TriggerBindings({ settings, update, talk, windows }: { settings: Settings | null; update: (patch: Partial<Settings>) => Promise<void>; talk: string; windows: boolean }) {
  const triggers = settings?.triggers ?? triggerDefaults;
  const pushKey = windows ? 'ctrl-win' : (settings?.pushKey ?? 'fn');
  const saved: BindingSetting[] = triggers.bindings?.length ? triggers.bindings : triggerDefaults.bindings;
  const list = effective(saved, pushKey);
  const [problem, setProblem] = useState<string | null>(null);
  const [key, setKey] = useState('');
  const [fn, setFn] = useState<BoundFunction>('code');
  const [warning, setWarning] = useState<string | null>(null);

  const apply = (result: BindResult) => {
    if (!result.ok) {
      setProblem(result.message);
      return false;
    }
    setProblem(null);
    setWarning(null);
    void update({ triggers: { ...triggers, bindings: result.bindings } });
    return true;
  };

  const tryAdd = (confirmed: boolean) => {
    const replaced = chordFor(key) ? replaces(pushKey, key) : null;
    if (replaced && !confirmed) {
      setWarning(`${talk} + ${key.toUpperCase()} ${replaced} on this computer. FlowShip takes it over.`);
      return;
    }
    if (apply(add(saved, key, fn))) setKey('');
  };

  return (
    <div className="flex flex-col gap-1 py-3">
      <span className="font-pixel text-px-1 text-ink">Shortcuts</span>
      <p className="text-[13px] leading-5 text-ink-muted">Hold {talk} alone, or with one more key, to start what you pick here. Keys are the letters on your keyboard.</p>
      <ul className="flex flex-col" aria-label="Shortcuts">
        {list.map((b, i) => {
          const k = chordKey(b.chord);
          const words = k ? `${talk} + ${k.toUpperCase()}` : `${talk} alone`;
          const replaced = k ? replaces(pushKey, k) : null;
          return (
            <li key={b.chord} className="flex flex-col">
              {i > 0 && <Rule />}
              <div className="flex flex-wrap items-center justify-between gap-3 py-2">
                <span className="flex flex-col">
                  <span className="flex items-center gap-2 font-pixel text-px-1 text-ink">
                    {kindOfFunction(b.function) && <ModeBadge kind={kindOfFunction(b.function)!} showLabel={false} />}
                    {words}
                  </span>
                  {replaced && <span className="text-[12px] leading-4 text-ink-muted">Without FlowShip, it {replaced}.</span>}
                </span>
                <span className="flex items-center gap-2">
                  <Select<BoundFunction>
                    aria-label={`What ${words} starts`}
                    options={k ? ALL : ALONE}
                    value={b.function}
                    disabled={!settings}
                    onValueChange={(value) => apply(assign(saved, b.chord, value))}
                    className="w-56"
                  />
                  {k && (
                    <Button size="sm" variant="ghost" onClick={() => apply(remove(saved, b.chord))} aria-label={`Remove ${words}`}>
                      Remove
                    </Button>
                  )}
                </span>
              </div>
            </li>
          );
        })}
      </ul>
      <form
        className="flex flex-wrap items-center gap-2 pt-2"
        onSubmit={(event) => {
          event.preventDefault();
          tryAdd(false);
        }}
      >
        <span className="font-pixel text-px-1 text-ink-muted">{talk} +</span>
        <Input
          value={key}
          maxLength={1}
          aria-label="Second key"
          placeholder="Key"
          onChange={(event) => {
            setKey(event.target.value.slice(-1));
            setWarning(null);
          }}
          wrapperClassName="w-16"
        />
        <Select<BoundFunction> aria-label="What the new shortcut starts" options={ALL} value={fn} onValueChange={setFn} className="w-56" />
        <Button size="sm" type="submit" disabled={!settings || !key.trim()}>
          Add
        </Button>
        <span className="flex-1" />
        <Button size="sm" variant="ghost" disabled={!settings} onClick={() => apply({ ok: true, bindings: resetBindings() })}>
          Reset
        </Button>
      </form>
      {warning && (
        <div className="flex flex-wrap items-center gap-3 pt-1">
          <MarkNote>{warning}</MarkNote>
          <Button size="sm" onClick={() => tryAdd(true)}>
            Use it anyway
          </Button>
        </div>
      )}
      {problem && <MarkNote className="pt-1">{problem}</MarkNote>}
      {altGrNote(windows, settings?.pushKey) && <Note className="pt-1">{ALTGR_NOTE}</Note>}
      {/* Ctrl + Win is a modifier trigger too: on Windows a second key works once it is added here (part B). */}
      {pushKey !== 'fn' && pushKey !== 'f19' && (
        <Note className="pt-1">With {talk} as the trigger, a second key works only if you add it here, because those keys already type or run shortcuts.</Note>
      )}
    </div>
  );
}
