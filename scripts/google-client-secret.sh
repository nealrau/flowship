#!/bin/sh
# Saves the Google sign-in client's secret from the clipboard into .env, without showing it.
#
# Why: a secret must never be typed into a chat, a commit or a log. In the
# Google Cloud console (Google Auth Platform, Clients, the client's page), press
# the copy button beside "Client secret", then run:
#   sh scripts/google-client-secret.sh [--id <client id>]
#
# What it does:
#   1. Reads the clipboard and refuses anything that does not look like a
#      Google client secret (it starts with GOCSPX-). Nothing else is written.
#   2. Writes GOOGLE_CLIENT_SECRET into .env (made from .env.example if
#      missing, readable only by you). .env is never committed.
#   3. With --id, also writes GOOGLE_CLIENT_ID (the client id is public: it is
#      part of every sign-in address).
#   4. Sets a random SESSION_SECRET in .env if there is none yet.
#   5. Clears the clipboard.
# It never prints the secret.
set -u
ROOT="$(cd "$(dirname "$0")/.." && pwd)"
ENV_FILE="$ROOT/.env"
CLIENT_ID=""
while [ $# -gt 0 ]; do
  case "$1" in
    --id) CLIENT_ID="${2:-}"; shift 2 ;;
    *) echo "unknown argument: $1" >&2; exit 2 ;;
  esac
done

if ! command -v pbpaste >/dev/null 2>&1; then
  echo "This script reads the Mac clipboard (pbpaste), which is not available here." >&2
  exit 2
fi
if [ -n "$CLIENT_ID" ] && ! printf '%s' "$CLIENT_ID" | grep -Eq '^[0-9]+-[a-z0-9]+\.apps\.googleusercontent\.com$'; then
  echo "That does not look like a Google client id (it ends with .apps.googleusercontent.com). Nothing was saved." >&2
  exit 1
fi

SECRET="$(pbpaste 2>/dev/null | tr -d '[:space:]')"
if ! printf '%s' "$SECRET" | grep -Eq '^GOCSPX-[A-Za-z0-9_-]{20,}$'; then
  echo "The clipboard does not hold a Google client secret (it starts with GOCSPX-). Nothing was saved." >&2
  echo "In the Google Cloud console press the copy button beside Client secret, then run this again." >&2
  exit 1
fi

umask 077
if [ ! -f "$ENV_FILE" ]; then
  cp "$ROOT/.env.example" "$ENV_FILE"
fi
chmod 600 "$ENV_FILE"

# set_value NAME VALUE: replaces the line NAME=... in .env (or adds it). The value
# goes through the environment, so it never appears on a command line.
set_value() {
  VALUE="$2" awk -v name="$1" '
    BEGIN { value = ENVIRON["VALUE"]; done = 0 }
    index($0, name "=") == 1 { print name "=" value; done = 1; next }
    { print }
    END { if (!done) print name "=" value }
  ' "$ENV_FILE" > "$ENV_FILE.tmp" && mv "$ENV_FILE.tmp" "$ENV_FILE"
}

set_value GOOGLE_CLIENT_SECRET "$SECRET"
SECRET=""
printf '' | pbcopy
echo "Saved the Google client secret in .env (not shown). The clipboard is cleared."
if [ -n "$CLIENT_ID" ]; then
  set_value GOOGLE_CLIENT_ID "$CLIENT_ID"
  echo "Saved the Google client id in .env."
fi
if ! grep -Eq '^SESSION_SECRET=.{24,}' "$ENV_FILE"; then
  set_value SESSION_SECRET "$(openssl rand -base64 48 | tr -d '\n')"
  echo "Made a random SESSION_SECRET in .env."
fi
