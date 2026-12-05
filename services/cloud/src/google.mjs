// Sign in with Google: OpenID Connect authorization code flow with PKCE and
// state, and a full check of the ID token (signature against Google's keys,
// audience, issuer, expiry, issue time and nonce). No Google library: node:crypto.

import { createHash, createPublicKey, randomBytes, verify } from 'node:crypto';

export const b64url = (buf) => Buffer.from(buf).toString('base64url');
export const randomToken = (bytes = 32) => b64url(randomBytes(bytes));
export const sha256 = (text) => createHash('sha256').update(text).digest();
/** The S256 PKCE challenge of a verifier. */
export const challengeOf = (verifier) => b64url(sha256(verifier));

export class AuthError extends Error {
  constructor(message, code = 'sign_in_failed') {
    super(message);
    this.code = code;
  }
}

/** The address that starts Google's consent screen. */
export function authorizationUrl(google, { redirectUri, state, challenge, nonce }) {
  const url = new URL(google.authUrl);
  url.searchParams.set('client_id', google.clientId);
  url.searchParams.set('redirect_uri', redirectUri);
  url.searchParams.set('response_type', 'code');
  // openid and profile: both non-sensitive. profile gives the name (only to suggest a username, never stored)
  // and the picture address. Never email.
  url.searchParams.set('scope', 'openid profile');
  url.searchParams.set('state', state);
  url.searchParams.set('nonce', nonce);
  url.searchParams.set('code_challenge', challenge);
  url.searchParams.set('code_challenge_method', 'S256');
  url.searchParams.set('prompt', 'select_account');
  return url.toString();
}

/** Trades the authorization code (with the PKCE verifier) for tokens. */
export async function exchangeCode(google, { code, verifier, redirectUri }, fetchImpl = fetch) {
  const res = await fetchImpl(google.tokenUrl, {
    method: 'POST',
    signal: AbortSignal.timeout(20_000),
    headers: { 'content-type': 'application/x-www-form-urlencoded', accept: 'application/json' },
    body: new URLSearchParams({
      grant_type: 'authorization_code',
      code,
      code_verifier: verifier,
      redirect_uri: redirectUri,
      client_id: google.clientId,
      client_secret: google.clientSecret,
    }),
  });
  const body = await res.json().catch(() => ({}));
  if (!res.ok || typeof body.id_token !== 'string') throw new AuthError('Google did not accept the sign-in code.');
  return body;
}

/** Caches Google's signing keys by key id, refetching once for an unknown id. */
export function jwksCache(url, fetchImpl = fetch, now = () => Date.now()) {
  let keys = new Map();
  let fetchedAt = 0;
  const load = async () => {
    const res = await fetchImpl(url, { headers: { accept: 'application/json' }, signal: AbortSignal.timeout(20_000) });
    if (!res.ok) throw new AuthError('Could not load Google’s signing keys.');
    const body = await res.json();
    keys = new Map((body.keys ?? []).filter((k) => k.kty === 'RSA' && k.kid).map((k) => [k.kid, createPublicKey({ key: k, format: 'jwk' })]));
    fetchedAt = now();
  };
  return async (kid) => {
    if (!keys.has(kid) || now() - fetchedAt > 6 * 3600_000) await load();
    const key = keys.get(kid);
    if (!key) throw new AuthError('The sign-in token was signed with an unknown key.');
    return key;
  };
}

/**
 * Verifies an ID token and returns its claims. Checks: RS256 signature with a
 * current Google key, `iss` is Google, `aud` is this client, not expired, not
 * issued in the future, and the nonce matches the one this sign-in sent.
 */
export async function verifyIdToken(idToken, { clientId, issuers, keyFor, nonce, now = Date.now(), skewSeconds = 60 }) {
  const parts = String(idToken).split('.');
  if (parts.length !== 3) throw new AuthError('The sign-in token is malformed.');
  let header;
  let claims;
  try {
    header = JSON.parse(Buffer.from(parts[0], 'base64url').toString('utf8'));
    claims = JSON.parse(Buffer.from(parts[1], 'base64url').toString('utf8'));
  } catch {
    throw new AuthError('The sign-in token is malformed.');
  }
  if (header.alg !== 'RS256' || typeof header.kid !== 'string') throw new AuthError('The sign-in token uses an unexpected signature.');
  const key = await keyFor(header.kid);
  const ok = verify('RSA-SHA256', Buffer.from(`${parts[0]}.${parts[1]}`), key, Buffer.from(parts[2], 'base64url'));
  if (!ok) throw new AuthError('The sign-in token signature is not valid.');
  const t = Math.floor(now / 1000);
  if (!issuers.includes(claims.iss)) throw new AuthError('The sign-in token is not from Google.');
  const aud = Array.isArray(claims.aud) ? claims.aud : [claims.aud];
  if (!aud.includes(clientId)) throw new AuthError('The sign-in token is for another app.');
  if (aud.length > 1 && claims.azp !== clientId) throw new AuthError('The sign-in token is for another app.');
  if (typeof claims.exp !== 'number' || claims.exp + skewSeconds < t) throw new AuthError('The sign-in token has expired.');
  if (typeof claims.iat !== 'number' || claims.iat - skewSeconds > t) throw new AuthError('The sign-in token is not valid yet.');
  if (nonce !== undefined && claims.nonce !== nonce) throw new AuthError('The sign-in token does not match this sign-in.');
  if (typeof claims.sub !== 'string' || !claims.sub) throw new AuthError('The sign-in token has no account id.');
  return claims;
}
