/*
 * The Code task, both parts optional: paste an API key to see which provider
 * it belongs to and that it goes only to the system keychain, and shape a
 * rambling spoken task into goal, context, constraints, and done when.
 *
 * The key lives only in this component's state until Save, is cleared right
 * after, and is never shown again: the bridge returns a masked hint.
 */
import { useId, useState } from 'react';
import { bridge } from '@/bridge';
import type { ProviderId, StructuredTask } from '@/bridge/types';
import { detectProvider, PROVIDERS } from '@/lib/providers';
import { Button } from '@ui/components/button';
import { Field, Input, Textarea } from '@ui/components/input';
import { SegmentedControl } from '@ui/components/segmented-control';
import { PixelIcon } from '@ui/icons/PixelIcon';
import { useOnboarding } from './context';
import { Card, IconLine, Label, Problem, SimulatedNote } from './kit';
import { APP, effectivePushKey, pushKeyWords } from './steps';

/** "an Anthropic", "an xAI", "a Groq". */
function withArticle(name: string): string {
  return `${/^([AEIOU]|xAI)/.test(name) ? 'an' : 'a'} ${name}`;
}

function errorText(error: unknown, fallback: string): string {
  return error instanceof Error && error.message ? error.message : typeof error === 'string' && error ? error : fallback;
}

function TaskView({ task }: { task: StructuredTask }) {
  const list = (items: readonly string[], empty: string) =>
    items.length ? (
      <ul className="flex flex-col gap-1">
        {items.map((item) => (
          <li key={item} className="flex gap-2">
            <span aria-hidden className="font-pixel text-px-1 text-ink-muted">
              -
            </span>
            <span>{item}</span>
          </li>
        ))}
      </ul>
    ) : (
      <span className="text-ink-muted">{empty}</span>
    );
  return (
    <Card className="p-4">
      <dl className="grid gap-x-4 gap-y-3 text-[14px] leading-5 text-ink sm:grid-cols-[auto_1fr]">
        <dt className="font-pixel text-px-1 text-ink-muted">Goal</dt>
        <dd>{task.goal || <span className="text-ink-muted">Not clear yet. Say what you want changed.</span>}</dd>
        <dt className="font-pixel text-px-1 text-ink-muted">Context</dt>
        <dd>{task.context || <span className="text-ink-muted">None given.</span>}</dd>
        <dt className="font-pixel text-px-1 text-ink-muted">Constraints</dt>
        <dd>{list(task.constraints, 'None given.')}</dd>
        <dt className="font-pixel text-px-1 text-ink-muted">Done when</dt>
        <dd>{list(task.doneWhen, 'Not said.')}</dd>
      </dl>
    </Card>
  );
}

