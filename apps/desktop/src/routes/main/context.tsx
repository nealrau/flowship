/*
 * What every screen in the main window shares: one copy of the settings (so a
 * change on one screen shows on every other), system info, navigation, and
 * notices. MainWindow provides it.
 */
import { createContext, useContext } from 'react';
import type { Settings, SystemInfo } from '@/bridge/types';
import type { ToastKind } from '@ui/components/toast';
import type { SettingsSection, View } from './routes';

export interface GoOptions {
  /** Settings: the section to show. */
  section?: SettingsSection;
  /** A page of the view, or of the Settings section (routes.ts VIEW_PAGES, SECTION_PAGES). */
  page?: string;
  /** Move keyboard focus to the destination's heading, as after a jump from the command menu. */
  focus?: boolean;
  /** History: show this entry. */
  entryId?: string;
  /** A one-shot action for the destination screen. */
  action?: 'dictate' | 'add-word' | 'add-snippet';
}

export interface NavRequest extends GoOptions {
  token: number;
  view: View;
}

export interface Notice {
  /** Reusing an id replaces that notice instead of stacking a second one. */
  id?: string;
  kind?: ToastKind;
  title: string;
  message?: string;
  action?: { label: string; onAction: () => void };
}

export interface MainContextValue {
  settings: Settings | null;
  updateSettings: (patch: Partial<Settings>) => Promise<void>;
  system: SystemInfo | null;
  go: (view: View, options?: GoOptions) => void;
  /** Changes with every navigation request, so a mounted screen can react to a new one. */
  requestToken: number;
  /** The pending request for `view`, once. Later calls return null. */
  takeRequest: (view: View) => NavRequest | null;
  notify: (notice: Notice) => string;
  dismissNotice: (id: string) => void;
  /** Opens the "ready to update" dialog. Pass the control that was pressed so the dialog opens from it. */
  openUpdate: (origin?: Element | null) => void;
}

export const MainContext = createContext<MainContextValue | null>(null);

export function useMain(): MainContextValue {
  const value = useContext(MainContext);
  if (!value) throw new Error('useMain must be used inside MainWindow');
  return value;
}

/** Fired when a screen outside the Dictionary changes it (a toast's Undo, for example). */
export const DICTIONARY_CHANGED = 'flowship:dictionary-changed';
