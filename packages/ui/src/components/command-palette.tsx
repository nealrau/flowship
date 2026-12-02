/*
 * CommandPalette and CommandPanel: a Cmd+K launcher for FlowShip's actions.
 *
 * Adapted from "Command Palette" (px-command) by lumesec on 21st.dev
 * (https://21st.dev/@lumesec/components/px-command). Kept: a trigger button
 * with aria-haspopup="dialog", aria-expanded and aria-keyshortcuts; Cmd+K or
 * Ctrl+K anywhere (not with Shift or Alt, ignoring key repeat); controlled or
 * uncontrolled open; a status line that reports the command that ran; grouped
 * commands whose headings hide while searching; fuzzy search with matched
 * letters emphasized; a combobox input with aria-activedescendant over a
 * listbox of options, groups labelled by their headings; arrows that wrap,
 * Enter to run, Escape to close, Tab kept in the input, no action during IME
 * composition; pointer hover moves the highlight; the empty-results line;
 * the footer of key hints; focus returning on close. Changed for FlowShip: the
 * spring-animated canvas highlight becomes an inverted ink row with a pixel
 * caret that jumps (no spring, no canvas); matched letters are underlined; the
 * rounded card, soft shadow and dark scrim become a stepped frame, hard shadow
 * and dithered backdrop (see Dialog); shortcuts render as Keycaps; the search
 * glyph is the pixel search icon; the fuzzy matcher is our own; a CommandPanel
 * export renders the panel inline for previews.
 */
import { useEffect, useId, useLayoutEffect, useMemo, useRef, useState, useSyncExternalStore, type KeyboardEvent, type ReactNode } from 'react';
import { cn } from './cn';
import { PixelIcon } from '../icons/PixelIcon';
import { Dialog } from './dialog';
import { Highlighted, fuzzyMatch, type FuzzyMatch } from './fuzzy';
import { Keycap, Shortcut, describeKey } from './keycap';
import { FrameLayer, PixelGlyph } from './pixel';
import { useControllableState } from './hooks';

export interface CommandItem {
  /** What the command does; this text is searched. */
  label: string;
  /** Heading the command is listed under while the query is empty. */
  group: string;
  /** Key names for the hint at the end of the row, such as ["cmd", "n"]. */
  shortcut?: readonly string[];
  /** Extra words that also match, such as synonyms. */
  keywords?: string;
  disabled?: boolean;
}

interface Result {
  item: CommandItem;
  match: FuzzyMatch;
}

function search(items: readonly CommandItem[], query: string): Result[] {
  const out: Result[] = [];
  for (const item of items) {
    if (item.disabled) continue;
    const match = fuzzyMatch(query, item.label) ?? (item.keywords && fuzzyMatch(query, item.keywords) ? { score: -5, indices: [] } : null);
    if (match) out.push({ item, match });
  }
  if (query.trim()) out.sort((a, b) => b.match.score - a.match.score);
  return out;
}

export interface CommandPanelProps {
  items: readonly CommandItem[];
  onRun: (item: CommandItem) => void;
  onClose?: () => void;
  /** Focus the input on mount. The modal palette does; inline previews do not. */
  autoFocus?: boolean;
  defaultQuery?: string;
  placeholder?: string;
  className?: string;
}

