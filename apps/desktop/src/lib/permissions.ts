/**
 * Agent permission modes, mirrored from crates/flowship-core/src/permissions.rs so the browser
 * preview and the Custom rules editor behave like the app. The Rust copy is the one that guards
 * real actions; keep the two in step (the core tests describe the expected verdicts).
 */
import type { AgentCustomRules, AgentPermission, PlanStep, RiskLevel } from '@/bridge/types';

export interface Decision {
  verdict: 'run' | 'pause' | 'block';
  reason: string;
}

type StepLike = Pick<PlanStep, 'tool' | 'risk' | 'args'>;

export const RISKS: RiskLevel[] = ['read', 'change', 'install', 'delete', 'send', 'spend', 'settings'];

export const RISK_LABEL: Record<RiskLevel, string> = {
  read: 'Look things up',
  change: 'Change files and apps',
  install: 'Install software',
  delete: 'Delete',
  send: 'Send messages',
  spend: 'Spend money',
  settings: 'Change settings',
};

const RISK_WORD: Record<RiskLevel, string> = {
  read: 'look-up',
  change: 'change',
  install: 'install',
  delete: 'delete',
  send: 'send',
  spend: 'spend',
  settings: 'settings',
};

export const DEFAULT_CUSTOM_RULES: AgentCustomRules = {
  byRisk: { read: 'allow', change: 'ask', install: 'ask', delete: 'ask', send: 'ask', spend: 'ask', settings: 'ask' },
  trustedFolders: [],
  trustedSites: [],
  alwaysAskTools: [],
};

const ACTING_TOOLS = ['script.applescript', 'shell.run', 'shortcuts.run'];

const RISKY_SCRIPT_WORDS: [string, string][] = [
  ['delete', 'deletes something'],
  ['remove', 'removes something'],
  ['empty trash', 'empties the Trash'],
  ['move to trash', 'moves things to the Trash'],
  ['shut down', 'shuts the Mac down'],
  ['restart', 'restarts the Mac'],
  ['log out', 'logs you out'],
  ['quit', 'quits an app'],
  ['send', 'sends something'],
  ['mail', 'uses Mail'],
  ['message', 'uses Messages'],
  ['purchase', 'buys something'],
  ['buy', 'buys something'],
  ['do shell script', 'runs shell commands'],
  ['keystroke', 'types keys for you'],
  ['key code', 'types keys for you'],
  ['click', 'clicks for you'],
  ['system settings', 'changes System Settings'],
  ['system preferences', 'changes System Settings'],
  ['set volume', 'changes the volume'],
];

const SAFE_SCRIPT_LINES = ['tell application', 'end tell', 'activate', 'open location', 'display notification', 'reopen'];

const arg = (step: StepLike, key: string) => step.args?.[key] ?? '';

