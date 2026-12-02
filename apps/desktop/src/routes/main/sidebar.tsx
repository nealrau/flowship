/*
 * The main window's sidebar: the ship and the FlowShip wordmark, the command
 * menu trigger, the Scribe / Agent / Code switcher, the current mode's
 * navigation (or, while Settings is open, its sections), a reminder of the
 * talk key, and Settings at the bottom.
 */
import type { MouseEvent } from 'react';
import { cn } from '@ui/components/cn';
import { ModeSwitcher } from '@ui/components/segmented-control';
import { FrameLayer, type FlowMode } from '@ui/components/pixel';
import { PixelIcon, type IconName } from '@ui/icons/PixelIcon';
import { isNative } from '@/bridge';
import { brand } from './brand';
import { Keys } from './kit';
import { key, type KeySpec } from './format';
import { SCRIBE_VIEWS, SETTINGS_SECTIONS, VIEWS, hrefFor, type SettingsSection, type View } from './routes';

/** Prefix for the mode tabs and their panels (modeTabIds). */
export const MODE_ID_PREFIX = 'main-mode';

export interface SidebarProps {
  view: View;
  mode: FlowMode;
  onModeChange: (mode: FlowMode) => void;
  /** The selected mode's tab was pressed again (from Settings, it leads back to the mode). */
  onModeReselect: (mode: FlowMode) => void;
  onNavigate: (view: View) => void;
  /** Settings is open: its sections, the one in view, and the way back. */
  settingsSection: SettingsSection;
  onSettingsSection: (section: SettingsSection) => void;
  backView: View;
  onOpenPalette: (from?: Element | null) => void;
  paletteOpen: boolean;
  /** Command on a Mac, Control elsewhere. */
  apple: boolean;
  talkKeys: readonly KeySpec[];
  deviceWord: string;
}

interface ItemProps {
  href: string;
  label: string;
  icon: IconName;
  active: boolean;
  /** "page" for screens, "true" for the section in view. */
  current?: 'page' | 'true';
  compact?: boolean;
  onActivate: () => void;
}

function NavItem({ href, label, icon, active, current = 'page', compact = false, onActivate }: ItemProps) {
  const onClick = (event: MouseEvent<HTMLAnchorElement>) => {
    // In the browser preview, let modified clicks open a new tab as links do.
    if (!isNative && (event.metaKey || event.ctrlKey || event.shiftKey || event.altKey)) return;
    event.preventDefault();
    onActivate();
  };
  return (
    <a
      href={href}
      aria-current={active ? current : undefined}
      onClick={onClick}
      className={cn(
        'group/nav relative isolate flex select-none items-center gap-2.5 px-2 font-pixel text-px-1 active:translate-y-px',
        compact ? 'h-7' : 'h-8',
        active ? 'text-ink' : 'text-ink-muted hover:text-ink',
      )}
    >
      <FrameLayer
        className={
          active
            ? '[--frame-fill:var(--paper)]'
            : '[--frame-color:transparent] [--frame-fill:transparent] group-hover/nav:[--frame-fill:var(--paper)]'
        }
      />
      <PixelIcon name={icon} className="shrink-0" />
      <span className="truncate">{label}</span>
    </a>
  );
}

const MODE_NOTE: Record<Exclude<FlowMode, 'scribe'>, (device: string) => string> = {
  agent: (device) => `Experimental. Flow plans on this ${device} and can get things wrong, so read the plan before you run it.`,
  code: () => 'Experimental. Flow can get things wrong, so read each change before you allow it.',
};

