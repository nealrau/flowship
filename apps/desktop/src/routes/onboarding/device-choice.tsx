/*
 * The performance question, as parts both the setup step and Settings use
 * (idea 11): what FlowShip read about this computer, in plain words, and the
 * three choices with what each means for speed, battery and download size.
 * Nothing here talks to the bridge, so it renders the same in a test.
 *
 * The words come from the profile the app worked out for this computer
 * (DeviceProfile), so a choice says what it really does here: a smaller model
 * on a smaller computer, the Mac's own voice for the battery choice.
 */
import type { ReactNode } from 'react';
import type { DeviceInfo, DevicePreference, DeviceProfile, DeviceSpecs } from '@/bridge/areas/device';
import { formatBytes } from '@ui/components/progress';
import { RadioCards, type RadioCardOption } from '@/routes/main/kit';
import { MODELS } from '@/lib/model-names';

/** Megabytes in plain words: "3.1 GB", "850 MB". */
export function megabytes(mb: number): string {
  return formatBytes(mb * 1_048_576);
}

function minutes(seconds: number): string {
  if (seconds < 60) return `${seconds} seconds`;
  const m = Math.round(seconds / 60);
  return m === 1 ? '1 minute' : `${m} minutes`;
}

/** One fact about this computer: a label and a value. Unknown values say so. */
export interface SpecLine {
  label: string;
  value: string;
}

export function specLines(specs: DeviceSpecs): SpecLine[] {
  const unknown = 'Not known';
  const graphics: Record<DeviceSpecs['graphics'], string> = {
    apple: 'Apple silicon, shared with the memory',
    dedicated: specs.videoMemoryGb > 0 ? `A separate graphics card with ${specs.videoMemoryGb} GB of its own` : 'A separate graphics card',
    integrated: 'Built into the processor',
    none: 'None I can use',
  };
  const power: Record<DeviceSpecs['power'], string> = { plugged: 'Plugged in', battery: 'On battery', unknown };
  return [
    { label: 'Chip', value: specs.chip.trim() || unknown },
    { label: 'Memory', value: specs.memoryGb > 0 ? `${specs.memoryGb} GB` : unknown },
    { label: 'Processor cores', value: specs.cores > 0 ? String(specs.cores) : unknown },
    { label: 'Graphics', value: graphics[specs.graphics] },
    { label: 'Power', value: power[specs.power] },
    { label: 'Free space', value: specs.freeDiskGb > 0 ? `${specs.freeDiskGb} GB` : unknown },
  ];
}

/**
 * Which profile settings something in the product follows. A choice only says what the product
 * really does. Buddies take their limit from `device::buddy_limit` (the Buddies step in
 * agent/task.rs; check 10.4), so the limit is stated. The wake listener reads
 * `device::wake_listening` for every piece it hears (listen.rs; check 10.4): on a gated profile
 * the recognizer starts only after the voice gate hears real speech, so that is stated too.
 */
export const CONSUMERS = { wakeGate: true, buddyLimit: true };

export const CHOICE_NAMES: Record<DevicePreference, string> = {
  quality: 'Best quality',
  balanced: 'Balanced',
  battery: 'Longest battery',
};

/** Said where the open language model does not run (Windows today), in place of what the model would do. */
export const NO_LANGUAGE_MODEL_LINE =
  'The open language model that runs on a Mac does not run on Windows yet, so Medium cleanup works like Light. Dictation, spoken replies, and tasks with a cloud model work as usual.';

/**
 * Said on a Windows PC that is short of memory even for what runs there (the speech model, the voices and the app): it
 * is not hidden, nothing is switched off, and the language model is still named as not running, so nothing is promised.
 */
export const SMALL_WINDOWS_LINE =
  'This computer has less memory than I am built for. Dictation and spoken replies still work, but they can be slow while other apps are open. The open language model that runs on a Mac does not run on Windows yet, so Medium cleanup works like Light.';

/** What this computer can do, in a sentence. Every computer can do everything; a smaller one uses lighter models. */
export function capabilityLine(info: DeviceInfo): string {
  const { specs } = info;
  if (!info.languageModelRuns) return info.profiles.every((p) => p.fits) ? NO_LANGUAGE_MODEL_LINE : SMALL_WINDOWS_LINE;
  const here = specs.system === 'windows' ? 'this computer' : 'this Mac';
  const balanced = info.profiles.find((p) => p.preference === 'balanced') ?? info.current;
  if (!info.profiles.every((p) => p.fits)) {
    // Below the 8 GB FlowShip is built for: say what is true. Everything is on, with the lightest models; a very long text is where it shows.
    return `${here[0]!.toUpperCase()}${here.slice(1)} has less memory than I am built for, so I use the lightest open models. Short dictation and edits work as usual. A very long text can be slow, and I will say so if it is too long.`;
  }
  if (balanced.languageModel.id === MODELS.tiller.local) {
    const why = specs.memoryGb > 0 && specs.memoryGb < 12 ? `only ${specs.memoryGb} GB of memory` : 'no graphics I can use for it';
    return `${here[0]!.toUpperCase()}${here.slice(1)} has ${why}, so I use the smaller open model. Everything works the same as on a bigger computer.`;
  }
  return `${here[0]!.toUpperCase()}${here.slice(1)} can run the larger open model, so everything works at full strength.`;
}

/** The memory a choice takes: while it works, for the moment a very long text runs alone, and at rest. */
function memoryFact(profile: DeviceProfile): string {
  const rest = `${megabytes(profile.restingMb)} when nothing is running`;
  if (profile.longPeakMb > profile.peakMb) {
    return `Uses up to ${megabytes(profile.peakMb)} of memory while it works, ${megabytes(profile.longPeakMb)} for a moment on a very long text, and ${rest}.`;
  }
  return `Uses up to ${megabytes(profile.peakMb)} of memory, and ${rest}.`;
}

