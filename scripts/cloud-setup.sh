#!/bin/sh
# Puts the cloud service's settings into its Vercel project (production),
# without showing a secret. Run it on this Mac, where the Vercel CLI is signed in:
#   sh scripts/cloud-setup.sh
#
# What it sets:
#   plain values   PUBLIC_URL, SITE_URL, ALLOWED_ORIGINS, GOOGLE_CLIENT_ID,
#                  SUPABASE_URL, SUPABASE_PUBLISHABLE_KEY, TRUST_PROXY, NODEJS_HELPERS
#   secrets        SESSION_SECRET      made here, once (it protects sessions and
#                                      account ids, so it is never replaced)
#                  FLOWSHIP_DB_TOKEN   made here, once; only its SHA-256 is
#                                      printed, to register it in the database
#                  GOOGLE_CLIENT_SECRET  taken from .env (scripts/google-client-secret.sh)
# Secrets go to Vercel as "sensitive" values: they cannot be read back there.
# Stripe and the model provider's key are not set here: scripts/go-live.sh does
# that with the owner. Safe to run again: what is set already is left alone
# (plain values are written again; secrets made here are kept).
#   --new-db-token   makes a new database token (register its hash, then remove the old one)
# It never prints a secret.
set -u
ROOT="$(cd "$(dirname "$0")/.." && pwd)"
DIR="$ROOT/services/cloud"
SCOPE="veramast"
PROJECT="flowship-cloud"
PUBLIC_URL="https://api.flowship.figmentimaginative.com"
SITE_URL="https://flowship.figmentimaginative.com"
NEW_DB_TOKEN=0
[ "${1:-}" = "--new-db-token" ] && NEW_DB_TOKEN=1

fail() { echo "$1" >&2; exit 1; }
command -v vercel >/dev/null 2>&1 || fail "The Vercel CLI is not installed (vercel)."
vercel whoami >/dev/null 2>&1 || fail "The Vercel CLI is not signed in. Run: vercel login"
[ -f "$ROOT/.env" ] || fail "There is no .env (the Google client id and secret come from it)."
[ -f "$ROOT/.env.cloud-test" ] || fail "There is no .env.cloud-test (the database address and its public key come from it)."

# value_of FILE NAME: the value of NAME in FILE (not printed by this script).
value_of() { sed -n "s/^$2=//p" "$1" | head -1; }

if [ ! -f "$DIR/.vercel/project.json" ]; then
  (cd "$DIR" && vercel link --yes --project "$PROJECT" --scope "$SCOPE" >/dev/null 2>&1) || fail "Could not link services/cloud to the Vercel project $PROJECT."
  echo "Linked services/cloud to the Vercel project $PROJECT."
fi

EXISTING="$(cd "$DIR" && vercel env ls production --scope "$SCOPE" 2>/dev/null)"
has() { printf '%s\n' "$EXISTING" | grep -Eq "^[[:space:]]*$1[[:space:]]"; }

# put NAME KIND: sends the environment variable VALUE as NAME. KIND is plain or secret.
put() {
  name="$1"; kind="$2"
  if [ -z "${VALUE:-}" ]; then fail "$name has no value; nothing was sent for it."; fi
  if [ "$kind" = "secret" ]; then
    printf '%s' "$VALUE" | (cd "$DIR" && vercel env add "$name" production --sensitive --force --scope "$SCOPE" >/dev/null 2>&1) || fail "Vercel did not take $name."
    echo "set  $name (secret, not shown)"
  else
    printf '%s' "$VALUE" | (cd "$DIR" && vercel env add "$name" production --force --scope "$SCOPE" >/dev/null 2>&1) || fail "Vercel did not take $name."
    echo "set  $name"
  fi
}

VALUE="$PUBLIC_URL" put PUBLIC_URL plain
VALUE="$SITE_URL" put SITE_URL plain
VALUE="$SITE_URL" put ALLOWED_ORIGINS plain
VALUE="1" put TRUST_PROXY plain
VALUE="0" put NODEJS_HELPERS plain
VALUE="$(value_of "$ROOT/.env" GOOGLE_CLIENT_ID)" put GOOGLE_CLIENT_ID plain
VALUE="$(value_of "$ROOT/.env.cloud-test" SUPABASE_URL)" put SUPABASE_URL plain
VALUE="$(value_of "$ROOT/.env.cloud-test" SUPABASE_PUBLISHABLE_KEY)" put SUPABASE_PUBLISHABLE_KEY plain
VALUE="$(value_of "$ROOT/.env" GOOGLE_CLIENT_SECRET)" put GOOGLE_CLIENT_SECRET secret

if has SESSION_SECRET; then
  echo "kept SESSION_SECRET (it protects sessions and account ids, so it is never replaced)"
else
  VALUE="$(openssl rand -base64 48 | tr -d '\n')" put SESSION_SECRET secret
fi

if has FLOWSHIP_DB_TOKEN && [ "$NEW_DB_TOKEN" -eq 0 ]; then
  echo "kept FLOWSHIP_DB_TOKEN (run with --new-db-token to replace it)"
else
  TOKEN="$(openssl rand -hex 32)"
  VALUE="$TOKEN" put FLOWSHIP_DB_TOKEN secret
  printf 'Register this in the database (flowship.service_tokens.hash), label "vercel production": '
  printf '%s' "$TOKEN" | shasum -a 256 | cut -d' ' -f1
  TOKEN=""
fi
echo "Done. Settings take effect at the next deployment."
