/*
 * What every onboarding step can read: the platform, live system state from
 * the bridge, the practice microphone, and the memory that keeps each step's
 * results while the person moves back and forth.
 */
import { createContext, useContext, type RefObject } from 'react';
import type {
  AgentPlan, HistoryEntry, ModelInfo, PermissionStatus, ProviderKeyStatus, Settings, StructuredTask, SystemInfo,
} from '@/bridge/types';
import type { ApprovalDecision } from '@ui/components/approval-card';
import type { FlowMode } from '@ui/components/pixel';
import type { Practice } from './use-practice';
import type { InterviewQuestion, LearnedItem } from '@/bridge/areas/privacy';
import type { Platform, StepId } from './steps';

export interface Memory {
  /** Getting to know you: where the conversation is, the answer being written, and what Flow learned. */
  chat: {
    phase: 'intro' | 'ask' | 'react' | 'summary';
    /** The question being asked, from the interview engine. */
    question: InterviewQuestion | null;
    /** The question after the reaction, or null when the interview is complete. */
    pending: InterviewQuestion | null;
    answer: string;
    /** The last spoken answer, for pace and fillers. */
    heard: HistoryEntry | null;
    reaction: string;
    learned: LearnedItem[];
  };
  practice: {
    entry: HistoryEntry | null;
    /** The practice field's text. */
    text: string;
    lessons: { talk: boolean; handsFree: boolean; cancel: boolean };
  };
  modes: { tab: FlowMode };
  scribe: { entry: HistoryEntry | null; text: string };
  agent: {
    request: string;
    plan: AgentPlan | null;
    planning: boolean;
    running: boolean;
    deciding: boolean;
    decision: ApprovalDecision | null;
    error: string | null;
  };
  code: { saved: ProviderKeyStatus | null; spoken: string; task: StructuredTask | null; shaping: boolean };
}

export const AGENT_REQUEST = 'Use my settings and install an extension that is the best ad blocker';

/** Rambling on purpose; straight apostrophes because the task shaper matches "don't". */
export const SPOKEN_TASK =
  "So um I want you to add a retry to the fetch profile helper. It keeps failing on bad Wi-Fi. Use exponential backoff. Don't change the public API. It's done when the existing tests pass.";

export function initialMemory(): Memory {
  return {
    chat: { phase: 'intro', question: null, pending: null, answer: '', heard: null, reaction: '', learned: [] },
    practice: { entry: null, text: '', lessons: { talk: false, handsFree: false, cancel: false } },
    modes: { tab: 'scribe' },
    scribe: { entry: null, text: '' },
    agent: { request: AGENT_REQUEST, plan: null, planning: false, running: false, deciding: false, decision: null, error: null },
    code: { saved: null, spoken: SPOKEN_TASK, task: null, shaping: false },
  };
}

export type Remember = <K extends keyof Memory>(key: K, patch: Partial<Memory[K]> | ((previous: Memory[K]) => Memory[K])) => void;

export interface OnboardingEnv {
  /** True inside the Tauri app; false in the browser preview, where everything is simulated. */
  native: boolean;
  platform: Platform;
  info: SystemInfo | null;
  permissions: PermissionStatus | null;
  settings: Settings | null;
  updateSettings: (patch: Partial<Settings>) => Promise<void>;
  /** Reads the settings again after the interview changed them in the app. */
  reloadSettings: () => Promise<void>;
  models: ModelInfo[];
  reduced: boolean;
  practice: Practice;
  memory: Memory;
  remember: Remember;
  /** Polite screen reader announcement. */
  announce: (message: string) => void;
  goTo: (step: StepId) => void;
  /** The current step's heading, focused when the step changes. */
  headingRef: RefObject<HTMLHeadingElement | null>;
  /** FlowShip stopped in the middle of setup and is back on the step it was on (a restart for a permission, most often). */
  cameBack: boolean;
}

export const OnboardingContext = createContext<OnboardingEnv | null>(null);

export function useOnboarding(): OnboardingEnv {
  const env = useContext(OnboardingContext);
  if (!env) throw new Error('useOnboarding must be used inside <Onboarding>');
  return env;
}
