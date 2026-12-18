// The switch for answering Flow's questions with Tab and Esc (Settings, Rules
// and access, Permissions): on by default in the app and the bridge alike,
// saved as ghost.answerKeys, and on the Permissions page.
//   pnpm --filter @flowship/desktop exec vitest run answer-keys-settings
import { describe, expect, it } from 'vitest';
import { mockBridge } from '@/bridge/mock';
import { ghostDefaults } from '@/bridge/areas/ghost';
import { ANSWER_KEYS_LABEL, ANSWER_KEYS_LINE } from './agent-settings';
import pageSource from './agent-settings.tsx?raw';
import ghostRust from '../../../../src-tauri/src/settings/ghost.rs?raw';

describe('answering questions with Tab and Esc', () => {
  it('is on by default, in the bridge and in the app', async () => {
    expect(ghostDefaults.answerKeys).toBe(true);
    expect((await mockBridge.settings.get()).ghost.answerKeys).toBe(true);
    expect(ghostRust).toContain('pub answer_keys: bool');
    expect(ghostRust).toContain('answer_keys: true');
    expect(ghostRust).toContain('rename_all = "camelCase", default');
  });

  it('sits on the Permissions page, saved as ghost.answerKeys, and says what it does', () => {
    expect(ANSWER_KEYS_LABEL).toBe("Answer Flow's questions with Tab and Esc");
    expect(ANSWER_KEYS_LINE).toContain('Payments and installs still need a click to allow.');
    const page = pageSource.split('export function PermissionsPage()')[1]!.split('export function RulesPage()')[0]!;
    expect(page).toContain('label={ANSWER_KEYS_LABEL}');
    expect(page).toContain("checked={settings?.ghost?.answerKeys ?? true}");
    expect(page).toContain('answerKeys } })');
  });
});
