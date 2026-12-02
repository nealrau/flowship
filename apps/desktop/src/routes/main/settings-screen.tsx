/*
 * Settings: one scrolling page with anchored sections. The sidebar lists the
 * sections while this page is open; it follows the scroll, and a click (or a
 * jump from the command menu) scrolls to a section and moves focus to its
 * heading.
 */
import { useCallback, useEffect, useRef } from 'react';
import { useMain } from './context';
import { Screen, ScreenHeader } from './kit';
import { SETTINGS_SECTIONS, sectionDomId, type SettingsSection } from './routes';
import {
  AboutSection,
  AgentSection,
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

export interface SettingsScreenProps {
  /** The section in the address, for deep links and reloads. */
  section?: SettingsSection;
  /** Reports the section in view, for the sidebar. */
  onSpy?: (section: SettingsSection) => void;
}

const FIRST = SETTINGS_SECTIONS[0]?.id ?? 'keyboard';

export function SettingsScreen({ section, onSpy }: SettingsScreenProps) {
  const { takeRequest, requestToken } = useMain();
  const jumped = useRef<SettingsSection | null>(null);
  const firstRun = useRef(true);

  const jump = useCallback(
    (target: SettingsSection, focus: boolean) => {
      const el = document.getElementById(sectionDomId(target));
      if (!el) return;
      jumped.current = target;
      el.scrollIntoView({ block: 'start' });
      onSpy?.(target);
      if (focus) document.getElementById(`${sectionDomId(target)}-title`)?.focus({ preventScroll: true });
    },
    [onSpy],
  );

  // A jump from the sidebar or the command menu, or a section in the address on first load.
  useEffect(() => {
    const request = takeRequest('settings');
    if (request?.section) jump(request.section, Boolean(request.focus));
    else if (firstRun.current && section) jump(section, false);
    else if (request) {
      document.getElementById('main-content')?.scrollTo({ top: 0 });
      onSpy?.(FIRST);
    }
    firstRun.current = false;
    // `section` is read only on the first run; later changes arrive as requests.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [requestToken, takeRequest, jump]);

  // Follow the scroll. After a jump, the chosen section stays current until you scroll yourself,
  // even when the page cannot scroll far enough to bring it to the top.
  useEffect(() => {
    const root = document.getElementById('main-content');
    if (!root || !onSpy) return;
    const measure = () => {
      if (jumped.current) {
        onSpy(jumped.current);
        return;
      }
      const line = root.getBoundingClientRect().top + 120;
      let active: SettingsSection = FIRST;
      for (const s of SETTINGS_SECTIONS) {
        const el = document.getElementById(sectionDomId(s.id));
        if (el && el.getBoundingClientRect().top <= line) active = s.id;
      }
      if (root.scrollTop > 0 && root.scrollTop + root.clientHeight >= root.scrollHeight - 2) active = SETTINGS_SECTIONS[SETTINGS_SECTIONS.length - 1]?.id ?? active;
      onSpy(active);
    };
    const release = () => {
      jumped.current = null;
    };
    root.addEventListener('scroll', measure, { passive: true });
    root.addEventListener('wheel', release, { passive: true });
    root.addEventListener('touchmove', release, { passive: true });
    root.addEventListener('keydown', release);
    root.addEventListener('pointerdown', release);
    measure();
    return () => {
      root.removeEventListener('scroll', measure);
      root.removeEventListener('wheel', release);
      root.removeEventListener('touchmove', release);
      root.removeEventListener('keydown', release);
      root.removeEventListener('pointerdown', release);
    };
  }, [onSpy]);

  return (
    <Screen>
      <ScreenHeader title="Settings">
        <p>Changes are saved as you make them.</p>
      </ScreenHeader>
      <div className="flex flex-col gap-14">
        <KeyboardSection />
        <SoundSection />
        <BubbleSection />
        <CleanupSection />
        <LanguageSection />
        <SpeechSection />
        <PolishSection />
        <HistorySection />
        <AppearanceSection />
        <UpdatesSection />
        <PrivacySection />
        <AgentSection />
        <OtherAgentsSection />
        <AboutSection />
      </div>
    </Screen>
  );
}
