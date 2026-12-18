/*
 * The main window's sidebar: the ship and the FlowShip wordmark, the command
 * menu trigger, the Scribe / Agent / Code switcher, and the current mode's
 * views right under it (Scribe's in groups split by a rule). While Settings is
 * open: the way back, and its seven sections. At the bottom: the streak, a reminder of the talk
 * key (hidden on a short window), and Settings and Account side by side.
 */
import type { MouseEvent } from 'react';
import { cn } from '@ui/components/cn';
import { ModeSwitcher } from '@ui/components/segmented-control';
import { FrameLayer, type FlowMode } from '@ui/components/pixel';
import { PixelIcon, type IconName } from '@ui/icons/PixelIcon';
import { SidebarLogo } from './account/plan-logo';
import { isNative } from '@/bridge';
import { Keys } from './kit';
import { StreakChip } from './streak';
import { key, type KeySpec } from './format';
import { Fragment } from 'react';
import { Rule } from './kit';
import { SCRIBE_GROUPS, SETTINGS_SECTIONS, VIEWS, defaultPage, hrefFor, pagesOf, type SettingsSection, type View } from './routes';

/** Prefix for the mode tabs and their panels (modeTabIds). */
export const MODE_ID_PREFIX = 'main-mode';

export interface SidebarProps {
  view: View;
  mode: FlowMode;
  onModeChange: (mode: FlowMode) => void;
  /** The selected mode's tab was pressed again (from Settings, it leads back to the mode). */
  onModeReselect: (mode: FlowMode) => void;
  /** Goes to a view, or to one of its pages. */
  onNavigate: (view: View, page?: string) => void;
  /** Settings is open: its sections, the one shown, and the way back. */
  settingsSection: SettingsSection;
  /** The page shown, for Agent and Code, whose pages are listed here. */
  page?: string;
  /** Opens a Settings section, or one of its pages. */
  onSettingsSection: (section: SettingsSection, page?: string) => void;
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
        compact ? 'h-8' : 'h-9',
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
  page,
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
        inSettings ? 'gap-2' : 'gap-4',
        // The browser preview keeps its page switcher in the bottom left corner; leave room for it.
        isNative ? 'pb-3' : 'pb-12',
      )}
    >
      <div className="flex shrink-0 items-center px-1">
        <SidebarLogo />
      </div>

      <button
        type="button"
        aria-haspopup="dialog"
        aria-expanded={paletteOpen}
        aria-keyshortcuts="Meta+K Control+K"
        onClick={(event) => onOpenPalette(event.currentTarget)}
        className={cn(
          'group/trigger relative isolate flex h-8 w-full shrink-0 cursor-pointer items-center gap-2 px-2 text-left text-[14px] leading-5 text-ink-muted hover:text-ink',
          // Settings lists every section; on a short window the trigger gives way to them (Command K still opens it).
          inSettings && '[@media(max-height:599px)]:hidden',
        )}
      >
        <FrameLayer className="[--frame-fill:var(--paper)] group-hover/trigger:[--frame-fill:var(--paper-raised)]" />
        <PixelIcon name="search" className="shrink-0" />
        <span className="min-w-0 flex-1 truncate">Search or jump to</span>
        <Keys keys={[key(apple ? 'command' : 'ctrl'), key('k')]} size="sm" />
      </button>

      {inSettings ? (
        <NavItem href={hrefFor({ view: backView })} label={`Back to ${VIEWS[backView].label}`} icon="chevron-left" compact active={false} onActivate={() => onNavigate(backView)} />
      ) : (
      <div
        className="shrink-0"
        onClickCapture={(event) => {
          const tab = (event.target as HTMLElement).closest('[role="tab"]');
          if (tab?.getAttribute('aria-selected') === 'true') onModeReselect(mode);
        }}
      >
        <ModeSwitcher size="sm" fill idPrefix={MODE_ID_PREFIX} value={mode} onValueChange={onModeChange} aria-label="Mode" />
      </div>
      )}

      {inSettings ? (
        <div className="flex flex-col">
          <ul aria-label="Settings sections" className="flex min-h-0 flex-col gap-1 overflow-y-auto">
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
          {SCRIBE_GROUPS.map((group, g) => (
            <Fragment key={group.join('-')}>
              {g > 0 && (
                <li aria-hidden className="px-2 py-1">
                  <Rule />
                </li>
              )}
              {group.map((v) => (
                <li key={v}>
                  <NavItem href={hrefFor({ view: v })} label={VIEWS[v].label} icon={VIEWS[v].icon} active={view === v} onActivate={() => onNavigate(v)} />
                </li>
              ))}
            </Fragment>
          ))}
        </ul>
      ) : (
        <div className="flex flex-col gap-3">
          {/* Agent and Code: their pages, under the mode they belong to. */}
          <ul aria-label={mode === 'agent' ? 'Agent pages' : 'Code pages'} className="flex flex-col gap-1">
            {pagesOf(mode).map((p) => (
              <li key={p.id}>
                <NavItem
                  href={hrefFor({ view: mode, page: p.id })}
                  label={p.label}
                  icon={p.icon ?? VIEWS[mode].icon}
                  active={view === mode && (page ?? defaultPage(mode)) === p.id}
                  onActivate={() => onNavigate(mode, p.id)}
                />
              </li>
            ))}
          </ul>
          <p className="px-2 text-[13px] leading-5 text-ink-muted">{MODE_NOTE[mode](deviceWord)}</p>
        </div>
      )}

      <div className={cn('mt-auto flex shrink-0 flex-col gap-3', inSettings ? 'pt-0' : 'pt-2')}>
        <StreakChip onOpen={() => onNavigate('home', 'streak')} />
        {!inSettings && (
          // A reminder only: on a short window it gives way to the views above (Home > How to dictate has it too).
          <p className="flex flex-wrap items-center gap-x-2 gap-y-1 px-2 text-[13px] leading-5 text-ink-muted [@media(max-height:599px)]:hidden">
            <span>Hold</span>
            <Keys keys={talkKeys} size="sm" />
            <span>to talk in any app.</span>
          </p>
        )}
        {!inSettings && (
          // Settings and Account side by side, so the bottom of the sidebar stays one row.
          <ul aria-label="Settings and account" className="grid grid-cols-2 gap-1">
            <li className="min-w-0">
              <NavItem href={hrefFor({ view: 'settings' })} label={VIEWS.settings.label} icon={VIEWS.settings.icon} compact active={false} onActivate={() => onNavigate('settings')} />
            </li>
            <li className="min-w-0">
              <NavItem
                href={hrefFor({ view: 'settings', section: 'general', page: 'account' })}
                label="Account"
                icon="user"
                compact
                active={false}
                onActivate={() => onSettingsSection('general', 'account')}
              />
            </li>
          </ul>
        )}
      </div>
    </nav>
  );
}
