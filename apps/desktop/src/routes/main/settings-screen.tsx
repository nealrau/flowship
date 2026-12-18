/*
 * Settings: seven sections, picked from the sidebar while Settings is open
 * (no long scrolling page). Each section's pages are tabs at the top of the
 * content (routes.ts, SECTION_PAGES); a section with one page has no tabs.
 * Every page has a route, so links, Back and Forward, and the command menu
 * land on it, and the addresses of the sections before still do
 * (LEGACY_SETTINGS).
 */
import { useEffect, type ReactNode } from 'react';
import { useMain } from './context';
import { Screen } from './kit';
import { PagePanel, PageTabs, SettingsPage } from './pages';
import { SETTINGS_SECTIONS, sectionTabs, settingsPage, settingsTab, type SettingsSection } from './routes';
import { RunsWhere } from './runs-where';
import {
  AboutSection,
  AppearanceSection,
  BubbleSection,
  CleanupSection,
  HistorySection,
  KeyboardSection,
  PolishSection,
  PrivacySection,
  SoundSection,
  SpeechSection,
  UpdatesSection,
} from './settings-sections';
import { AbilitiesPage } from './agent/abilities';
import { BehaviorPage, FlowMarker, FoldersPage, ModelsPage, NotchPage, PermissionsPage, RulesPage } from './agent/agent-settings';
import { EmergencyPage } from './agent/emergency-settings';
import { OtherAgentsMarker, OtherAgentsSection } from './agent/other-agents';
import { VoiceSettings } from './agent/voice-settings';
import { WakeSettings } from './agent/wake-settings';
import { PerformanceSection } from './performance-settings';
import { AccountMarker, AccountSection } from './account/account-section';
import { MacAccessPage } from './mac-access';
import { KnowsSettingsPage } from './context-data-map';

export interface SettingsScreenProps {
  /** The section in the address. */
  section: SettingsSection;
  /** The section's page, for sections that have pages. */
  page?: string;
}

/** A page's settings, under the section's heading and tabs. */
function pageBody(section: SettingsSection, page: string): ReactNode {
  switch (`${section}/${page}`) {
    case 'general/account':
      return <AccountSection />;
    case 'general/keyboard':
      return <KeyboardSection />;
    case 'general/sound':
      return <SoundSection />;
    case 'general/appearance':
      return <AppearanceSection />;
    case 'general/updates':
      return <UpdatesSection />;
    case 'dictation/speech':
      return <SpeechSection />;
    case 'dictation/cleanup':
      return <CleanupSection />;
    case 'dictation/polish':
      return <PolishSection />;
    case 'dictation/bubble':
      return <BubbleSection />;
    case 'flow/behavior':
      return <BehaviorPage />;
    case 'flow/abilities':
      return <AbilitiesPage />;
    case 'flow/notch':
      return <NotchPage />;
    case 'flow/voice':
      return <VoiceSettings />;
    case 'flow/wake':
      return <WakeSettings />;
    case 'flow/emergency':
      return <EmergencyPage />;
    case 'flow/models':
      return <ModelsPage />;
    case 'access/permissions':
      return <PermissionsPage />;
    case 'access/mac':
      return <MacAccessPage />;
    case 'access/rules':
      return <RulesPage />;
    case 'access/folders':
      return <FoldersPage />;
    case 'access/other-agents':
    case 'access/apps':
    case 'access/connect':
      return <OtherAgentsSection page={page} />;
    case 'privacy/privacy':
      return <PrivacySection />;
    case 'privacy/history':
      return <HistorySection />;
    case 'privacy/knows':
      return <KnowsSettingsPage />;
    case 'performance/performance':
      return <PerformanceSection />;
    case 'about/about':
      return <AboutSection />;
    default:
      return null;
  }
}

/** Pages that run on this Mac only, marked after the section's heading. */
const LOCAL_PAGES = new Set(['dictation/speech', 'dictation/cleanup', 'dictation/polish', 'privacy/history', 'privacy/knows', 'performance/performance']);

/** Where the shown page runs, after the section's heading. */
function pageMarker(section: SettingsSection, page: string, tab: string): ReactNode {
  if (section === 'flow') return <FlowMarker page={page} />;
  if (section === 'general' && page === 'account') return <AccountMarker />;
  if (section === 'access' && tab === 'other-agents') return <OtherAgentsMarker />;
  if (LOCAL_PAGES.has(`${section}/${page}`)) return <RunsWhere where="local" />;
  return undefined;
}

export function SettingsScreen({ section, page }: SettingsScreenProps) {
  const { takeRequest, requestToken } = useMain();
  // Navigation requests carry no extra work here any more; take them so they do not linger.
  useEffect(() => {
    takeRequest('settings');
  }, [requestToken, takeRequest]);

  const info = SETTINGS_SECTIONS.find((s) => s.id === section) ?? SETTINGS_SECTIONS[0]!;
  const current = settingsPage(info.id, page);
  const tab = settingsTab(info.id, current);
  const tabs = sectionTabs(info.id);
  const idBase = `settings-${info.id}`;
  return (
    <Screen>
      <SettingsPage
        section={info.id}
        title={info.label}
        marker={pageMarker(info.id, current, tab)}
        tabs={tabs.length > 1 ? <PageTabs view="settings" section={info.id} pages={tabs} current={tab} label={`${info.label} pages`} idBase={idBase} size="sm" /> : undefined}
      >
        {tabs.length > 1 ? (
          <PagePanel idBase={idBase} page={tab}>
            {pageBody(info.id, current)}
          </PagePanel>
        ) : (
          pageBody(info.id, current)
        )}
      </SettingsPage>
    </Screen>
  );
}
