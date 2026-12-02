/*
 * Risk levels in words. Anything that installs, deletes, sends, spends, or
 * changes settings always waits for the user's OK, whatever the plan says.
 */
import type { PlanStep, RiskLevel } from '@/bridge/types';
import type { IconName } from '@ui/icons/PixelIcon';

export const RISK_WORD: Record<RiskLevel, string> = {
  read: 'Read',
  change: 'Change',
  install: 'Install',
  delete: 'Delete',
  send: 'Send',
  spend: 'Spend',
  settings: 'Settings',
};

export const RISK_ICON: Record<RiskLevel, IconName> = {
  read: 'eye',
  change: 'edit',
  install: 'package',
  delete: 'trash',
  send: 'send',
  spend: 'shopping-bag',
  settings: 'settings',
};

/** What each level means, for the step's tooltip and screen readers. */
export const RISK_MEANING: Record<RiskLevel, string> = {
  read: 'Only looks. Changes nothing.',
  change: 'Changes something on your Mac.',
  install: 'Installs software.',
  delete: 'Deletes something.',
  send: 'Sends something to someone.',
  spend: 'Spends money.',
  settings: 'Changes a setting.',
};

const ALWAYS_ASKS = new Set<RiskLevel>(['install', 'delete', 'send', 'spend', 'settings']);

/**
 * Whether the step stops for the user's OK. A step judged by a permission mode
 * (D69) carries its verdict, and that decides (Rogue runs risky steps on
 * purpose). A step without one falls back to the old rule: anything that
 * installs, deletes, sends, spends, or changes settings asks.
 */
export function needsOk(step: Pick<PlanStep, 'risk' | 'needsApproval' | 'verdict'>): boolean {
  if (step.verdict) return step.verdict === 'pause';
  return step.needsApproval || ALWAYS_ASKS.has(step.risk);
}
