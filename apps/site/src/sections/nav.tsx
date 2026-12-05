/*
 * Site navigation: a sticky paper bar with a hard ink rule, the section links,
 * two menus (Modes and Download), the Sound and Motion switches, and the
 * download button.
 *
 * Menus follow docs/design/motion.md, recipe 9: with a mouse, resting 50 ms on
 * a trigger opens its panel, and once a menu is open, moving to the other
 * trigger switches at once. An 8 px bridge keeps the pointer's path open, and
 * the panel closes 150 ms after the pointer leaves. Panels arrive through a
 * three-step dither (solid at 150 ms) and leave through a two-step one
 * (100 ms). While a menu is open the other items fall back to ink-muted.
 * Items show a 1 px frame and the caret glyph on hover or focus; choosing one
 * blinks it (inverted, plain, inverted), then the menu closes and the link
 * runs. Keyboard: Enter, Space, or Down opens on the first item, Up on the
 * last; Up and Down move, Left and Right move between top items (opening the
 * neighbor's menu if one was open), Home and End jump, Esc closes and returns
 * to the trigger, Tab out closes.
 *
 * Below 1024 px the links fold into a menu (recipe 10): a dithered veil, the
 * panel revealed top to bottom in four steps, focus kept inside, the page
 * held still; it closes at once and returns focus to the Menu button.
 */
import { useEffect, useId, useRef, useState, type KeyboardEvent, type MouseEvent } from 'react';
import { brand, links } from '@site/brand';
import { useSound } from '@site/lib/sound';
import { motionAllowed } from '@site/lib/motion';
import { SoundToggle } from '@site/components/sound-toggle';
import { MotionToggle } from '@site/components/motion-toggle';
import { PxLink } from '@site/components/px';
import { Icon } from '@site/components/icon';
import { ModeIcon, type ModeId } from '@site/components/mode-icon';
import { PixelGlyph } from '@ui/components/pixel';
import { focusableIn } from '@ui/components/hooks';
import { cn } from '@ui/lib/utils';
import { LogoBadge } from '@art/LogoBadge.tsx';

interface MenuItem {
  label: string;
  href: string;
  external?: boolean;
  /** A mode's link shows that mode's icon. */
  mode?: ModeId;
}

type Top =
  | { kind: 'link'; label: string; href: string; github?: boolean; srHint?: string }
  | { kind: 'menu'; id: string; label: string; items: MenuItem[] };

const TOP: Top[] = [
  {
    kind: 'menu',
    id: 'modes',
    label: 'Modes',
    items: [
      { label: 'Scribe', href: '#scribe', mode: 'scribe' },
      { label: 'Agent', href: '#agent', mode: 'agent' },
      { label: 'Code', href: '#code', mode: 'code' },
    ],
  },
  { kind: 'link', label: 'Local', href: '#local' },
  { kind: 'link', label: 'Specs', href: '#specs' },
  { kind: 'link', label: 'Open source', href: links.source, github: true, srHint: ', on GitHub' },
  { kind: 'link', label: 'Pricing', href: '#pricing' },
  {
    kind: 'menu',
    id: 'download',
    label: 'Download',
    items: [
      { label: 'Mac (stable)', href: links.macDmg, external: true },
      { label: 'Dev builds', href: links.devReleases, external: true },
      { label: 'All releases', href: links.releases, external: true },
      { label: 'Install notes', href: '#download' },
    ],
  },
];

/** The flat list for the phone menu. */
const FLAT: { label: string; href: string; github?: boolean; srHint?: string; mode?: ModeId }[] = [
  { label: 'Scribe', href: '#scribe', mode: 'scribe' },
  { label: 'Agent', href: '#agent', mode: 'agent' },
  { label: 'Code', href: '#code', mode: 'code' },
  { label: 'Local', href: '#local' },
  { label: 'Specs', href: '#specs' },
  { label: 'Open source', href: links.source, github: true, srHint: ', on GitHub' },
  { label: 'Pricing', href: '#pricing' },
  { label: 'Download', href: '#download' },
];

function go(href: string) {
  if (href.startsWith('#')) {
    if (window.location.hash === href) document.getElementById(href.slice(1))?.scrollIntoView({ block: 'start' });
    else window.location.hash = href;
  } else {
    window.location.href = href;
  }
}

/* ---------------------------------------------------------------- menus */