/** The search field, the grouped list and the key hints. Works inline or inside the modal palette. */
export function CommandPanel({ items, onRun, onClose, autoFocus = false, defaultQuery = '', placeholder = 'Type a command or search', className }: CommandPanelProps) {
  const baseId = useId();
  const listId = `${baseId}list`;
  const optionId = (i: number) => `${baseId}opt${i}`;
  const [query, setQuery] = useState(defaultQuery);
  const [highlighted, setHighlighted] = useState(0);
  const results = useMemo(() => search(items, query), [items, query]);
  const active = Math.min(highlighted, results.length - 1);
  const inputRef = useRef<HTMLInputElement | null>(null);
  const listRef = useRef<HTMLDivElement | null>(null);
  const optionRefs = useRef<(HTMLDivElement | null)[]>([]);

  const searching = query.trim().length > 0;
  const sections = useMemo(() => {
    const out: { group: string | null; entries: { result: Result; index: number }[] }[] = [];
    results.forEach((result, index) => {
      const group = searching ? null : result.item.group;
      const last = out[out.length - 1];
      if (last && last.group === group) last.entries.push({ result, index });
      else out.push({ group, entries: [{ result, index }] });
    });
    return out;
  }, [results, searching]);

  useEffect(() => {
    if (autoFocus) inputRef.current?.focus({ preventScroll: true });
  }, [autoFocus]);

  // Keep the highlighted row in view inside the list only.
  useLayoutEffect(() => {
    const list = listRef.current;
    const option = optionRefs.current[active];
    if (!list || !option) return;
    if (option.offsetTop < list.scrollTop) list.scrollTop = option.offsetTop - 4;
    else if (option.offsetTop + option.offsetHeight > list.scrollTop + list.clientHeight) list.scrollTop = option.offsetTop + option.offsetHeight - list.clientHeight + 4;
  }, [active, results]);

  const onKeyDown = (event: KeyboardEvent<HTMLInputElement>) => {
    if (event.nativeEvent.isComposing) return;
    if (event.key === 'ArrowDown' || event.key === 'ArrowUp') {
      event.preventDefault();
      if (results.length) setHighlighted((active + (event.key === 'ArrowDown' ? 1 : -1) + results.length) % results.length);
    } else if (event.key === 'Home' && event.ctrlKey) {
      event.preventDefault();
      setHighlighted(0);
    } else if (event.key === 'End' && event.ctrlKey) {
      event.preventDefault();
      setHighlighted(results.length - 1);
    } else if (event.key === 'Enter') {
      event.preventDefault();
      const result = results[active];
      if (result) onRun(result.item);
    } else if (event.key === 'Escape') {
      if (!onClose) return;
      event.preventDefault();
      event.stopPropagation();
      onClose();
    } else if (event.key === 'Tab') {
      event.preventDefault();
    }
  };

  const renderOption = ({ result: { item, match }, index }: { result: Result; index: number }) => {
    const on = index === active;
    return (
      <div
        key={`${item.group}/${item.label}`}
        ref={(node) => {
          optionRefs.current[index] = node;
        }}
        id={optionId(index)}
        role="option"
        aria-selected={on}
        onPointerMove={() => {
          if (!on) setHighlighted(index);
        }}
        onClick={() => onRun(item)}
        className={cn('flex h-8 cursor-pointer items-center gap-2 px-2 text-[14px] leading-5', on ? 'bg-ink text-paper' : 'text-ink')}
      >
        <span className="flex w-1 shrink-0">{on && <PixelGlyph name="caret" />}</span>
        <span className="min-w-0 flex-1 truncate">
          <Highlighted text={item.label} indices={match.indices} restClassName={on ? undefined : searching ? 'text-ink-muted' : undefined} matchClassName={on ? 'text-paper' : 'text-ink'} />
        </span>
        {item.shortcut && <span className={cn('flex shrink-0 items-center gap-1 font-pixel text-px-1', on ? 'text-paper' : 'text-ink-faint')}>{item.shortcut.map((k) => describeKey(k).glyph).join(' ')}</span>}
      </div>
    );
  };

  return (
    <div className={cn('flex flex-col', className)}>
      <div className="flex items-center gap-2 px-3">
        <PixelIcon name="search" className="text-ink-muted" />
        <input
          ref={inputRef}
          type="text"
          role="combobox"
          aria-expanded="true"
          aria-controls={listId}
          aria-autocomplete="list"
          aria-activedescendant={active >= 0 ? optionId(active) : undefined}
          aria-label="Command"
          placeholder={placeholder}
          autoComplete="off"
          spellCheck={false}
          value={query}
          onChange={(event) => {
            setQuery(event.target.value);
            setHighlighted(0);
          }}
          onKeyDown={onKeyDown}
          className="h-12 min-w-0 flex-1 bg-transparent text-[15px] leading-5 text-ink outline-none placeholder:text-ink-faint"
        />
        {onClose && <Keycap k="esc" size="sm" />}
      </div>
      <div aria-hidden className="px-rule mx-1" />
      <div ref={listRef} className="relative max-h-[min(320px,50vh)] overflow-auto p-1">
        <div id={listId} role="listbox" aria-label="Commands">
          {sections.map((section, s) =>
            section.group === null ? (
              section.entries.map(renderOption)
            ) : (
              <div key={`${s}-${section.group}`} role="group" aria-labelledby={`${baseId}g${s}`}>
                <div id={`${baseId}g${s}`} role="presentation" className="px-2 pt-2 pb-1 font-pixel text-px-1 text-ink-faint">
                  {section.group}
                </div>
                {section.entries.map(renderOption)}
              </div>
            ),
          )}
        </div>
        {results.length === 0 && <p className="px-3 py-4 text-[14px] leading-5 text-ink-muted">No commands match. Try another word.</p>}
      </div>
      <div aria-hidden className="px-rule mx-1" />
      <div className="flex flex-wrap items-center gap-x-4 gap-y-2 px-3 py-2 text-[13px] leading-5 text-ink-muted">
        <span className="flex items-center gap-1">
          <Keycap k="up" size="sm" />
          <Keycap k="down" size="sm" /> to move
        </span>
        <span className="flex items-center gap-1">
          <Keycap k="enter" size="sm" /> to run
        </span>
        {onClose && (
          <span className="flex items-center gap-1">
            <Keycap k="esc" size="sm" /> to close
          </span>
        )}
      </div>
    </div>
  );
}

