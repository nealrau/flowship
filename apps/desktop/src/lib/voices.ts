/**
 * Flow's voices for spoken Agent replies (decision D70).
 *
 * Five voices from Phonon's catalogue (gradium/phonon-voices, Apache-2.0) run on one shared
 * local model, Phonon 31M English (gradium/phonon-31m-en, Apache-2.0). They were picked to run
 * from calm to playful; each line says what sets the voice apart (the catalogue's own words, plus
 * what was measured on this model: docs/voices.md). The Mac's built-in voice is the instant
 * fallback while the voice model downloads, and whenever it is not available. Each voice keeps
 * its own tuning (bridge/areas/voices.ts).
 * Pinned download URLs and hashes live in the native models module.
 */
import type { VoiceInfo } from '@/bridge/types';

export const VOICE_MODEL_ID = 'phonon-31m-en';

/** Bytes for the model, its tokenizer and config, and the five voice files. */
export const VOICE_MODEL_BYTES = 64_512_352 + 277_967 + 4_634 + 5 * 256_136;

export const PHONON_VOICES: readonly Omit<VoiceInfo, 'ready'>[] = [
  { id: 'phonon-hadley', name: 'Hadley', locale: 'en-US', engine: 'phonon', modelId: VOICE_MODEL_ID, description: 'Settled and kind, bright and clear.' },
  { id: 'phonon-preston', name: 'Preston', locale: 'en-US', engine: 'phonon', modelId: VOICE_MODEL_ID, description: 'Low and steady, calm and focused.' },
  { id: 'phonon-hugh', name: 'Hugh', locale: 'en-GB', engine: 'phonon', modelId: VOICE_MODEL_ID, description: 'Soft and close, with a lively lilt.' },
  { id: 'phonon-bryony', name: 'Bryony', locale: 'en-GB', engine: 'phonon', modelId: VOICE_MODEL_ID, description: 'Warm and brisk, with a light lift.' },
  { id: 'phonon-zoey', name: 'Zoey', locale: 'en-US', engine: 'phonon', modelId: VOICE_MODEL_ID, description: 'Playful and upbeat, quick and high.' },
];

export const APPLE_VOICE: Omit<VoiceInfo, 'ready'> = {
  id: 'apple-system',
  name: 'Mac voice',
  locale: 'system',
  engine: 'apple',
  description: 'The stand-in, from System Settings.',
};

export const DEFAULT_VOICE = 'phonon-hadley';

export const SAMPLE_LINE = "Hi, I'm Flow. I'll tell you what I'm doing as I go, and you can stop me any time with Escape.";

/** Resolves the voice that will actually speak: the chosen one if ready, otherwise the Mac voice. */
export function effectiveVoice(chosen: string, voices: VoiceInfo[]): VoiceInfo {
  const pick = voices.find((v) => v.id === chosen && v.ready);
  return pick ?? { ...APPLE_VOICE, ready: true };
}

/** One line without its markdown marks. A heading or a list item ends with a period, so it does not run into the next line. */
function plainLine(raw: string): string {
  const line = raw.trim().replace(/^[> ]+/, '');
  if (/^[-*_=|: ]{3,}$/.test(line)) return '';
  const body = line.replace(/^#+ +/, '').replace(/^(?:[-*+] (?:\[[ x]\] )?|\u2022 )/, '');
  const listed = body !== line || /^\d{1,2}[.)] /.test(line) || line.startsWith('|');
  const cells = body.startsWith('|')
    ? body
        .split('|')
        .map((c) => c.trim())
        .filter(Boolean)
        .join(', ')
    : body;
  const text = cells
    .replace(/\*{2,}|~~/g, '')
    .replace(/(^|[^\p{L}\p{N}\s])\*|\*($|[^\p{L}\p{N}\s])|(?<=\s)\*(?=\S)|(?<=\S)\*(?=\s)/gu, '$1$2')
    .replace(/(?<![\p{L}\p{N}])_+(?=\S)|(?<=\S)_+(?![\p{L}\p{N}])/gu, '');
  return listed && /[\p{L}\p{N})%"']$/u.test(text) ? `${text}.` : text;
}

/**
 * Writes a reply the way it is shown while it is heard: no markdown, no code, short addresses.
 * Mirrors `for_speech` in crates/flowship-core/src/spoken.rs.
 */
export function forSpeech(text: string): string {
  return text
    .replace(/```[\s\S]*?```/g, ' ')
    .replace(/`([^`]+)`/g, '$1')
    .replace(/(!?)\[([^[\]\n]*)\]\([^)]*\)/g, (_, picture: string, label: string) => (picture ? '' : label))
    .replace(/https?:\/\/(?:www\.)?([^/\s]+)\S*/g, '$1')
    .split('\n')
    .map(plainLine)
    .join(' ')
    .replace(/\s+/g, ' ')
    .trim();
}