export function hostOf(url: string): string | null {
  const m = /^https?:\/\/([^/?#:]+)/i.exec(url.trim());
  const host = m?.[1];
  return host ? host.toLowerCase().replace(/^www\./, '') : null;
}

function siteTrusted(url: string, sites: string[]) {
  const h = hostOf(url);
  if (!h) return false;
  return sites.some((s) => {
    const site = s.trim().toLowerCase().replace(/^www\./, '');
    return site !== '' && (h === site || h.endsWith(`.${site}`));
  });
}

function inFolder(path: string, folders: string[]) {
  const p = path.trim();
  return folders.some((f) => {
    const folder = f.trim().replace(/\/+$/, '');
    return folder !== '' && (p === folder || p.startsWith(`${folder}/`));
  });
}

function hardLimit(step: StepLike): string | null {
  if (!ACTING_TOOLS.includes(step.tool)) return null;
  const text = Object.values(step.args ?? {}).join(' ').toLowerCase();
  if (/password|passcode|keychain/.test(text)) return 'Flow never types, reads, or changes passwords.';
  if (text.includes('administrator privileges') || /(^|\s)sudo(\s|$)/.test(text)) return 'Flow never asks for administrator rights.';
  return null;
}

/** Auto mode: run what is clearly safe, pause the rest. When unsure, pause. */
export function classifyAuto(step: StepLike): Decision {
  switch (step.risk) {
    case 'read':
      if ((step.tool === 'open.url' || step.tool === 'browser.open_tab') && arg(step, 'url') && !hostOf(arg(step, 'url'))) {
        return { verdict: 'pause', reason: 'That address is not a normal web page, so Flow checks with you first.' };
      }
      return { verdict: 'run', reason: 'Only looks something up or opens something you can close. Nothing on your Mac changes.' };
    case 'change': {
      if (step.tool === 'files.move' || step.tool === 'files.make_folder') {
        return { verdict: 'run', reason: 'A small change inside a folder you approved, and Undo can reverse it.' };
      }
      if (step.tool === 'script.applescript') {
        const src = arg(step, 'source').toLowerCase();
        const risky = RISKY_SCRIPT_WORDS.find(([w]) => src.includes(w));
        if (risky) return { verdict: 'pause', reason: `This script ${risky[1]}, so Flow checks with you first.` };
        const lines = src.split('\n').map((l) => l.trim()).filter(Boolean);
        if (lines.length > 0 && lines.every((l) => SAFE_SCRIPT_LINES.some((s) => l.startsWith(s)))) {
          return { verdict: 'run', reason: 'The script only opens or brings an app forward.' };
        }
        return { verdict: 'pause', reason: 'Flow cannot tell everything this script does, so it checks with you first.' };
      }
      // Obvious mode's recipes (docs/obvious-mode.md), as in flowship_core::permissions.
      if (step.tool === 'music.play' || step.tool === 'music.control') {
        return { verdict: 'run', reason: 'Only plays, pauses or skips music. Pause or skip again to undo it.' };
      }
      if (step.tool === 'volume.set') {
        return { verdict: 'run', reason: 'Only changes how loud the sound is. Set it back at any time.' };
      }
      if (step.tool === 'text.write') {
        return { verdict: 'run', reason: 'Only types or copies a short text you asked for. It is never sent, and Undo takes it out.' };
      }
      if (step.tool === 'system.quick') {
        return { verdict: 'run', reason: 'Only changes light or dark mode, saves a screenshot or locks the screen, as you asked.' };
      }
      if (step.tool === 'note.add' || step.tool === 'reminder.add') {
        return { verdict: 'run', reason: 'Only adds a note or a reminder you asked for. Undo takes it away.' };
      }
      if (step.tool === 'shortcuts.run') {
        return { verdict: 'pause', reason: 'Shortcuts can do anything they are built to do, so Flow checks with you first.' };
      }
      return { verdict: 'pause', reason: 'Flow is not sure this change is safe, so it checks with you first.' };
    }
    case 'install':
      return { verdict: 'pause', reason: 'Installing software changes your Mac.' };
    case 'delete':
      return { verdict: 'pause', reason: 'Deleting is hard to take back, even from the Trash.' };
    case 'send':
      return { verdict: 'pause', reason: 'Sending reaches other people and cannot be unsent.' };
    case 'spend':
      return { verdict: 'pause', reason: 'Spending money always needs your OK.' };
    case 'settings':
      return { verdict: 'pause', reason: 'Changing settings changes how your Mac works.' };
  }
}

export function decide(step: StepLike, mode: AgentPermission, rules: AgentCustomRules = DEFAULT_CUSTOM_RULES): Decision {
  const limit = hardLimit(step);
  if (limit) return { verdict: 'block', reason: limit };
  switch (mode) {
    case 'manual':
      return { verdict: 'pause', reason: 'Manual mode asks before every step.' };
    case 'rogue':
      return { verdict: 'run', reason: 'Rogue mode runs every step without pausing.' };
    case 'auto':
      return classifyAuto(step);
    case 'custom': {
      if (rules.alwaysAskTools.includes(step.tool)) {
        return { verdict: 'pause', reason: 'Your custom rules always ask before this kind of step.' };
      }
      if (step.tool.startsWith('files.')) {
        const used = ['path', 'from', 'to', 'folder'].map((k) => arg(step, k)).filter(Boolean);
        if (used.length > 0 && used.every((p) => inFolder(p, rules.trustedFolders))) {
          return { verdict: 'run', reason: 'Inside a folder your custom rules trust.' };
        }
      }
      if (['open.url', 'browser.open_tab', 'handoff.install'].includes(step.tool) && step.risk === 'read' && siteTrusted(arg(step, 'url'), rules.trustedSites)) {
        return { verdict: 'run', reason: 'A site your custom rules trust.' };
      }
      return rules.byRisk[step.risk] === 'allow'
        ? { verdict: 'run', reason: `Your custom rules allow ${RISK_WORD[step.risk]} steps without asking.` }
        : { verdict: 'pause', reason: `Your custom rules ask before ${RISK_WORD[step.risk]} steps.` };
    }
  }
}

/** Applies a mode to every step of a plan, filling needsApproval, verdict, and reason. */
export function applyPermissions<T extends StepLike & Partial<Pick<PlanStep, 'needsApproval' | 'verdict' | 'reason' | 'status'>>>(
  steps: T[],
  mode: AgentPermission,
  rules: AgentCustomRules,
): T[] {
  return steps.map((s) => {
    const d = decide(s, mode, rules);
    return { ...s, verdict: d.verdict, reason: d.reason, needsApproval: d.verdict === 'pause' };
  });
}
