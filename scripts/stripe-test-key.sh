#!/bin/sh
# Saves a Stripe TEST secret key from the clipboard into .env, without showing it.
# Test mode only: it refuses a live key. A live key never goes into .env; it goes
# straight into the host's secret settings (docs/flow-upgrade/owner-steps-paid.md, Going live).
#
# Why: a key must never be typed into a chat, a commit or a log. Copy the key
# in the Stripe dashboard (test mode, Developers, API keys, Secret key), then run:
#   sh scripts/stripe-test-key.sh
#
# What it does:
#   1. Reads the clipboard. If no test key (sk_test_ or rk_test_) is there
#      yet, it waits up to five minutes for you to copy one, so you can run
#      this first and copy the key second. A live key is refused and nothing
#      is written.
#   2. Writes STRIPE_SECRET_KEY into .env (made from .env.example if missing,
#      readable only by you). .env is never committed.
#   3. Sets a random SESSION_SECRET in .env if there is none yet, and a random
#      local STRIPE_WEBHOOK_SECRET (whsec_local_...) if there is none, for
#      services/cloud/scripts/forward-events.mjs.
#   4. Clears the clipboard.
#   5. Runs the Stripe test-mode check (check 8.7) and saves the price id it prints.
#      Pass --no-check to skip this step.
# It never prints the key, nor any command's raw output: the check's own
# PASS and FAIL lines are shown, and its full output goes to a file only you
# can read, removed when this ends unless you pass --keep-log.
# Ctrl+C stops it at once, also while it waits; nothing is saved then.
set -u
ROOT="$(cd "$(dirname "$0")/.." && pwd)"
ENV_FILE="$ROOT/.env"
RUN_CHECK=1
KEEP_LOG=0
for arg in "$@"; do
  case "$arg" in
    --no-check) RUN_CHECK=0 ;;
    --keep-log) KEEP_LOG=1 ;;
    *) echo "Unknown argument: $arg (--no-check, --keep-log)." >&2; exit 2 ;;
  esac
done
WORK=""
cleanup() {
  KEY=""
  if [ -n "$WORK" ]; then
    if [ "$KEEP_LOG" -eq 1 ] && [ -s "$WORK/check.log" ]; then
      KEPT="$(mktemp -d)"
      mv "$WORK/check.log" "$KEPT/check.log"
      echo "The check's full output is kept in $KEPT/check.log (only you can read it; delete it when done)."
    fi
    rm -rf "$WORK"
  fi
}
trap cleanup EXIT
trap 'exit 130' INT TERM

if ! command -v pbpaste >/dev/null 2>&1; then
  echo "This script reads the Mac clipboard (pbpaste), which is not available here." >&2
  exit 2
fi

# The key may not be on the clipboard yet (most often because this command
# itself was just copied and pasted). So the order does not matter: this waits
# until a test key is copied, and picks it up by itself.
WAIT_SECONDS="${FLOWSHIP_KEY_WAIT:-300}"
waited=0
told=""
while :; do
  KEY="$(pbpaste 2>/dev/null | tr -d '[:space:]')"
  state="none"
  case "$KEY" in
    sk_live_*|rk_live_*)
      printf '' | pbcopy
      echo "Refused: the clipboard holds a LIVE Stripe key. Nothing was saved and the clipboard is cleared." >&2
      echo "Switch the Stripe dashboard to Test mode (or a sandbox) and copy the Secret key there. It starts with sk_test_." >&2
      exit 1 ;;
    sk_test_*|rk_test_*)
      if printf '%s' "$KEY" | grep -Eq '^[sr]k_test_[A-Za-z0-9]{16,}$'; then break; fi
      state="partial" ;;
    pk_test_*|pk_live_*) state="publishable" ;;
  esac
  if [ "$state" != "$told" ]; then
    case "$state" in
      publishable) echo "That is the Publishable key (it starts with pk_). Copy the Secret key instead: the row below it, Reveal test key, then click the key. Waiting for it." ;;
      partial) echo "That starts like a test key but is not a whole one. In Stripe click Reveal test key first, then click the key itself. Waiting for it." ;;
      none) echo "Waiting for the key. In Stripe (test mode, Developers, API keys): click Reveal test key, then click the key to copy it. It is picked up here by itself. Ctrl+C stops." ;;
    esac
    told="$state"
  fi
  if [ "$waited" -ge "$WAIT_SECONDS" ]; then
    echo "No Stripe test key was copied within $WAIT_SECONDS seconds. Nothing was saved. Run this again, then copy the key." >&2
    exit 1
  fi
  sleep 1
  waited=$((waited + 1))
