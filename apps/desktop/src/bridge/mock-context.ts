/*
 * The browser preview of what Flow knows (D83): a sample Mac's names, a scan
 * that takes a moment, and sources that forget what they found when turned
 * off. Preview switches: ?context=1 starts with learning allowed,
 * ?context=asked starts after "Not now", ?fda=0 shows Safari's history as
 * private (Full Disk Access).
 */
import type { BridgeEvents, ContextNote, ContextSettings, ContextSource, ContextStatus, KnownEntry, KnownKind, KnownPage, KnownQuery } from './types';

type Emit = <K extends keyof BridgeEvents>(event: K, payload: BridgeEvents[K]) => void;

const wait = (ms: number) => new Promise((r) => setTimeout(r, ms));
const param = (name: string) => (typeof location === 'undefined' ? null : new URLSearchParams(location.search).get(name));

/** kind, name, source, uses, detail, app */
type Sample = [KnownKind, string, ContextSource, number, string?, string?];

const SAMPLE: Sample[] = [
  ['site', 'DeltaMath', 'browser', 214, 'https://www.deltamath.com', 'Safari'],
  ['site', 'GitHub', 'browser', 160, 'https://github.com', 'Safari'],
  ['site', 'Google Docs', 'browser', 96, 'https://docs.google.com', 'Safari'],
  ['site', 'Khan Academy', 'browser', 41, 'https://www.khanacademy.org', 'Safari'],
  ['site', 'Schoology', 'browser', 37, 'https://app.schoology.com', 'Safari'],
  ['app', 'Safari', 'apps', 30, 'com.apple.Safari'],
  ['app', 'Figma', 'apps', 22, 'com.figma.Desktop'],
  ['person', 'Ashlee Smith', 'contacts', 18],
  ['app', 'Xcode', 'apps', 12, 'com.apple.dt.Xcode'],
  ['person', 'Marcus Chen', 'contacts', 9],
  ['app', 'Spotify', 'apps', 8, 'com.spotify.client'],
  ['app', 'Notion', 'apps', 6, 'notion.id'],
  ['app', 'Visual Studio Code', 'apps', 5, 'com.microsoft.VSCode'],
  ['person', 'Priya Patel', 'contacts', 4],
  ['app', 'Messages', 'apps', 3, 'com.apple.MobileSMS'],
  ['person', 'Katherine Lee', 'contacts', 2],
  ['person', 'Bobby', 'contacts', 1, 'Robert Lee'],
  ['place', 'Flowship', 'folders', 0, '~/Desktop/Projects/Flowship'],
  ['place', 'Figment Projects', 'folders', 0, '~/Desktop/Figment Projects'],
  ['place', 'AP Music Theory', 'folders', 0, '~/Documents/School/AP Music Theory'],
  ['place', 'Screenshots', 'folders', 0, '~/Desktop/Screenshots'],
  ['person', 'Dana Whitfield', 'contacts', 0],
  ['person', 'Jordan Alvarez', 'contacts', 0],
  ['person', 'Sam Okafor', 'contacts', 0],
  ['word', 'Figment Studio', 'contacts', 0],
  ['app', 'Calendar', 'apps', 0, 'com.apple.iCal'],
  ['app', 'Notes', 'apps', 0, 'com.apple.Notes'],
  ['app', 'Find My', 'apps', 0, 'com.apple.findmy'],
];

const ON: Record<ContextSource, keyof ContextSettings> = {
  contacts: 'contacts',
  apps: 'apps',
  folders: 'folders',
  browser: 'browser',
  dictation: 'dictation',
  tasks: 'tasks',
};

/** Starting settings for the preview. */
export function mockContextSettings(): ContextSettings {
  const start = param('context');
  return {
    allowed: start === '1',
    asked: start === '1' || start === 'asked',
    contacts: true,
    apps: true,
    folders: true,
    browser: true,
    dictation: true,
    tasks: true,
  };
}

