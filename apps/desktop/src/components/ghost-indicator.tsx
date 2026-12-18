/*
 * Ghost mode's one sign on screen (idea 3): a small indicator right under the
 * notch (or the camera), at the top centre of a display without one. It says
 * that Flow is using the computer and which app, with the ghost mark and the
 * app's pixel icon, and offers Stop. When Flow waits to use the app the user
 * is in, it says so and offers "Use it now". No ring, no banner, no cursor.
 *
 * It lives on the overlay page (agent-overlay.tsx), a window that never takes
 * focus: only the indicator's box takes clicks (the page reports it). On a Mac
 * the notch surface (components/notch) shows the same words and buttons
 * instead, and the overlay does not draw this.
 */
import { forwardRef } from 'react';
import type { AgentExecution, ScreenNotch } from '@/bridge/types';
import { KillSwitchButton } from './kill-switch';
import { Button } from '@ui/components/button';
import { FrameLayer } from '@ui/components/pixel';
import { appIconFor } from '@ui/icons/apps';
import { PixelIcon } from '@ui/icons/PixelIcon';
import { FLOW } from '@/routes/main/agent/flow';

/** The indicator's gap below the notch, and from the top on a display without one, in points. */
export const INDICATOR_GAP = 4;
export const INDICATOR_TOP_PLAIN = 6;
/** Widest the indicator grows; a long app name gives way first. */
export const INDICATOR_MAX_WIDTH = 340;

/** What the overlay draws in each mode. Ghost shows the indicator and nothing else. */
export interface OverlayParts {
  ring: boolean;
  banner: boolean;
  cursor: boolean;
  outline: boolean;
  caption: boolean;
  indicator: boolean;
}

/**
 * `surface` 'notch': the notch surface (components/notch, a Mac) shows the
 * banner's words and buttons and this indicator, so the overlay draws neither
 * and nothing of it sits at the top of the screen beside the notch.
 */
export function overlayParts(mode: AgentExecution, surface: 'notch' | null = null): OverlayParts {
  const parts = mode === 'ghost' ? { ring: false, banner: false, cursor: false, outline: false, caption: false, indicator: true } : { ring: true, banner: true, cursor: true, outline: true, caption: true, indicator: false };
  return surface === 'notch' ? { ...parts, banner: false, indicator: false } : parts;
}

/** Where the indicator's top edge sits: right under the notch, else near the top. */
export function indicatorTop(notch: ScreenNotch | null): number {
  return notch && notch.height > 0 ? Math.round(notch.height) + INDICATOR_GAP : INDICATOR_TOP_PLAIN;
}

/** Where the indicator sits: its top edge, and the line it is centred on (the notch's middle, else the screen's). */
export function indicatorPlace(screenWidth: number, notch: ScreenNotch | null): { top: number; left: number; transform: string } {
  const centre = notch && notch.width > 0 ? notch.x + notch.width / 2 : screenWidth / 2;
  return { top: indicatorTop(notch), left: Math.round(centre), transform: 'translateX(-50%)' };
}

/** The words the indicator says. */
export function indicatorText(state: { app?: string; client?: string | null; waitingFor?: string | null }): string {
  if (state.waitingFor) return `${FLOW} waits for you to leave ${state.waitingFor}`;
  const who = state.client ? `${state.client} is using ${FLOW}` : `${FLOW} is working`;
  return state.app ? `${who} in ${state.app}` : `${who} in the background`;
}

/** How long the Ghost and Rogue warning stays on the indicator when a run starts. */
export const WARNING_MS = 12_000;

export interface GhostIndicatorProps {
  /** The app Flow is using, and its bundle id (or Windows executable) for its icon. */
  app?: string;
  appId?: string;
  /** Another agent driving Flow. */
  client?: string | null;
  /** Flow waits for the user to leave this app (Ghost never types into the app you are using). */
  waitingFor?: string | null;
  waitingForId?: string | null;
  /** The Ghost and Rogue warning, shown under the indicator as a run starts. */
  warning?: string | null;
  onStop: () => void;
  onUseNow?: () => void;
  style?: React.CSSProperties;
}

export const GhostIndicator = forwardRef<HTMLDivElement, GhostIndicatorProps>(function GhostIndicator({ app, appId, client, waitingFor, waitingForId, warning, onStop, onUseNow, style }, ref) {
  const shownApp = waitingFor ?? app;
  const shownId = (waitingFor ? waitingForId : appId) ?? '';
  const text = indicatorText({ app, client, waitingFor });
  return (
    <div ref={ref} className="pointer-events-auto fixed flex w-max max-w-[340px] flex-col items-center gap-1" style={style}>
      <div className="relative isolate flex h-7 max-w-full items-center gap-1.5 py-0.5 pr-0.5 pl-2 text-ink" data-ghost-indicator={waitingFor ? 'waiting' : 'working'} role="status" aria-label={text}>
        <FrameLayer shadow className="[--frame-fill:var(--paper)]" />
        <PixelIcon name="mode-ghost" className="shrink-0" />
        {shownApp && <PixelIcon name={appIconFor(shownId, shownApp)} className="shrink-0" />}
        <span className="min-w-0 truncate text-[12px] leading-4">{waitingFor ? `Waiting for ${waitingFor}` : (shownApp ?? 'Working')}</span>
        {waitingFor && onUseNow && (
          <Button size="sm" variant="secondary" className="shrink-0" aria-label={`Let ${FLOW} use ${waitingFor} now`} onClick={onUseNow}>
            Use it now
          </Button>
        )}
        <Button size="icon-sm" variant="ghost" className="shrink-0" aria-label={client ? `Stop ${client}` : `Stop ${FLOW}`} title="Stop" onClick={onStop} icon={<PixelIcon name="stop" />} />
        <KillSwitchButton tone="icon" />
      </div>
      {warning && (
        <p role="alert" className="relative isolate flex items-start gap-1.5 px-2 py-1 text-[12px] leading-4 text-ink" data-ghost-rogue>
          <FrameLayer shadow className="[--frame-fill:var(--paper)]" />
          <PixelIcon name="warning" className="mt-px shrink-0" />
          <span>{warning}</span>
        </p>
      )}
    </div>
  );
});
