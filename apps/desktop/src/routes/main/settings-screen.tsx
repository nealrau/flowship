/*
 * Settings: each section is its own page, picked from the sidebar while
 * Settings is open (no long scrolling page). Sections too big for the window
 * have pages of their own, switched with tabs at the top (routes.ts,
 * SECTION_PAGES). Every page has a route, so links, Back and Forward, and the
 * command menu land on it.
 */
import { useEffect } from 'react';
import { useMain } from './context';
import { Screen } from './kit';
import type { SettingsSection } from './routes';
import {
  AboutSection,
  AppearanceSection,
  BubbleSection,
  CleanupSection,
  HistorySection,
  KeyboardSection,
  LanguageSection,
  PolishSection,
  PrivacySection,
  SoundSection,
  SpeechSection,
  UpdatesSection,
} from './settings-sections';
import { OtherAgentsSection } from './agent/other-agents';
import { AgentSection } from './agent/agent-settings';
import { PerformanceSection } from './performance-settings';
import { AccountSection } from './account/account-section';

export interface SettingsScreenProps {
  /** The section in the address. */
  section: SettingsSection;
  /** The section's page, for sections that have pages. */
  page?: string;
}

export function SettingsScreen({ section, page }: SettingsScreenProps) {
  const { takeRequest, requestToken } = useMain();
  // Navigation requests carry no extra work here any more; take them so they do not linger.
  useEffect(() => {
    takeRequest('settings');
  }, [requestToken, takeRequest]);

  let body;
  switch (section) {
    case 'keyboard':
      body = <KeyboardSection />;
      break;
    case 'sound':
      body = <SoundSection />;
      break;
    case 'bubble':
      body = <BubbleSection />;
      break;
    case 'cleanup':
      body = <CleanupSection />;
      break;
    case 'language':
      body = <LanguageSection />;
      break;
    case 'speech':
      body = <SpeechSection />;
      break;
    case 'polish':
      body = <PolishSection />;
      break;
    case 'performance':
      body = <PerformanceSection />;
      break;
    case 'history':
      body = <HistorySection />;
      break;
    case 'appearance':
      body = <AppearanceSection />;
      break;
    case 'updates':
      body = <UpdatesSection />;
      break;
    case 'privacy':
      body = <PrivacySection />;
      break;
    case 'agent':
      body = <AgentSection page={page} />;
      break;
    case 'other-agents':
      body = <OtherAgentsSection page={page} />;
      break;
    case 'account':
      body = <AccountSection />;
      break;
    case 'about':
      body = <AboutSection />;
      break;
  }
  return <Screen>{body}</Screen>;
}