export function mockContext(emit: Emit, current: () => ContextSettings) {
  const privateSafari = param('fda') === '0';
  let items: KnownEntry[] = [];
  const removed = new Set<string>();
  let scanning = false;
  let lastScan: string | undefined;
  let notes: ContextNote[] = [];

  const status = (): ContextStatus => {
    const counts = { person: 0, app: 0, site: 0, place: 0, word: 0, total: 0 };
    for (const i of items) {
      counts[i.kind] += 1;
      counts.total += 1;
    }
    const s = current();
    return { allowed: s.allowed, asked: s.asked, scanning, lastScan, counts, notes };
  };
  const send = () => emit('context-status', status());

  const fill = () => {
    const s = current();
    const now = new Date().toISOString();
    items = SAMPLE.filter(([kind, name, source]) => s[ON[source]] && !removed.has(`${kind}:${name.toLowerCase()}`))
      .filter(([, , source]) => !(privateSafari && source === 'browser'))
      .map(([kind, name, source, uses, detail, app], n) => ({ id: `k${n}`, kind, name, source, uses, detail, app, firstSeen: now, lastSeen: now }));
    // Learned while dictating, even when Safari's history is private.
    if (privateSafari && s.dictation) {
      items.push({ id: 'k-learned', kind: 'site', name: 'DeltaMath', source: 'dictation', uses: 6, detail: 'https://www.deltamath.com', app: 'Safari', firstSeen: now, lastSeen: now });
    }
    notes =
      privateSafari && s.browser
        ? [{ source: 'browser', text: "Safari's history is private to apps with Full Disk Access, so its sites were not read.", fix: 'full-disk' }]
        : [];
  };
  if (current().allowed) {
    fill();
    lastScan = new Date(Date.now() - 3 * 3_600_000).toISOString();
  }

  const scan = async () => {
    if (!current().allowed || scanning) return;
    scanning = true;
    send();
    await wait(1600);
    if (current().allowed) {
      fill();
      lastScan = new Date().toISOString();
    }
    scanning = false;
    send();
  };

  const settingsChanged = (prev: ContextSettings, next: ContextSettings) => {
    if (prev.allowed && !next.allowed) {
      items = [];
      notes = [];
      lastScan = undefined;
      removed.clear();
      send();
      return;
    }
    if (!next.allowed) return send();
    if (!prev.allowed) return void scan();
    let rescan = false;
    for (const source of Object.keys(ON) as ContextSource[]) {
      const key = ON[source];
      if (prev[key] && !next[key]) {
        items = items.filter((i) => i.source !== source);
        notes = notes.filter((n) => n.source !== source);
      }
      if (!prev[key] && next[key]) rescan = true;
    }
    send();
    if (rescan) void scan();
  };

  const api = {
    async status() {
      return status();
    },
    async scan() {
      void scan();
      await wait(30);
      return status();
    },
    async list(q: KnownQuery): Promise<KnownPage> {
      await wait(60);
      const needle = (q.query ?? '').trim().toLowerCase();
      const matching = items
        .filter((i) => !q.kind || i.kind === q.kind)
        .filter((i) => !needle || `${i.name} ${i.detail ?? ''} ${i.app ?? ''}`.toLowerCase().includes(needle))
        .sort((a, b) => b.uses - a.uses || a.name.localeCompare(b.name));
      return { items: matching.slice(q.offset, q.offset + q.limit), total: matching.length };
    },
    async remove(id: string) {
      const entry = items.find((i) => i.id === id) ?? null;
      if (entry) {
        items = items.filter((i) => i.id !== id);
        removed.add(`${entry.kind}:${entry.name.toLowerCase()}`);
        send();
      }
      return entry;
    },
    async restore(entry: KnownEntry) {
      removed.delete(`${entry.kind}:${entry.name.toLowerCase()}`);
      if (!items.some((i) => i.id === entry.id)) items.push(entry);
      send();
    },
    async openPrivacy() {
      await wait(100);
    },
  };

  return { api, settingsChanged };
}
