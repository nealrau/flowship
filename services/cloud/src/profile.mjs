// The profile of an account: the username the person chose and the address of
// their Google profile picture. Never the email and never the name: the Google
// name only suggests the first username and is then forgotten. The picture's
// bytes are fetched from Google when shown and never stored.

/** 3 to 20 characters: a to z, 0 to 9 and underscore. */
export const USERNAME_RULE = /^[a-z0-9_]{3,20}$/;

/** Names no one may take: they would read as FlowShip speaking. */
export const RESERVED = new Set([
  'admin',
  'administrator',
  'api',
  'billing',
  'flow',
  'flowship',
  'help',
  'moderator',
  'official',
  'owner',
  'premium',
  'root',
  'security',
  'staff',
  'support',
  'system',
  'team',
]);

export const USERNAME_SENTENCES = {
  shape: 'Use 3 to 20 letters, digits or underscores.',
  reserved: 'That name is reserved. Try another.',
  taken: 'That name is taken. Try another.',
};

/** The username as stored (lower case, no leading @), or null when the text is not one. */
export function normalUsername(text) {
  if (typeof text !== 'string') return null;
  const name = text.trim().replace(/^@/, '').toLowerCase();
  return USERNAME_RULE.test(name) ? name : null;
}

/** Null when `name` (already normal) may be used; otherwise the reason ('reserved'). */
export function refusedUsername(name) {
  if (RESERVED.has(name) || name.startsWith('flowship')) return 'reserved';
  return null;
}

/**
 * The first username to try, from the Google name: letters and digits only,
 * accents dropped, at most 15 characters, so digits can still be added.
 * 'user' when the name gives nothing usable.
 */
export function suggestionFrom(googleName) {
  const base = String(googleName ?? '')
    .normalize('NFKD')
    .replace(/[̀-ͯ]/g, '')
    .toLowerCase()
    .replace(/[^a-z0-9]/g, '')
    .slice(0, 15);
  if (base.length < 3 || refusedUsername(base)) return 'user';
  return base;
}

/** The names to try in order: the base, then the base with digits added (more digits as it goes). */
export function candidates(base, random = Math.random) {
  const out = [base];
  for (let digits = 1; digits <= 5; digits++) {
    for (let i = 0; i < 2; i++) out.push(`${base}${Math.floor(random() * 10 ** digits)}`.slice(0, 20));
  }
  return out.filter((n) => USERNAME_RULE.test(n) && !refusedUsername(n));
}

/** True when `address` is an https address on googleusercontent.com (no user, no password, the default port). */
export function isGooglePhoto(address) {
  if (typeof address !== 'string' || address.length > 2048) return false;
  let u;
  try {
    u = new URL(address);
  } catch {
    return false;
  }
  if (u.protocol !== 'https:' || u.username || u.password || (u.port && u.port !== '443')) return false;
  const host = u.hostname.toLowerCase();
  return host === 'googleusercontent.com' || host.endsWith('.googleusercontent.com');
}

/** The picture claim when it is a Google photo address; anything else is dropped. */
export const keptPicture = (picture) => (isGooglePhoto(picture) ? new URL(picture).toString() : null);

/** The largest photo the service passes on. */
export const PHOTO_MAX_BYTES = 256 * 1024;
/** How long the photo fetch may take. */
export const PHOTO_TIMEOUT_MS = 5_000;
const IMAGE_TYPES = /^image\/(png|jpeg|webp|gif)$/;

/**
 * Fetches a Google profile photo: https on googleusercontent.com only, a
 * redirect followed only to another such address (at most two), an image
 * content type, at most PHOTO_MAX_BYTES, within PHOTO_TIMEOUT_MS. Returns
 * {type, bytes} or null. Nothing is kept.
 */
export async function fetchPhoto(address, fetchImpl = fetch) {
  let url = address;
  const signal = AbortSignal.timeout(PHOTO_TIMEOUT_MS);
  try {
    for (let hop = 0; hop < 3; hop++) {
      if (!isGooglePhoto(url)) return null;
      const res = await fetchImpl(url, { redirect: 'manual', signal, headers: { accept: 'image/png, image/jpeg, image/webp, image/gif' } });
      if (res.status >= 300 && res.status < 400) {
        const next = res.headers.get('location');
        await res.body?.cancel().catch(() => {});
        if (!next) return null;
        url = new URL(next, url).toString();
        continue;
      }
      if (res.status !== 200) {
        await res.body?.cancel().catch(() => {});
        return null;
      }
      const type = String(res.headers.get('content-type') ?? '').split(';')[0].trim().toLowerCase();
      const declared = Number(res.headers.get('content-length') ?? 0);
      if (!IMAGE_TYPES.test(type) || declared > PHOTO_MAX_BYTES) {
        await res.body?.cancel().catch(() => {});
        return null;
      }
      const chunks = [];
      let size = 0;
      for await (const chunk of res.body ?? []) {
        size += chunk.length;
        if (size > PHOTO_MAX_BYTES) return null;
        chunks.push(chunk);
      }
      return size ? { type, bytes: Buffer.concat(chunks.map((c) => Buffer.from(c))) } : null;
    }
    return null;
  } catch {
    return null;
  }
}