function MenuBar() {
  const { play } = useSound();
  const [openId, setOpenId] = useState<string | null>(null);
  const [leaving, setLeaving] = useState(false);
  const [confirm, setConfirm] = useState<string | null>(null);
  const openedBy = useRef<'hover' | 'click' | 'key'>('hover');
  const timers = useRef<{ intent?: number; grace?: number; out?: number }>({});
  const topRefs = useRef<(HTMLElement | null)[]>([]);
  const itemRefs = useRef<Record<string, (HTMLAnchorElement | null)[]>>({});
  const barRef = useRef<HTMLUListElement>(null);
  const baseId = useId();

  const clear = () => {
    window.clearTimeout(timers.current.intent);
    window.clearTimeout(timers.current.grace);
    window.clearTimeout(timers.current.out);
  };
  useEffect(() => clear, []);

  const focusItem = (id: string, index: number) => {
    const items = (itemRefs.current[id] ?? []).filter(Boolean) as HTMLAnchorElement[];
    if (items.length === 0) return;
    const i = ((index % items.length) + items.length) % items.length;
    items[i]?.focus();
  };

  const pendingFocus = useRef<{ id: string; index: number } | null>(null);
  const open = (id: string, by: 'hover' | 'click' | 'key', focus?: 'first' | 'last') => {
    clear();
    openedBy.current = by;
    setLeaving(false);
    if (focus) {
      const index = focus === 'first' ? 0 : -1;
      // Already showing: focus now. Otherwise once the panel has rendered.
      if (openId === id && !leaving) focusItem(id, index);
      else pendingFocus.current = { id, index };
    }
    setOpenId(id);
  };

  useEffect(() => {
    const p = pendingFocus.current;
    if (!openId || !p || p.id !== openId) return;
    pendingFocus.current = null;
    focusItem(p.id, p.index);
  }, [openId]);

  const close = ({ now = false, toTrigger = false }: { now?: boolean; toTrigger?: boolean } = {}) => {
    clear();
    if (!openId) return;
    if (toTrigger) {
      const index = TOP.findIndex((t) => t.kind === 'menu' && t.id === openId);
      topRefs.current[index]?.focus();
    }
    if (now || !motionAllowed()) {
      setOpenId(null);
      setLeaving(false);
      return;
    }
    setLeaving(true);
    timers.current.out = window.setTimeout(() => {
      setOpenId(null);
      setLeaving(false);
    }, 100);
  };

  // A press outside closes at once.
  useEffect(() => {
    if (!openId) return;
    const onDown = (e: PointerEvent) => {
      if (!barRef.current?.contains(e.target as Node)) close({ now: true });
    };
    document.addEventListener('pointerdown', onDown);
    return () => document.removeEventListener('pointerdown', onDown);
    // close reads current state through its closure, refreshed with openId
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [openId]);

  const moveTop = (from: number, delta: number | 'home' | 'end') => {
    const last = TOP.length - 1;
    const to = delta === 'home' ? 0 : delta === 'end' ? last : (from + delta + TOP.length) % TOP.length;
    topRefs.current[to]?.focus();
    const target = TOP[to];
    if (openId) {
      if (target?.kind === 'menu') open(target.id, 'key');
      else close({ now: true });
    }
  };

  const onTopKey = (e: KeyboardEvent<HTMLElement>, index: number) => {
    const item = TOP[index];
    if (!item) return;
    if (e.key === 'ArrowRight') {
      e.preventDefault();
      moveTop(index, 1);
    } else if (e.key === 'ArrowLeft') {
      e.preventDefault();
      moveTop(index, -1);
    } else if (e.key === 'Home') {
      e.preventDefault();
      moveTop(index, 'home');
    } else if (e.key === 'End') {
      e.preventDefault();
      moveTop(index, 'end');
    } else if (item.kind === 'menu') {
      if (e.key === 'Enter' || e.key === ' ' || e.key === 'ArrowDown') {
        e.preventDefault();
        open(item.id, 'key', 'first');
      } else if (e.key === 'ArrowUp') {
        e.preventDefault();
        open(item.id, 'key', 'last');
      } else if (e.key === 'Escape' && openId) {
        e.preventDefault();
        close({ now: true });
      }
    }
  };

  const onItemKey = (e: KeyboardEvent<HTMLAnchorElement>, id: string, k: number, topIndex: number) => {
    if (e.key === 'ArrowDown') {
      e.preventDefault();
      focusItem(id, k + 1);
    } else if (e.key === 'ArrowUp') {
      e.preventDefault();
      focusItem(id, k - 1);
    } else if (e.key === 'Home') {
      e.preventDefault();
      focusItem(id, 0);
    } else if (e.key === 'End') {
      e.preventDefault();
      focusItem(id, -1);
    } else if (e.key === 'Escape') {
      e.preventDefault();
      close({ now: true, toTrigger: true });
    } else if (e.key === 'ArrowRight' || e.key === 'ArrowLeft') {
      e.preventDefault();
      moveTop(topIndex, e.key === 'ArrowRight' ? 1 : -1);
    } else if (e.key === 'Tab') {
      close({ now: true });
    }
  };

  const choose = (e: MouseEvent<HTMLAnchorElement>, key: string, href: string) => {
    if (e.metaKey || e.ctrlKey || e.shiftKey || e.altKey || e.button !== 0) return;
    e.preventDefault();
    play('tick');
    if (!motionAllowed()) {
      close({ now: true });
      go(href);
      return;
    }
    setConfirm(key);
    window.setTimeout(() => {
      setConfirm(null);
      close({ now: true });
      go(href);
    }, 150);
  };

  return (
    <ul ref={barRef} className="ml-4 hidden items-center gap-5 lg:flex xl:gap-7">
      {TOP.map((t, index) => {
        const dim = openId !== null && !(t.kind === 'menu' && t.id === openId);
        if (t.kind === 'link') {
          return (
            <li key={t.label} className="flex">
              <a
                ref={(el) => {
                  topRefs.current[index] = el;
                }}
                href={t.href}
                rel={t.github ? 'noopener' : undefined}
                onClick={() => play('tick')}
                onKeyDown={(e) => onTopKey(e, index)}
                className={cn('label-px inline-flex items-center gap-2 whitespace-nowrap underline-offset-4 hover:underline', dim ? 'text-ink-muted' : 'text-ink')}
              >
                {t.github && <Icon name="github" />}
                {t.label}
                {t.srHint && <span className="sr-only">{t.srHint}</span>}
              </a>
            </li>
          );
        }
        const isOpen = openId === t.id;
        const panelId = `${baseId}-${t.id}`;
        const triggerId = `${baseId}-${t.id}-trigger`;
        return (
          <li
            key={t.id}
            className="relative flex"
            onPointerEnter={(e) => {
              if (e.pointerType !== 'mouse') return;
              window.clearTimeout(timers.current.grace);
              if (openId && openId !== t.id) open(t.id, 'hover');
              else if (!openId) timers.current.intent = window.setTimeout(() => open(t.id, 'hover'), 50);
              else if (leaving) open(t.id, 'hover');
            }}
            onPointerLeave={(e) => {
              if (e.pointerType !== 'mouse') return;
              window.clearTimeout(timers.current.intent);
              if (openId === t.id) timers.current.grace = window.setTimeout(() => close(), 150);
            }}
            onBlur={(e) => {
              if (isOpen && !e.currentTarget.contains(e.relatedTarget as Node | null)) close({ now: true });
            }}
          >
            <button
              ref={(el) => {
                topRefs.current[index] = el;
              }}
              id={triggerId}
              type="button"
              aria-haspopup="menu"
              aria-expanded={isOpen}
              aria-controls={panelId}
              onClick={() => {
                if (isOpen && openedBy.current !== 'hover') close({ now: true });
                else open(t.id, 'click');
              }}
              onKeyDown={(e) => onTopKey(e, index)}
              className={cn('site-menu-trigger label-px inline-flex items-center gap-1 whitespace-nowrap', dim ? 'text-ink-muted' : 'text-ink')}
            >
              {t.label}
              <Icon name="chevron-down" />
            </button>
            <div
              id={panelId}
              role="menu"
              aria-labelledby={triggerId}
              hidden={!isOpen}
              inert={!isOpen || undefined}
              className={cn('absolute left-0 top-full z-50 pt-2', isOpen && (leaving ? 'site-dither-out' : 'site-dither-in'))}
            >
              <div className="px-shadow">
                <div className="px-frame-lg grid min-w-60 gap-px p-1">
                  {t.items.map((item, k) => {
                    const key = `${t.id}-${k}`;
                    return (
                      <a
                        key={item.label}
                        ref={(el) => {
                          (itemRefs.current[t.id] ??= [])[k] = el;
                        }}
                        role="menuitem"
                        tabIndex={-1}
                        href={item.href}
                        rel={item.external ? 'noopener' : undefined}
                        onClick={(e) => choose(e, key, item.href)}
                        onKeyDown={(e) => onItemKey(e, t.id, k, index)}
                        className={cn('site-menuitem px-frame label-px flex items-center gap-2 px-2 py-2 text-ink', confirm === key && 'site-confirm')}
                      >
                        <PixelGlyph name="caret" className="site-menucaret shrink-0" />
                        {item.mode && <ModeIcon id={item.mode} />}
                        <span className="flex-1 whitespace-nowrap">{item.label}</span>
                        {item.external && (
                          <span className="site-nudge-ext text-ink-muted">
                            <Icon name="external" />
                          </span>
                        )}
                      </a>
                    );
                  })}
                </div>
              </div>
            </div>
          </li>
        );
      })}
    </ul>
  );
}

/* ----------------------------------------------------------- phone menu */

export function Nav() {
  const { play } = useSound();
  const [open, setOpen] = useState(false);
  const menuId = useId();
  const buttonRef = useRef<HTMLButtonElement>(null);
  const panelRef = useRef<HTMLDivElement>(null);
  const [animate, setAnimate] = useState(false);

  const closeMenu = (returnFocus = true) => {
    setOpen(false);
    if (returnFocus) buttonRef.current?.focus();
  };

  useEffect(() => {
    if (!open) return;
    const html = document.documentElement;
    const previous = html.style.overflow;
    html.style.overflow = 'hidden';
    const onKey = (e: globalThis.KeyboardEvent) => {
      if (e.key === 'Escape') {
        e.preventDefault();
        closeMenu();
      } else if (e.key === 'Tab') {
        // Keep focus on the Menu button and the panel's links.
        const items = [buttonRef.current, ...focusableIn(panelRef.current)].filter(Boolean) as HTMLElement[];
        const first = items[0];
        const last = items[items.length - 1];
        if (!first || !last) return;
        if (e.shiftKey && document.activeElement === first) {
          e.preventDefault();
          last.focus();
        } else if (!e.shiftKey && document.activeElement === last) {
          e.preventDefault();
          first.focus();
        }
      }
    };
    document.addEventListener('keydown', onKey);
    // The panel is rendered by now: move focus to its first link.
    focusableIn(panelRef.current)[0]?.focus();
    return () => {
      html.style.overflow = previous;
      document.removeEventListener('keydown', onKey);
    };
    // closeMenu only touches setters and refs
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [open]);

  // Close the compact menu when the layout grows wide enough for the menu bar.
  useEffect(() => {
    const mq = window.matchMedia('(min-width: 1024px)');
    const onChange = () => mq.matches && setOpen(false);
    mq.addEventListener('change', onChange);
    return () => mq.removeEventListener('change', onChange);
  }, []);

  return (
    <>
      {open && <div aria-hidden="true" className="site-veil z-30 lg:hidden" onClick={() => closeMenu()} />}
      <header className="sticky top-0 z-40 border-b border-ink bg-paper">
        <span className="skip-link px-btn-wrap px-btn-wrap--shadow">
          <a href="#main" className="px-frame px-btn px-btn--primary px-btn--sm">
            Skip to content
          </a>
        </span>
        <nav aria-label="Main" className="mx-auto flex h-16 max-w-6xl items-center gap-4 px-4 sm:px-6 min-[1160px]:max-w-none min-[1160px]:px-12">
          <a href="#top" onClick={() => play('tick')} className="shrink-0 text-ink no-underline" aria-label={`${brand.name}, back to top`}>
            <LogoBadge size="md" />
          </a>
          <MenuBar />
          <div className="ml-auto flex items-center gap-2 sm:gap-3">
            {/* On phones these two live in the menu, so the bar keeps room for the logo. */}
            <SoundToggle className="hidden sm:inline-flex" />
            <MotionToggle className="hidden sm:inline-flex" />
            <PxLink href="#download" onClick={() => play('tick')} size="sm" wrapClassName="hidden lg:inline-flex">
              <Icon name="download" />
              Get {brand.name}
            </PxLink>
            <span className="px-btn-wrap lg:hidden">
              <button
                ref={buttonRef}
                type="button"
                aria-expanded={open}
                aria-controls={menuId}
                onClick={() => {
                  if (open) {
                    closeMenu(false);
                    return;
                  }
                  play('open');
                  setAnimate(motionAllowed());
                  setOpen(true);
                }}
                className="px-frame px-btn px-btn--secondary px-btn--sm"
              >
                <Icon name={open ? 'close' : 'menu'} />
                Menu
              </button>
            </span>
          </div>
        </nav>
        <div ref={panelRef} id={menuId} hidden={!open} className="absolute inset-x-0 top-full px-2 pt-2 lg:hidden">
          <div className={cn('px-shadow', animate && 'site-wipe-down')}>
            <ul className="px-frame-lg grid px-3 py-2">
              {FLAT.map((l) => (
                <li key={l.href}>
                  <a
                    href={l.href}
                    rel={l.github ? 'noopener' : undefined}
                    onClick={() => {
                      play('tick');
                      closeMenu(false);
                    }}
                    className="label-px flex items-center gap-2 py-4 text-ink underline-offset-4 hover:underline"
                  >
                    {l.github && <Icon name="github" />}
                    {l.mode && <ModeIcon id={l.mode} />}
                    {l.label}
                    {l.srHint && <span className="sr-only">{l.srHint}</span>}
                  </a>
                </li>
              ))}
              <li className="flex items-center gap-3 border-t border-dotted border-rule py-4 sm:hidden">
                <SoundToggle />
                <MotionToggle />
                <span className="label-px text-ink-muted">Sound and motion</span>
              </li>
            </ul>
          </div>
        </div>
      </header>
    </>
  );
}