/**
 * What one choice means here for speed, for battery and memory, and for the download. `languageModelRuns` is false where the
 * open language model does not run (Windows today): a choice then says only what it changes there, the voice's readiness, and never names the model.
 */
export function choiceFacts(profile: DeviceProfile, live: typeof CONSUMERS = CONSUMERS, languageModelRuns = true): { speed: string; battery: string; download: string } {
  const model = profile.languageModel.name;
  const load = !languageModelRuns
    ? `Spoken replies start quickly for ${minutes(profile.voiceIdleSeconds)} after the last one, then the voice rests.`
    : profile.warmLanguageAtLaunch
      ? `Quick from the first word: ${model} loads when FlowShip starts and stays ready for ${minutes(profile.languageIdleSeconds)} after you stop.`
      : `${model} loads the first time you need it, so the first answer after a long pause takes a moment longer. It rests after ${minutes(profile.languageIdleSeconds)}.`;
  const speed = live.buddyLimit ? `${load} Up to ${profile.buddyLimit} Buddies work at once.` : load;
  const parts = [memoryFact(profile)];
  if (profile.voice === 'system') parts.push('I speak with the system voice.');
  if (live.wakeGate && profile.wake === 'gated') parts.push('The wake word listens only when it hears speech.');
  if (profile.animation === 'reduced') parts.push('Screens stay still.');
  const missing = profile.missing.reduce((sum, m) => sum + m.sizeBytes, 0);
  const download =
    missing > 0
      ? `${formatBytes(missing)} to download when you choose this, all in one pass. ${megabytes(profile.downloadMb)} on disk in all.`
      : `Nothing new to download. ${megabytes(profile.downloadMb)} on disk in all.`;
  return { speed, battery: parts.join(' '), download };
}

/** A suggestion when the computer is on battery and the setup is not already set to save it. */
export function powerHint(info: DeviceInfo): string | null {
  if (info.specs.power !== 'battery' || info.preference === 'battery') return null;
  return `This computer is on battery. ${CHOICE_NAMES.battery} makes it last longer.`;
}

/** Which model Flow is using, when that is not the one in use here: the one the person has (a model kept by hand is theirs), which `current` carries. Null when they agree. */
export function modelStatusLine(info: DeviceInfo): string | null {
  // No model runs here, and the capability line already says so.
  if (!info.languageModelRuns) return null;
  const chosen = info.current.languageModel;
  const running = info.running;
  if (running?.id === chosen.id) {
    // The person kept a model by hand that is not the one this choice would pick: say it is theirs.
    const pick = info.preference ? info.profiles.find((p) => p.preference === info.preference)?.languageModel : undefined;
    if (info.preference && pick && pick.id !== chosen.id) {
      return `Flow is using ${chosen.name}, the model you kept yourself. ${CHOICE_NAMES[info.preference]} would use ${pick.name}.`;
    }
    return null;
  }
  if (info.downloading.includes(chosen.id)) {
    return running
      ? `${chosen.name} is downloading. Flow keeps using ${running.name} until it is here.`
      : `${chosen.name} is downloading. Until it is here, Medium cleanup works like Light.`;
  }
  if (!info.current.missing.some((m) => m.id === chosen.id)) return null;
  return running ? `Flow is using ${running.name}. ${chosen.name} is not downloaded yet.` : `${chosen.name} is not downloaded yet, so Medium cleanup works like Light until it is.`;
}

function Fact({ label, children }: { label: string; children: ReactNode }) {
  return (
    <span className="block">
      <span className="font-semibold text-ink">{label}. </span>
      {children}
    </span>
  );
}

/** What FlowShip read, as a list of labelled facts. */
export function SpecList({ specs, className }: { specs: DeviceSpecs; className?: string }) {
  return (
    <dl className={className ?? 'grid grid-cols-[auto_1fr] gap-x-4 gap-y-1 text-[14px] leading-5'}>
      {specLines(specs).map((line) => (
        <div key={line.label} className="contents">
          <dt className="text-ink-muted">{line.label}</dt>
          <dd className="text-ink">{line.value}</dd>
        </div>
      ))}
    </dl>
  );
}

export interface DeviceChoiceProps {
  info: DeviceInfo;
  value: DevicePreference | undefined;
  onChange: (preference: DevicePreference) => void;
  disabled?: boolean;
  /** Names the group for screen readers. */
  labelledBy?: string;
}

/** The three choices. The one suggested for this computer says so. */
export function DeviceChoice({ info, value, onChange, disabled, labelledBy }: DeviceChoiceProps) {
  const options: RadioCardOption<DevicePreference>[] = info.profiles.map((profile) => {
    const facts = choiceFacts(profile, CONSUMERS, info.languageModelRuns);
    return {
      value: profile.preference,
      disabled,
      label: (
        <>
          {CHOICE_NAMES[profile.preference]}
          {profile.preference === info.recommended && <span className="ml-2 text-moss">Suggested for this computer</span>}
        </>
      ),
      description: (
        <span className="flex flex-col gap-1">
          <Fact label="Speed">{facts.speed}</Fact>
          <Fact label="Battery and memory">{facts.battery}</Fact>
          <Fact label="Download">{facts.download}</Fact>
          {/* The model the choice names, with the real open model it runs on (L42, L51). */}
          {info.languageModelRuns && profile.languageModel.runsOn && <span className="block text-ink-muted">{profile.languageModel.runsOn}</span>}
        </span>
      ),
    };
  });
  return <RadioCards<DevicePreference> options={options} value={value} onValueChange={onChange} aria-labelledby={labelledBy} />;
}
