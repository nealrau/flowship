/*
 * Site navigation: a sticky paper bar with a hard ink rule, the section links,
 * the sound switch, and the download button. Below 768 px the links fold into
 * a disclosure menu.
 */
import { useEffect, useId, useRef, useState } from 'react';
import { brand, links } from '@site/brand';
import { useSound } from '@site/lib/sound';
import { SoundToggle } from '@site/components/sound-toggle';
import { PxLink } from '@site/components/px';
import { Icon } from '@site/components/icon';
import { cn } from '@ui/lib/utils';
import { LogoLockup } from '@art/ShipLogo.tsx';

interface NavLink {
  href: string;
  label: string;
  /** Extra words for screen readers, when the link leaves the page. */
  srHint?: string;
  github?: boolean;
}

export const NAV_LINKS: NavLink[] = [
  { href: '#modes', label: 'Modes' },
  { href: '#local', label: 'Local' },
  { href: '#specs', label: 'Specs' },
  { href: links.source, label: 'Open source', srHint: ', on GitHub', github: true },
  { href: '#download', label: 'Download' },
];

function NavItem({ link, onClick, className }: { link: NavLink; onClick: () => void; className?: string }) {
  return (
    <a
      href={link.href}
      onClick={onClick}
      rel={link.github ? 'noopener' : undefined}
      className={cn('label-px inline-flex items-center gap-2 text-ink underline-offset-4 hover:underline', className)}
    >
      {link.github && <Icon name="github" />}
      {link.label}
      {link.srHint && <span className="sr-only">{link.srHint}</span>}
    </a>
  );
}

export function Nav() {
  const { play } = useSound();
  const [open, setOpen] = useState(false);
  const menuId = useId();
  const buttonRef = useRef<HTMLButtonElement>(null);
  const panelRef = useRef<HTMLDivElement>(null);

  useEffect(() => {
    if (!open) return;
    const onKey = (e: KeyboardEvent) => {
      if (e.key === 'Escape') {
        setOpen(false);
        buttonRef.current?.focus();
      }
    };
    const onPointer = (e: PointerEvent) => {
      const t = e.target as Node;
      if (!panelRef.current?.contains(t) && !buttonRef.current?.contains(t)) setOpen(false);
    };
    document.addEventListener('keydown', onKey);
    document.addEventListener('pointerdown', onPointer);
    return () => {
      document.removeEventListener('keydown', onKey);
      document.removeEventListener('pointerdown', onPointer);
    };
  }, [open]);

  // Close the menu when the layout grows past the phone breakpoint.
  useEffect(() => {
    const mq = window.matchMedia('(min-width: 768px)');
    const close = () => mq.matches && setOpen(false);
    mq.addEventListener('change', close);
    return () => mq.removeEventListener('change', close);
  }, []);

  const go = () => {
    play('tick');
    setOpen(false);
  };

  return (
    <header className="sticky top-0 z-40 border-b border-ink bg-paper">
      <span className="skip-link px-btn-wrap px-btn-wrap--shadow">
        <a href="#main" className="px-frame px-btn px-btn--primary px-btn--sm">
          Skip to content
        </a>
      </span>
      <nav aria-label="Main" className="mx-auto flex h-16 max-w-6xl items-center gap-4 px-4 sm:px-6 min-[1160px]:max-w-none min-[1160px]:px-12">
        <a href="#top" onClick={go} className="shrink-0 text-ink no-underline" aria-label={`${brand.name}, back to top`}>
          <LogoLockup size={32} />
        </a>
        <ul className="ml-4 hidden items-center gap-5 md:flex lg:gap-7">
          {NAV_LINKS.map((l) => (
            <li key={l.href} className="flex">
              <NavItem link={l} onClick={go} />
            </li>
          ))}
        </ul>
        <div className="ml-auto flex items-center gap-3">
          <SoundToggle />
          <PxLink href="#download" onClick={go} size="sm" wrapClassName="hidden md:inline-flex">
            <Icon name="download" />
            Get {brand.name}
          </PxLink>
          <span className="px-btn-wrap md:hidden">
            <button
              ref={buttonRef}
              type="button"
              aria-expanded={open}
              aria-controls={menuId}
              onClick={() => {
                play('tick');
                setOpen((v) => !v);
              }}
              className="px-frame px-btn px-btn--secondary px-btn--sm"
            >
              <Icon name={open ? 'close' : 'menu'} />
              Menu
            </button>
          </span>
        </div>
      </nav>
      <div ref={panelRef} id={menuId} hidden={!open} className={cn('border-t border-ink bg-paper md:hidden')}>
        <ul className="mx-auto grid max-w-6xl px-4 py-2">
          {NAV_LINKS.map((l) => (
            <li key={l.href}>
              <NavItem link={l} onClick={go} className="flex py-4" />
            </li>
          ))}
        </ul>
      </div>
    </header>
  );
}
