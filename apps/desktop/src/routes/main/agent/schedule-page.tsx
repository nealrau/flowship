/*
 * Agent > Scheduled: requests Flow does later, on this Mac or in the cloud
 * (docs/schedule.md). One sentence fills the form ("Every weekday at 9
 * summarize the news"); when it does not say when, the fields under it do.
 */
import { useEffect, useId, useRef, useState, type FormEvent } from 'react';
import { bridge } from '@/bridge';
import type { ScheduledSession, SchedulePlace, ScheduleSnapshot, ScheduleWhen } from '@/bridge/areas/schedule';
import { Button } from '@ui/components/button';
import { Field, Input, Select } from '@ui/components/input';
import { SegmentedControl } from '@ui/components/segmented-control';
import { Switch } from '@ui/components/switch';
import { PixelIcon } from '@ui/icons/PixelIcon';
import { LinkButton, MarkNote, Panel, Rule } from '../kit';
import { FLOW } from './flow';
import { ScreenHeading } from './panel';

export type Repeat = 'once' | 'daily' | 'weekdays' | '0' | '1' | '2' | '3' | '4' | '5' | '6';

const REPEATS: { value: Repeat; label: string }[] = [
  { value: 'once', label: 'Once' },
  { value: 'daily', label: 'Every day' },
  { value: 'weekdays', label: 'Weekdays' },
  ...['Sunday', 'Monday', 'Tuesday', 'Wednesday', 'Thursday', 'Friday', 'Saturday'].map((d, i) => ({ value: String(i) as Repeat, label: `Every ${d}` })),
];

/** The form's fields as a rule. Null while something is missing. */
export function whenOf(repeat: Repeat, date: string, time: string): ScheduleWhen | null {
  if (!/^\d{2}:\d{2}$/.test(time)) return null;
  if (repeat === 'once') return /^\d{4}-\d{2}-\d{2}$/.test(date) ? { kind: 'once', at: `${date}T${time}` } : null;
  const days = repeat === 'daily' ? [0, 1, 2, 3, 4, 5, 6] : repeat === 'weekdays' ? [1, 2, 3, 4, 5] : [Number(repeat)];
  return { kind: 'weekly', days, at: time };
}

/** "Today, 3:05 PM" or "Dec 12, 3:05 PM". */
export function pastTime(at: number, now = Date.now()): string {
  const d = new Date(at * 1000);
  const time = d.toLocaleTimeString([], { hour: 'numeric', minute: '2-digit' });
  const day = d.toDateString() === new Date(now).toDateString() ? 'Today' : d.toLocaleDateString([], { month: 'short', day: 'numeric' });
  return `${day}, ${time}`;
}

const message = (e: unknown) => (e instanceof Error ? e.message : String(e));
const pad = (n: number) => String(n).padStart(2, '0');
const today = () => {
  const d = new Date();
  return `${d.getFullYear()}-${pad(d.getMonth() + 1)}-${pad(d.getDate())}`;
};

function AddForm({ snapshot }: { snapshot: ScheduleSnapshot }) {
  const placeId = useId();
  const [text, setText] = useState('');
  const [read, setRead] = useState<{ when: ScheduleWhen; request: string; words: string } | null>(null);
  const [repeat, setRepeat] = useState<Repeat>('once');
  const [date, setDate] = useState(today);
  const [time, setTime] = useState('09:00');
  const [place, setPlace] = useState<SchedulePlace>('mac');
  const [saving, setSaving] = useState(false);
  const [error, setError] = useState<string | null>(null);

  // What the sentence says about when, as it is typed; an answer to older words is dropped.
  const latest = useRef('');
  const type = (value: string) => {
    setText(value);
    setError(null);
    latest.current = value;
    bridge.schedule
      .read(value)
      .then((r) => latest.current === value && setRead(r))
      .catch(() => setRead(null));
  };

  const when = read?.when ?? whenOf(repeat, date, time);
  const request = (read?.request ?? text).trim();
  const submit = (event: FormEvent) => {
    event.preventDefault();
    if (!when || !request || saving) return;
    setSaving(true);
    setError(null);
    bridge.schedule
      .add(request, when, place)
      .then(() => {
        setText('');
        setRead(null);
      })
      .catch((e: unknown) => setError(message(e)))
      .finally(() => setSaving(false));
  };

  return (
    <form onSubmit={submit} className="flex flex-col gap-3">
      <Field label={`What should ${FLOW} do, and when?`}>
        <Input value={text} onChange={(e) => type(e.target.value)} placeholder="Every weekday at 9, summarize the tech news" autoComplete="off" className="text-[15px]" />
      </Field>
      {read ? (
        <p className="text-[13px] leading-5 text-ink-muted" aria-live="polite">
          <span className="text-ink">{read.words}:</span> {read.request}
        </p>
      ) : (
        <div className="flex flex-wrap items-end gap-3">
          <Field label="Repeat">
            <Select options={REPEATS} value={repeat} onValueChange={setRepeat} className="w-44" />
          </Field>
          {repeat === 'once' && (
            <Field label="Day">
              <Input type="date" value={date} min={today()} onChange={(e) => setDate(e.target.value)} />
            </Field>
          )}
          <Field label="Time">
            <Input type="time" value={time} onChange={(e) => setTime(e.target.value)} />
          </Field>
        </div>
      )}
      <div className="flex flex-wrap items-center justify-between gap-x-6 gap-y-3">
        <div className="flex items-center gap-3">
          <span id={placeId} className="text-[13px] text-ink-muted">
            Where
          </span>
          <SegmentedControl
            aria-labelledby={placeId}
            options={[
              { value: 'mac', label: 'This Mac' },
              { value: 'cloud', label: 'Cloud', disabled: !snapshot.cloud },
            ]}
            value={place}
            onValueChange={(v) => setPlace(v as SchedulePlace)}
          />
        </div>
        <Button type="submit" variant="primary" icon={<PixelIcon name="clock" />} disabled={!when || !request} loading={saving}>
          Schedule
        </Button>
      </div>
      <p className="text-[13px] leading-5 text-ink-muted">
        {place === 'cloud'
          ? `Runs at Anthropic with your own key, even when this Mac is off. It can search the web, not use your apps or files. At most ${snapshot.capCents} cents a run. Your request is kept there until you remove it.`
          : snapshot.cloud
            ? `${FLOW} works in the background on this Mac, with your apps and files. FlowShip must be open.`
            : `${FLOW} works in the background on this Mac, with your apps and files. FlowShip must be open. For the cloud, add an Anthropic key in Code.`}
      </p>
      {error && <MarkNote>{error}</MarkNote>}
    </form>
  );
}

