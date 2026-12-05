// Chooses the service's storage: the remote store (the database's one door,
// db-remote.mjs) when SUPABASE_URL, SUPABASE_PUBLISHABLE_KEY and
// FLOWSHIP_DB_TOKEN are set, otherwise the SQLite file (db.mjs). Both give the
// same methods, every one awaited. Each is loaded only when chosen, so a
// service on Vercel never loads node:sqlite.

/** The sentence for a 403 from the door: the token's role may not run that op (flowship.role_ops). */
export const NOT_ALLOWED = 'This token may not do that.';

/** A storage call that failed. `status` is the HTTP status, 0 when nothing answered. Names the op, never the arguments. */
export class StorageError extends Error {
  constructor(op, status, code) {
    super(status === 403 ? `${NOT_ALLOWED} (storage ${op})` : `storage ${op} failed (${status || 'no answer'}${code ? `, ${code}` : ''})`);
    this.op = op;
    this.status = status;
    this.code = code ?? null;
  }
}

/** A unique value exists already (a second account for the same subject). */
export class StorageConflict extends StorageError {
  constructor(op) {
    super(op, 409, '23505');
  }
}

/** The store for `config` (config.mjs, loadConfig). A failed remote call throws a StorageError, which the caller logs. */
export async function openStore(config, { fetch: fetchImpl = fetch } = {}) {
  if (config.storage.remote) {
    const { remoteStore } = await import('./db-remote.mjs');
    return remoteStore({ ...config.storage.remote, fetch: fetchImpl });
  }
  const { openDb, sqliteStore } = await import('./db.mjs');
  return sqliteStore(openDb(config.databasePath));
}