/* ---------------------------------------------------------------- palette */

const subscribeNever = () => () => {};
const isApple = () => /Mac|iPhone|iPad/.test(navigator.platform);

function isPaletteShortcut(event: globalThis.KeyboardEvent) {
  return (event.ctrlKey || event.metaKey) && !event.shiftKey && !event.altKey && event.key.toLowerCase() === 'k';
}

export interface CommandPaletteProps {
  items: readonly CommandItem[];
  open?: boolean;
  defaultOpen?: boolean;
  onOpenChange?: (open: boolean) => void;
  /** Cmd+K or Ctrl+K anywhere opens and closes the palette. */
  hotkey?: boolean;
  /** Called after the palette closes, with the command to run. */
  onCommand?: (item: CommandItem) => void;
  /** Trigger text. */
  label?: ReactNode;
  className?: string;
}

export function CommandPalette({ items, open: openProp, defaultOpen = false, onOpenChange, hotkey = false, onCommand, label = 'Search or jump to', className }: CommandPaletteProps) {
  const [open, setOpen] = useControllableState({ value: openProp, defaultValue: defaultOpen, onChange: onOpenChange });
  const [lastRun, setLastRun] = useState<string | null>(null);
  const apple = useSyncExternalStore(subscribeNever, isApple, () => true);
  const triggerRef = useRef<HTMLButtonElement | null>(null);
  // Outlines grow from the trigger when it was clicked; Command K has no source, so the panel drops in.
  const [fromTrigger, setFromTrigger] = useState(false);

  useEffect(() => {
    if (!hotkey) return;
    const onKeyDown = (event: globalThis.KeyboardEvent) => {
      if (!isPaletteShortcut(event) || event.defaultPrevented) return;
      event.preventDefault();
      // Holding the keys must not flicker the palette open and closed.
      if (!event.repeat) {
        setFromTrigger(false);
        setOpen((current) => !current);
      }
    };
    document.addEventListener('keydown', onKeyDown);
    return () => document.removeEventListener('keydown', onKeyDown);
  }, [hotkey, setOpen]);

  const run = (item: CommandItem) => {
    setOpen(false);
    setLastRun(item.label);
    onCommand?.(item);
  };

  const status = lastRun !== null ? `Ran "${lastRun}"` : hotkey ? `Press ${apple ? 'Command' : 'Control'} K anywhere on the page` : '';

  return (
    <div className={cn('flex w-full flex-col gap-2', className)}>
      <button
        ref={triggerRef}
        type="button"
        aria-haspopup="dialog"
        aria-expanded={open}
        aria-keyshortcuts={hotkey ? 'Meta+K Control+K' : undefined}
        onClick={() => {
          setFromTrigger(true);
          setOpen(true);
        }}
        className="group/trigger relative isolate flex h-8 w-full cursor-pointer items-center gap-2 px-2 text-left text-[14px] leading-5 text-ink-muted hover:text-ink"
      >
        <FrameLayer className="[--frame-fill:var(--paper-sunken)] group-hover/trigger:[--frame-fill:var(--paper-raised)]" />
        <PixelIcon name="search" />
        <span className="min-w-0 flex-1 truncate">{label}</span>
        {hotkey && <Shortcut keys={[apple ? 'cmd' : 'ctrl', 'k']} size="sm" />}
      </button>
      <span aria-live="polite" className="min-h-5 text-[13px] leading-5 text-ink-muted">
        {status}
      </span>
      <Dialog open={open} onOpenChange={setOpen} aria-label="Command menu" placement="top" origin={fromTrigger ? triggerRef : null} className="w-[min(560px,100%)]">
        <CommandPanel items={items} onRun={run} onClose={() => setOpen(false)} autoFocus />
      </Dialog>
    </div>
  );
}

export default CommandPalette;