function Row({ session }: { session: ScheduledSession }) {
  const [open, setOpen] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  const labelId = useId();
  const act = (work: Promise<unknown>) => {
    setBusy(true);
    setError(null);
    work.catch((e: unknown) => setError(message(e))).finally(() => setBusy(false));
  };
  const { last, state } = session;
  return (
    <li className="flex flex-col gap-1.5 py-3">
      <div className="flex items-start gap-4">
        <div className="min-w-0 flex-1">
          <p id={labelId} className="text-[15px] leading-6 text-ink">
            {session.request}
          </p>
          <p className="text-[13px] leading-5 text-ink-muted">
            {session.words}, {session.place === 'cloud' ? 'in the cloud' : 'on this Mac'}
            {state === 'running' ? '. Running now.' : state ? `. ${state}.` : ''}
          </p>
        </div>
        <Switch checked={session.on} onCheckedChange={(on) => act(bridge.schedule.set(session.id, on))} disabled={busy} aria-labelledby={labelId} />
      </div>
      <div className="flex flex-wrap items-center gap-x-4 gap-y-1 text-[13px] leading-5 text-ink-muted">
        {last && (
          <span>
            {pastTime(last.at)}: {last.ok ? 'done' : 'not done'}.{' '}
            <LinkButton onClick={() => setOpen((o) => !o)}>{open ? 'Hide result' : 'Show result'}</LinkButton>
          </span>
        )}
        {state !== 'running' && <LinkButton onClick={() => act(bridge.schedule.runNow(session.id))}>Run now</LinkButton>}
        <LinkButton onClick={() => act(bridge.schedule.remove(session.id))}>Remove</LinkButton>
      </div>
      {open && last && <p className="max-h-64 overflow-y-auto bg-paper-sunken p-3 text-[14px] leading-6 whitespace-pre-wrap text-ink">{last.text}</p>}
      {error && <MarkNote>{error}</MarkNote>}
    </li>
  );
}

function LidRow({ on }: { on: boolean }) {
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const labelId = useId();
  return (
    <div className="flex flex-col gap-2">
      <div className="flex items-start gap-4">
        <div className="min-w-0 flex-1">
          <p id={labelId} className="text-[15px] leading-6 text-ink">
            Keep working with the lid closed
          </p>
          <p className="text-[13px] leading-5 text-ink-muted">
            Wakes this Mac for a session and keeps it awake until it ends, on power or above 20 percent battery, and not when it runs hot. macOS asks for your password once. Keep it out of a bag while it works.
          </p>
        </div>
        <Switch
          checked={on}
          disabled={busy}
          aria-labelledby={labelId}
          onCheckedChange={(next) => {
            setBusy(true);
            setError(null);
            bridge.schedule
              .setLid(next)
              .catch((e: unknown) => setError(message(e)))
              .finally(() => setBusy(false));
          }}
        />
      </div>
      {error && <MarkNote>{error}</MarkNote>}
    </div>
  );
}

export function SchedulePage() {
  const headingId = useId();
  const [snapshot, setSnapshot] = useState<ScheduleSnapshot | null>(null);
  const [failed, setFailed] = useState<string | null>(null);
  useEffect(() => {
    let live = true;
    const off = bridge.on('schedules', setSnapshot);
    bridge.schedule
      .list()
      .then((s) => live && setSnapshot(s))
      .catch((e: unknown) => live && setFailed(message(e)));
    return () => {
      live = false;
      off();
    };
  }, []);
  return (
    <>
      <ScreenHeading id={headingId} title="Scheduled." rest={`${FLOW} does it later.`} />
      {failed && <MarkNote>{failed}</MarkNote>}
      {snapshot && (
        <div className="flex flex-col gap-5">
          <Panel className="px-5 py-4">
            <AddForm snapshot={snapshot} />
          </Panel>
          {snapshot.sessions.length > 0 && (
            <ul aria-labelledby={headingId} className="divide-y divide-rule">
              {snapshot.sessions.map((s) => (
                <Row key={s.id} session={s} />
              ))}
            </ul>
          )}
          <Rule />
          <LidRow on={snapshot.lid} />
        </div>
      )}
    </>
  );
}