export function CodeTask() {
  const { memory, remember, platform, native, settings, announce } = useOnboarding();
  const code = memory.code;
  const [key, setKey] = useState('');
  const [choice, setChoice] = useState<ProviderId | null>(null);
  const [saving, setSaving] = useState(false);
  const [problem, setProblem] = useState<string | null>(null);
  const choiceId = useId();
  const vault = platform === 'windows' ? 'the protected key file on this PC' : 'the macOS Keychain';
  const detection = key.trim() ? detectProvider(key) : null;
  const ambiguous = detection?.confidence === 'guess';
  // When the key's shape fits several providers, the person picks; the best guess is preselected.
  const provider = detection ? (choice && detection.candidates.includes(choice) ? choice : detection.provider) : null;
  const words = pushKeyWords(effectivePushKey(settings, platform));

  let detected: string | null = null;
  if (detection?.confidence === 'certain') detected = `Looks like ${withArticle(PROVIDERS[detection.provider].name)} key.`;
  else if (ambiguous) detected = `The key's shape fits more than one provider. Which one is it?`;
  else if (detection) detected = `Not a key shape ${APP} knows. It will be saved for a custom OpenAI-compatible provider.`;

  const save = async () => {
    const trimmed = key.trim();
    if (!trimmed) return;
    setSaving(true);
    setProblem(null);
    try {
      const status = await bridge.code.saveKey(trimmed, ambiguous && provider ? { provider } : undefined);
      setChoice(null);
      setKey('');
      remember('code', { saved: status });
      announce(`Saved to ${vault}. ${APP} keeps only the hint ${status.hint}.`);
    } catch (error) {
      setProblem(errorText(error, `The key could not be saved to ${vault}.`));
    } finally {
      setSaving(false);
    }
  };

  const shape = async () => {
    remember('code', { shaping: true });
    setProblem(null);
    try {
      const task = await bridge.code.shapeTask(code.spoken);
      remember('code', { task, shaping: false });
      announce('Shaped into goal, context, constraints, and done when.');
    } catch (error) {
      remember('code', { shaping: false });
      setProblem(errorText(error, 'The task could not be shaped.'));
    }
  };

  const savedName = code.saved ? PROVIDERS[code.saved.provider].name : '';

  return (
    <div className="flex flex-col gap-5">
      <p className="text-[14px] leading-5 text-ink">
        Code works on your projects with the model provider you choose, using your own key. Both parts here are optional.
      </p>

      <Card lg className="flex flex-col gap-3 p-5">
        <Field
          label="API key, optional"
          hint={`It goes straight to ${vault} and never into ${APP}'s ${platform === 'windows' ? 'settings' : 'files'} or logs. Code mode sends it only to the provider it belongs to.`}
        >
          <Input
            type="password"
            value={key}
            onChange={(event) => setKey(event.target.value)}
            onKeyDown={(event) => {
              if (event.key === 'Enter') void save();
            }}
            placeholder="Paste a key, such as sk-ant-..."
            autoComplete="off"
            autoCorrect="off"
            autoCapitalize="off"
            spellCheck={false}
            leading={<PixelIcon name="key" />}
          />
        </Field>
        <p id={choiceId} aria-live="polite" className="min-h-5 text-[13px] leading-5 text-ink">
          {detected}
        </p>
        {ambiguous && detection && provider && (
          <SegmentedControl<ProviderId>
            kind="radio"
            size="sm"
            aria-labelledby={choiceId}
            options={detection.candidates.map((c) => ({ value: c, label: c === 'custom' ? 'Another provider' : PROVIDERS[c].name }))}
            value={provider}
            onValueChange={setChoice}
            className="self-start"
          />
        )}
        <div className="flex flex-wrap items-center gap-3">
          <Button onClick={() => void save()} loading={saving} disabled={!key.trim()} icon={<PixelIcon name="lock" />}>
            {platform === 'windows' ? 'Save the key' : 'Save to Keychain'}
          </Button>
          {code.saved && (
            <IconLine icon="check">
              Saved {savedName} key, shown only as <span className="font-semibold">{code.saved.hint}</span>.
            </IconLine>
          )}
        </div>
      </Card>

      <Card lg className="flex flex-col gap-3 p-5">
        <Field
          label="Describe a task out loud"
          hint={
            native
              ? `Hold ${words} in the box to dictate one, or shape the example.`
              : 'Edit the example, or shape it as it is.'
          }
        >
          <Textarea rows={3} autoGrow maxRows={6} value={code.spoken} onChange={(event) => remember('code', { spoken: event.target.value, task: null })} />
        </Field>
        <Button
          className="self-start"
          onClick={() => void shape()}
          loading={code.shaping}
          disabled={!code.spoken.trim()}
          icon={<PixelIcon name="code" />}
        >
          Shape it
        </Button>
        {code.task && (
          <div className="flex flex-col gap-2">
            <Label>Ready for Code</Label>
            <TaskView task={code.task} />
          </div>
        )}
      </Card>

      {problem && <Problem>{problem}</Problem>}

      <SimulatedNote>
        Your key is not stored anywhere: the preview keeps only the masked hint, until you reload. Shaping uses {APP}'s built-in rules, which the
        app also uses when no language model is around.
      </SimulatedNote>
    </div>
  );
}
