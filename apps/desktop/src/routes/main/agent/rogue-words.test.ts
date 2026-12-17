// The Rogue dialog says only what the permission rule does. The list of what Rogue runs without asking, and of
// what still waits in every mode, is read from the rule itself (`decide_ui` and `Class::always_asks` in
// crates/flowship-core/src/ui_risk.rs), so the words fail this test if they claim something the rule does not do.
import { describe, expect, it } from 'vitest';
import rule from '../../../../../../crates/flowship-core/src/ui_risk.rs?raw';
import { ROGUE_WORDS } from './permission';

/** The first group of a pattern in the rule; the test fails if the rule no longer has that shape. */
const group = (pattern: RegExp): string => {
  const found = rule.match(pattern)?.[1];
  if (!found) throw new Error(`ui_risk.rs no longer matches ${pattern}; read it again and update this test`);
  return found;
};
/** The kinds of step the rule tells apart. */
const classes = [...group(/enum Class \{([\s\S]*?)\n\}/).matchAll(/^\s{4}([A-Z][A-Za-z]+),/gm)].map((m) => m[1] ?? '');
/** The kinds that wait for the person's OK in every mode, Rogue included. */
const alwaysAsks = [...group(/fn always_asks\(self\) -> bool \{\s*matches!\(self, ([^)]*)\)/).matchAll(/Class::([A-Za-z]+)/g)].map((m) => m[1] ?? '');
/** How the dialog names each kind of step that changes something: the verb for "will ... without asking", and the word for "still waits". */
const NAMED: Record<string, { verb: string; waits: RegExp }> = {
  Settings: { verb: 'change settings', waits: /settings/i },
  Send: { verb: 'share', waits: /sharing/i },
  HandIn: { verb: 'submit', waits: /submitting/i },
  Delete: { verb: 'delete', waits: /deleting/i },
  Install: { verb: 'install', waits: /installs/i },
  Spend: { verb: 'spend', waits: /spending|payments/i },
};
/** Kinds the dialog does not name: moving around, ordinary changes, steps Flow cannot tell, and quitting. */
const UNNAMED = ['Navigate', 'Ordinary', 'Unsure', 'Quit'];
const word = (text: string, verb: string) => new RegExp(`\\b${verb}\\b`, 'i').test(text);

describe('the Rogue dialog says what Rogue does, and nothing else', () => {
  it('reads the rule: Rogue runs every step except the ones that always ask', () => {
    expect(rule).toMatch(/PermissionMode::Rogue => Verdict::Run\(/);
    expect([...alwaysAsks].sort()).toEqual(['HandIn', 'Install', 'Spend']);
    expect(classes.length).toBeGreaterThan(5);
    // A new kind of step must be named here (or listed as one the dialog does not name) before the test passes.
    for (const c of classes) expect(c in NAMED || UNNAMED.includes(c), `${c} is neither named nor left out on purpose`).toBe(true);
  });

  for (const subject of ['flow', 'clients'] as const) {
    it(`${subject}: what runs without asking, and what still waits`, () => {
      const { acts, waits } = ROGUE_WORDS[subject];
      for (const [kind, { verb, waits: waitWord }] of Object.entries(NAMED)) {
        if (alwaysAsks.includes(kind)) {
          expect(word(acts, verb), `"${acts}" must not say Rogue will ${verb} without asking`).toBe(false);
          expect(waits, `${kind} still waits, and the dialog says so`).toMatch(waitWord);
        } else {
          expect(word(acts, verb), `"${acts}" says Rogue will ${verb} without asking`).toBe(true);
        }
      }
      expect(acts).toContain('without asking you first');
    });
  }

  it('says that a web page can try to steer Flow, and that Rogue does not stop it from sending what it read', () => {
    expect(ROGUE_WORDS.flow.pages).toBe('A web page Flow reads can try to steer it, and in Rogue nothing stops Flow from sending what it read.');
    expect(ROGUE_WORDS.flow.acts).toBe('Flow will delete, share, and change settings without asking you first. Every step of a plan runs as soon as you press Run.');
    expect(ROGUE_WORDS.flow.waits).toBe('Installs, spending money, and submitting, sending or posting still wait for your OK.');
  });
});
