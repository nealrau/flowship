/*
 * Settings and browser mock for updates (idea 15; docs/flow-upgrade/contracts.md). Owner: builder-updates.
 * Settings mirror src-tauri/src/settings/updates.rs (camelCase JSON, same defaults).
 * The channel stays in Settings.updateChannel; the commands stay in bridge.updates
 * (types.ts, tauri.ts). This file also holds the TypeScript twin of the version
 * rules in crates/flowship-core/src/update.rs, so the browser preview behaves like
 * the app: Stable never offers a dev build, Dev takes anything newer, and going
 * from Dev back to Stable offers the newest stable build even when its number is lower.
 */
import type { Bridge, UpdateChannel, UpdateStatus } from '../types';

// eslint-disable-next-line @typescript-eslint/no-empty-object-type
export interface UpdateSettings {}

export const updateDefaults: UpdateSettings = {};

/* ---------- Version rules (twin of flowship_core::update) ---------- */

export interface Version {
  major: number;
  minor: number;
  patch: number;
  pre: string[];
}

export function parseVersion(text: string): Version | null {
  const match = /^v?(\d+)\.(\d+)\.(\d+)(?:-([0-9A-Za-z.-]+))?(?:\+.*)?$/.exec(text.trim());
  if (!match) return null;
  return { major: Number(match[1]), minor: Number(match[2]), patch: Number(match[3]), pre: match[4] ? match[4].split('.') : [] };
}

/** SemVer precedence: a prerelease sorts before its release, numeric identifiers compare as numbers. */
export function compareVersions(a: Version, b: Version): number {
  for (const key of ['major', 'minor', 'patch'] as const) {
    if (a[key] !== b[key]) return a[key] < b[key] ? -1 : 1;
  }
  if (a.pre.length === 0 && b.pre.length === 0) return 0;
  if (a.pre.length === 0) return 1;
  if (b.pre.length === 0) return -1;
  for (let i = 0; i < Math.min(a.pre.length, b.pre.length); i++) {
    const x = a.pre[i] as string;
    const y = b.pre[i] as string;
    const xn = /^\d+$/.test(x);
    const yn = /^\d+$/.test(y);
    if (xn && yn && Number(x) !== Number(y)) return Number(x) < Number(y) ? -1 : 1;
    if (xn !== yn) return xn ? -1 : 1;
    if (!xn && !yn && x !== y) return x < y ? -1 : 1;
  }
  return Math.sign(a.pre.length - b.pre.length);
}

/** Should someone running `current` on `channel` be offered `remote`? */
export function shouldOffer(current: string, remote: string, channel: UpdateChannel): boolean {
  const cur = parseVersion(current);
  const rem = parseVersion(remote);
  if (!cur || !rem) return false;
  const order = compareVersions(cur, rem);
  if (order === 0) return false;
  if (channel === 'dev') return order < 0;
  if (rem.pre.length > 0) return false;
  // Back to Stable from a dev build: the newest stable build, even when its number is lower.
  if (cur.pre.length > 0) return true;
  return order < 0;
}

/** True when installing `remote` would put someone on a lower version than they run now. */
export function isDowngrade(current: string, remote: string): boolean {
  const cur = parseVersion(current);
  const rem = parseVersion(remote);
  return !!cur && !!rem && compareVersions(rem, cur) < 0;
}

/* ---------- Browser mock ---------- */

/** What the pretend release server holds. */
export const MOCK_RELEASES = {
  stable: { version: '0.1.3', notes: 'Faster cleanup, better names from context, and fixes.' },
  dev: { version: '0.2.0-dev.14', notes: 'Unstable build from the dev branch.' },
} as const;

type UpdatesApi = Bridge['updates'] & {
  /** The channel setting changed: forget what was downloaded and check again. */
  channelChanged(): Promise<void>;
};

const wait = (ms: number) => new Promise<void>((resolve) => setTimeout(resolve, ms));

/**
 * Pretends to be the updater. `publish` sends each status to the windows (the 'update' event);
 * `channel` reads the setting. Nothing here touches the network.
 */
export function updatesMock(publish: (status: UpdateStatus) => void, channel: () => UpdateChannel, startVersion = '0.1.2'): UpdatesApi {
  let status: UpdateStatus = { state: 'idle', channel: channel(), currentVersion: startVersion };
  let generation = 0;

  const set = (next: UpdateStatus) => {
    status = next;
    publish(status);
  };

  async function check(): Promise<UpdateStatus> {
    const mine = ++generation;
    const chosen = channel();
    set({ ...status, state: 'checking', channel: chosen, message: undefined });
    await wait(600);
    if (mine !== generation) return status;
    // Dev reads its own manifest and the stable one, and takes the newest offer.
    const candidates = chosen === 'dev' ? [MOCK_RELEASES.dev, MOCK_RELEASES.stable] : [MOCK_RELEASES.stable];
    const offers = candidates.filter((c) => shouldOffer(status.currentVersion, c.version, chosen));
    offers.sort((a, b) => compareVersions(parseVersion(b.version) as Version, parseVersion(a.version) as Version));
    const offer = offers[0];
    if (!offer) {
      set({ state: 'up-to-date', channel: chosen, currentVersion: status.currentVersion, lastCheckedAt: Date.now() });
      return status;
    }
    set({ ...status, state: 'downloading', version: offer.version, notes: undefined, progress: 0, lastCheckedAt: Date.now() });
    for (let p = 0.2; p <= 1.0001; p += 0.2) {
      await wait(200);
      if (mine !== generation) return status;
      set({ ...status, state: 'downloading', version: offer.version, progress: Math.min(1, p) });
    }
    set({ ...status, state: 'ready', version: offer.version, notes: offer.notes, progress: 1 });
    return status;
  }

  return {
    async status() {
      return status;
    },
    check,
    async installAndRelaunch() {
      generation++;
      // A relaunch starts a fresh app that is the new version.
      set({ state: 'idle', channel: channel(), currentVersion: status.version ?? status.currentVersion });
    },
    async networkBack() {
      if (status.state === 'idle' || status.state === 'error') await check();
    },
    async dismissNotice() {
      if (status.rolledBack) set({ ...status, rolledBack: undefined });
    },
    async channelChanged() {
      generation++;
      set({ state: 'idle', channel: channel(), currentVersion: status.currentVersion, lastCheckedAt: status.lastCheckedAt });
      await check();
    },
  };
}