export function Sidebar({
  view,
  mode,
  onModeChange,
  onModeReselect,
  onNavigate,
  settingsSection,
  onSettingsSection,
  backView,
  onOpenPalette,
  paletteOpen,
  apple,
  talkKeys,
  deviceWord,
}: SidebarProps) {
  const inSettings = view === 'settings';
  return (
    <nav
      aria-label="Main"
      className={cn(
        'flex w-[270px] shrink-0 flex-col overflow-y-auto border-r border-rule bg-paper-sunken px-3 pt-4',
        inSettings ? 'gap-3' : 'gap-4',
        // The browser preview keeps its page switcher in the bottom left corner; leave room for it.
        isNative ? 'pb-3' : 'pb-12',
      )}
    >
      <div className="flex h-8 shrink-0 items-center gap-2 px-1 text-ink">
        <PixelIcon name="ship" size={32} className="shrink-0" />
        <span className="font-display text-disp-1">{brand.name}</span>
      </div>

      <button
        type="button"
        aria-haspopup="dialog"
        aria-expanded={paletteOpen}
        aria-keyshortcuts="Meta+K Control+K"
        onClick={(event) => onOpenPalette(event.currentTarget)}
        className="group/trigger relative isolate flex h-8 w-full shrink-0 cursor-pointer items-center gap-2 px-2 text-left text-[14px] leading-5 text-ink-muted hover:text-ink"
      >
        <FrameLayer className="[--frame-fill:var(--paper)] group-hover/trigger:[--frame-fill:var(--paper-raised)]" />
        <PixelIcon name="search" className="shrink-0" />
        <span className="min-w-0 flex-1 truncate">Search or jump to</span>
        <Keys keys={[key(apple ? 'command' : 'ctrl'), key('k')]} size="sm" />
      </button>

      <div
        className="shrink-0"
        onClickCapture={(event) => {
          const tab = (event.target as HTMLElement).closest('[role="tab"]');
          if (tab?.getAttribute('aria-selected') === 'true') onModeReselect(mode);
        }}
      >
        <ModeSwitcher size="sm" idPrefix={MODE_ID_PREFIX} value={mode} onValueChange={onModeChange} aria-label="Mode" />
      </div>

      {inSettings ? (
        <div className="flex flex-col gap-2">
          <button
            type="button"
            onClick={() => onNavigate(backView)}
            className="flex h-7 cursor-pointer items-center gap-1.5 self-start px-1 text-[13px] leading-5 text-ink-muted hover:text-ink hover:underline hover:underline-offset-4"
          >
            <PixelIcon name="chevron-left" className="shrink-0" />
            Back to {VIEWS[backView].label}
          </button>
          <ul aria-label="Settings sections" className="flex flex-col">
            {SETTINGS_SECTIONS.map((s) => (
              <li key={s.id}>
                <NavItem
                  href={hrefFor({ view: 'settings', section: s.id })}
                  label={s.label}
                  icon={s.icon}
                  compact
                  current="true"
                  active={settingsSection === s.id}
                  onActivate={() => onSettingsSection(s.id)}
                />
              </li>
            ))}
          </ul>
        </div>
      ) : mode === 'scribe' ? (
        <ul aria-label="Scribe" className="flex flex-col gap-1">
          {SCRIBE_VIEWS.map((v) => (
            <li key={v}>
              <NavItem href={hrefFor({ view: v })} label={VIEWS[v].label} icon={VIEWS[v].icon} active={view === v} onActivate={() => onNavigate(v)} />
            </li>
          ))}
        </ul>
      ) : (
        <p className="px-2 text-[13px] leading-5 text-ink-muted">{MODE_NOTE[mode](deviceWord)}</p>
      )}

      <div className="mt-auto flex shrink-0 flex-col gap-3 pt-2">
        {!inSettings && (
          <p className="flex flex-wrap items-center gap-x-2 gap-y-1 px-2 text-[13px] leading-5 text-ink-muted">
            <span>Hold</span>
            <Keys keys={talkKeys} size="sm" />
            <span>to talk in any app.</span>
          </p>
        )}
        <NavItem href={hrefFor({ view: 'settings' })} label={VIEWS.settings.label} icon={VIEWS.settings.icon} active={inSettings} onActivate={() => onNavigate('settings')} />
      </div>
    </nav>
  );
}