done
# A short sound says the key was picked up (the window may not be in view).
( afplay /System/Library/Sounds/Glass.aiff >/dev/null 2>&1 & ) 2>/dev/null

umask 077
if [ ! -f "$ENV_FILE" ]; then
  cp "$ROOT/.env.example" "$ENV_FILE"
fi
chmod 600 "$ENV_FILE"

# set_value NAME: replaces the line NAME=... in .env (or adds it). The value comes
# from the environment variable VALUE, so it never appears on a command line.
set_value() {
  VALUE="$2" awk -v name="$1" '
    BEGIN { value = ENVIRON["VALUE"]; done = 0 }
    index($0, name "=") == 1 { print name "=" value; done = 1; next }
    { print }
    END { if (!done) print name "=" value }
  ' "$ENV_FILE" > "$ENV_FILE.tmp" && mv "$ENV_FILE.tmp" "$ENV_FILE"
}

set_value STRIPE_SECRET_KEY "$KEY"
if ! grep -Eq '^SESSION_SECRET=.{24,}' "$ENV_FILE"; then
  set_value SESSION_SECRET "$(openssl rand -base64 48 | tr -d '\n')"
  echo "Made a random SESSION_SECRET in .env."
fi
# A local webhook signing secret, shared by the service and the event forwarder
# (services/cloud/scripts/forward-events.mjs) when the Stripe CLI is not installed.
# Never printed. A secret from `stripe listen` or the dashboard, if set, stays.
if ! grep -Eq '^STRIPE_WEBHOOK_SECRET=.+' "$ENV_FILE"; then
  set_value STRIPE_WEBHOOK_SECRET "whsec_local_$(openssl rand -hex 24)"
  echo "Made a random local STRIPE_WEBHOOK_SECRET in .env (for the event forwarder)."
fi
KEY=""
printf '' | pbcopy
echo "Saved the Stripe test key in .env (not shown). The clipboard is cleared."

if [ "$RUN_CHECK" -eq 0 ]; then
  echo "Skipped the test-mode check. Run it with: node --env-file=.env services/cloud/scripts/stripe-test-mode.mjs"
  exit 0
fi

echo "Running the Stripe test-mode check (about a minute). No real money moves in test mode."
WORK="$(mktemp -d)"
chmod 700 "$WORK"
( cd "$ROOT" && node --env-file=.env services/cloud/scripts/stripe-test-mode.mjs ) >"$WORK/check.log" 2>&1
CODE=$?
# Only the check's own result lines, never its raw output.
grep -E '^(PASS|FAIL)  |^Stripe test mode: ' "$WORK/check.log"
PRICE="$(sed -n 's/.*STRIPE_PRICE_ID=\(price_[A-Za-z0-9]*\).*/\1/p' "$WORK/check.log" | head -1)"
if [ -n "$PRICE" ]; then
  set_value STRIPE_PRICE_ID "$PRICE"
  echo "Saved STRIPE_PRICE_ID in .env."
fi
if [ "$CODE" -eq 0 ]; then
  echo "The Stripe test-mode check passed."
else
  echo "The Stripe test-mode check did not pass (exit $CODE). The FAIL lines above say which step failed; run again with --keep-log to keep its full output in a file only you can read."
fi
exit "$CODE"
