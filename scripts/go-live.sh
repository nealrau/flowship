#!/bin/sh
# Takes FlowShip Premium live on Vercel, from the owner's Mac. Run it yourself:
#   sh scripts/go-live.sh
# It is the one place a live Stripe key is used on this Mac (lead decision
# L35): the key lives only in this script's memory and in the one setup
# process it starts, never in a file, a command line or the output.
#
# What it does, in order (each step can be run again; a step that is done
# says so and goes on). It stops when the Vercel project has a Git repository
# connected (a push would deploy half-set settings). Steps 1 to 3 gather and
# check everything; nothing is sent to Vercel before step 4.
#   1. Waits for a Stripe restricted LIVE key on the clipboard (rk_live_ only).
#   2. Runs the setup command (services/cloud/scripts/stripe-live-setup.mjs)
#      with the key only in that process's environment, and its one question.
#      It makes the product, the $12.00 price, the portal configuration and
#      the webhook endpoint (its signing secret goes to a file that is read and
#      deleted), and never a customer, a subscription or a charge. When the
#      endpoint existed already, it waits for its signing secret (whsec_) on the
#      clipboard instead, since Stripe shows it only when it makes one.
#   3. Waits for the three model providers' keys on the clipboard, one after
#      another: OpenRouter (sk-or-v1-...), Anthropic (sk-ant-...) and OpenAI
#      (sk-...). A key Vercel has already is skipped; a key of another kind is
#      not taken. Premium spreads its use between the three.
#   4. Sends the settings to the project's production settings, the values on
#      stdin: NODEJS_HELPERS=0 when missing, STRIPE_PRICE_ID,
#      STRIPE_PORTAL_CONFIGURATION, STRIPE_WEBHOOK_SECRET, OPENROUTER_KEY,
#      ANTHROPIC_KEY and OPENAI_KEY (sensitive), then STRIPE_SECRET_KEY
#      (sensitive) and STRIPE_LIVE=yes last.
#      If a send fails it says which settings are in place, and nothing is live.
#   5. Deploys at once with scripts/cloud-deploy.sh (with a copy of the
#      repository's brand.json).
#   6. Reads the service's health address and says whether Premium is open.
# Before copying a key, turn off Universal Clipboard (Handoff) and any
# clipboard-history app: the clipboard is the one place it cannot protect.
# It needs the Vercel CLI, signed in to the team below (vercel login).
# Ctrl+C stops it at once, at any step; nothing more is sent.
# It never prints a command's raw output (the Vercel CLI could echo a value):
# it says what failed and the exit code, and keeps the raw output in a file
# only you can read, removed when it ends unless you pass --keep-log.
set -u
umask 077
KEEP_LOG=0
for arg in "$@"; do
  case "$arg" in
    --keep-log) KEEP_LOG=1 ;;
    *) echo "Unknown argument: $arg (the only one is --keep-log)." >&2; exit 2 ;;
  esac
done

VERCEL_SCOPE="veramast"
VERCEL_PROJECT="flowship-cloud"
PUBLIC_URL="https://api.flowship.figmentimaginative.com"
SITE_URL="https://flowship.figmentimaginative.com"

ROOT="$(cd "$(dirname "$0")/.." && pwd)"
CLOUD="$ROOT/services/cloud"
WAIT_SECONDS="${FLOWSHIP_KEY_WAIT:-300}"
# Every setting the service needs in production; step 7 names the ones Vercel lacks.
NEEDED="NODEJS_HELPERS SESSION_SECRET GOOGLE_CLIENT_ID GOOGLE_CLIENT_SECRET PUBLIC_URL SITE_URL ALLOWED_ORIGINS SUPABASE_URL SUPABASE_PUBLISHABLE_KEY FLOWSHIP_DB_TOKEN STRIPE_SECRET_KEY STRIPE_WEBHOOK_SECRET STRIPE_PRICE_ID STRIPE_PORTAL_CONFIGURATION STRIPE_LIVE OPENROUTER_KEY ANTHROPIC_KEY OPENAI_KEY"

KEY=""
SECRET=""
PROVIDER=""
OPENROUTER=""
ANTHROPIC=""
OPENAI=""
WORK="$(mktemp -d)"
chmod 700 "$WORK"
LOG="$WORK/go-live.log"
: >"$LOG"
# Whatever happens, the secret file and the keys in memory go; the raw log too, unless --keep-log.
cleanup() {
  KEY=""
  SECRET=""
  PROVIDER=""
  OPENROUTER=""
  ANTHROPIC=""
  OPENAI=""
  if [ "$KEEP_LOG" -eq 1 ] && [ -s "$LOG" ]; then
    KEPT="$(mktemp -d)"
    mv "$LOG" "$KEPT/go-live.log"
    echo "The commands' raw output is kept in $KEPT/go-live.log (only you can read it; delete it when done)." >&2
  fi
  rm -rf "$WORK"
}
# Ctrl+C (or a stop) ends the script at once: the exit runs the cleanup, and nothing after it runs.
trap cleanup EXIT
trap 'exit 130' INT TERM

for tool in pbpaste pbcopy vercel node curl; do
  if ! command -v "$tool" >/dev/null 2>&1; then
    echo "This needs $tool, which is not available here." >&2
    exit 2
  fi
done

# vercel_run ARGS...: runs the Vercel CLI for the team, in services/cloud. Its output goes to a file in the
# private work folder and to the raw log, never to the screen: on a failure only our own sentence is shown.
vercel_run() {
  ( cd "$CLOUD" && vercel "$@" --scope "$VERCEL_SCOPE" ) >"$WORK/vercel.out" 2>&1
  code=$?
  cat "$WORK/vercel.out" >>"$LOG"
  if [ "$code" -ne 0 ]; then
    echo "The Vercel CLI did not do it (vercel $1 $2, exit $code). Its output is not shown, since it could hold a value; run again with --keep-log to keep it in a file only you can read." >&2
  fi
  return "$code"
}

# The settings the production environment already has, by name (never by value).
have_settings() {
  vercel_run env ls production || return 1
  awk '{print $1}' "$WORK/vercel.out" | grep -E '^[A-Z][A-Z0-9_]+$' | sort -u >"$WORK/have"
}
has() { grep -qx "$1" "$WORK/have"; }
# OpenRouter's key also counts under its older name.
has_key() { has "$1" || { [ "$1" = OPENROUTER_KEY ] && has UPSTREAM_API_KEY; }; }

# send NAME [sensitive]: sends the value in the variable VALUE (on stdin, never on a command line).
send() {
  if [ "${2:-}" = "sensitive" ]; then
    printf '%s' "$VALUE" | vercel_run env add "$1" production --sensitive --force || return 1
    echo "Sent $1 to Vercel (production, sensitive, not shown)."
  else
    printf '%s' "$VALUE" | vercel_run env add "$1" production --force || return 1
    echo "Sent $1 to Vercel (production)."
  fi
  VALUE=""
}

# The form of each model provider's key, and the kinds it must not be taken for.
OPENROUTER_FORM='^sk-or-v1-[A-Za-z0-9]{32,}$'
ANTHROPIC_FORM='^sk-ant-[A-Za-z0-9_-]{32,}$'
OPENAI_FORM='^sk-[A-Za-z0-9_-]{32,}$'
# provider_kind VALUE: which provider's key it looks like (openrouter, anthropic, openai), or nothing.
provider_kind() {
  case "$1" in
    sk-or-*) echo openrouter ;;
    sk-ant-*) echo anthropic ;;
    sk-*) echo openai ;;
  esac
}

# wait_for KIND: waits until the clipboard holds a key of KIND (stripe, signing, openrouter, anthropic or openai)
# and sets KEY, SECRET or PROVIDER.
wait_for() {
  waited=0
  told=""
  while :; do
    CLIP="$(pbpaste 2>/dev/null | tr -d '[:space:]')"
    state="none"
    if [ "$1" = "stripe" ]; then
      case "$CLIP" in
        rk_live_*)
          if printf '%s' "$CLIP" | grep -Eq '^rk_live_[A-Za-z0-9]{16,}$'; then KEY="$CLIP"; CLIP=""; return 0; fi
          state="partial" ;;
        sk_live_*)
          # The owner's own choice, off unless asked for: a standard secret key can do everything in the Stripe
          # account, so a leak is far worse than with a restricted key. FLOWSHIP_ALLOW_SECRET_KEY=yes accepts it.
          if [ "${FLOWSHIP_ALLOW_SECRET_KEY:-}" = "yes" ]; then
            if printf '%s' "$CLIP" | grep -Eq '^sk_live_[A-Za-z0-9]{16,}$'; then KEY="$CLIP"; CLIP=""; return 0; fi
            state="partial"
          else
            CLIP=""
            printf '' | pbcopy
            echo "Refused: that is a secret key (sk_live_). Use a restricted key (rk_live_): a restricted key limits what a leak can do. Nothing was sent; the clipboard is cleared." >&2
            echo "Create one in the Stripe dashboard: live mode, Developers, API keys, Create restricted key (the owner steps list its permissions)." >&2
            exit 1
          fi ;;
        sk_test_*|rk_test_*)
          CLIP=""
          printf '' | pbcopy
          echo "Refused: that is a test key. Going live needs a restricted LIVE key (rk_live_). Nothing was sent; the clipboard is cleared." >&2
          exit 1 ;;
        pk_live_*|pk_test_*) state="publishable" ;;
      esac
    elif [ "$1" = "signing" ]; then
      case "$CLIP" in
        whsec_local_*) state="local" ;;
        whsec_*)
          if printf '%s' "$CLIP" | grep -Eq '^whsec_[A-Za-z0-9]{24,}$'; then SECRET="$CLIP"; CLIP=""; return 0; fi
          state="partial" ;;
        rk_live_*|sk_live_*) state="stripe" ;;
      esac
    else
      # A model provider's key: only the kind asked for. Another provider's key (the one copied before, say)
      # is not taken; the owner copies the right one.
      kind="$(provider_kind "$CLIP")"
      case "$1" in openrouter) form="$OPENROUTER_FORM" ;; anthropic) form="$ANTHROPIC_FORM" ;; *) form="$OPENAI_FORM" ;; esac
      case "$CLIP" in
        rk_live_*|sk_live_*|rk_test_*|sk_test_*|whsec_*) state="stripe" ;;
        *)
          if [ "$kind" = "$1" ]; then
            if printf '%s' "$CLIP" | grep -Eq "$form"; then PROVIDER="$CLIP"; CLIP=""; return 0; fi
            state="partial"
          elif [ -n "$kind" ]; then
            state="other"
          fi ;;
      esac
    fi
    CLIP=""
    if [ "$state" != "$told" ]; then
      case "$1:$state" in
        stripe:publishable) echo "That is a publishable key (pk_). Copy the restricted key (rk_live_) instead. Waiting for it." ;;
        stripe:partial) echo "That starts like a restricted live key but is not a whole one. Copy the whole key. Waiting for it." ;;
        stripe:none) echo "Waiting for the restricted live key. In Stripe (live mode, Developers, API keys), copy the key that starts with rk_live_. It is picked up here by itself. Ctrl+C stops." ;;
        signing:local) echo "That is a local signing secret (whsec_local_), not the endpoint's. Copy the endpoint's signing secret (whsec_...). Waiting for it." ;;
        signing:partial) echo "That starts like a signing secret but is not a whole one. Copy the whole secret. Waiting for it." ;;
        signing:stripe) echo "The clipboard still holds a Stripe key. Copy the endpoint's signing secret (whsec_...). Waiting for it." ;;
        signing:none) echo "Waiting for the webhook endpoint's signing secret. In Stripe (live mode, Developers, Webhooks), open the endpoint for $PUBLIC_URL/stripe/webhook, reveal its signing secret and copy it (it starts with whsec_). It is picked up here by itself. Ctrl+C stops." ;;
        openrouter:partial) echo "That starts like an OpenRouter key but is not a whole one. Copy the whole key. Waiting for it." ;;
        openrouter:stripe) echo "The clipboard still holds a Stripe key or secret. Copy the OpenRouter key (sk-or-v1-...). Waiting for it." ;;
        openrouter:other) echo "That is not an OpenRouter key. Copy the OpenRouter key (sk-or-v1-...). Waiting for it." ;;
        openrouter:none) echo "Waiting for the OpenRouter key. On openrouter.ai (Keys), copy the key that starts with sk-or-v1-. It is picked up here by itself. Ctrl+C stops." ;;
        anthropic:partial) echo "That starts like an Anthropic key but is not a whole one. Copy the whole key. Waiting for it." ;;
        anthropic:stripe) echo "The clipboard still holds a Stripe key or secret. Copy the Anthropic key (sk-ant-...). Waiting for it." ;;
        anthropic:other) echo "That is not an Anthropic key. Copy the Anthropic key (sk-ant-...). Waiting for it." ;;
        anthropic:none) echo "Waiting for the Anthropic key. In the Claude Console (platform.claude.com, API keys), copy the key that starts with sk-ant-. It is picked up here by itself. Ctrl+C stops." ;;
        openai:partial) echo "That starts like an OpenAI key but is not a whole one. Copy the whole key. Waiting for it." ;;
        openai:stripe) echo "The clipboard still holds a Stripe key or secret. Copy the OpenAI key (sk-...). Waiting for it." ;;
        openai:other) echo "That is not an OpenAI key. Copy the OpenAI key (sk-..., not sk-or- or sk-ant-). Waiting for it." ;;
        openai:none) echo "Waiting for the OpenAI key. On platform.openai.com (API keys), copy the key that starts with sk-. It is picked up here by itself. Ctrl+C stops." ;;
      esac
      told="$state"
    fi
    if [ "$waited" -ge "$WAIT_SECONDS" ]; then
      echo "No key was copied within $WAIT_SECONDS seconds. Nothing more was sent. Run this again to go on." >&2
      exit 1
    fi
    sleep 1
    waited=$((waited + 1))
  done
}

echo "FlowShip goes live: the Vercel project $VERCEL_PROJECT ($VERCEL_SCOPE), the service at $PUBLIC_URL."
echo "Before you copy a key: turn off Universal Clipboard (Handoff) and any clipboard-history app. The clipboard is the one place this command cannot protect."
if [ ! -f "$CLOUD/.vercel/project.json" ]; then
  vercel_run link --yes --project "$VERCEL_PROJECT" || exit 1
fi

# No Git repository may be connected to the project: a push would deploy whatever settings are in place.
if ! vercel_run project inspect "$VERCEL_PROJECT"; then
  echo "Stopped: the project could not be read, so it is not known whether a Git repository is connected. Nothing was sent." >&2
  exit 1
fi
if grep -Eiq 'github\.com|gitlab\.com|bitbucket\.org|repository[^/]*[A-Za-z0-9_.-]+/[A-Za-z0-9_.-]+' "$WORK/vercel.out"; then
  echo "Stopped: the Vercel project $VERCEL_PROJECT has a Git repository connected, so a push would deploy it with whatever settings are in place. Disconnect it first (in services/cloud: vercel git disconnect --yes --scope $VERCEL_SCOPE; or the dashboard: Project, Settings, Git, Disconnect), then run this again. Nothing was sent." >&2
  exit 1
fi
echo "Checked: no Git repository is connected to the project, so only this command deploys it."
have_settings || exit 1

# Steps 1 to 3 gather everything and check it. Nothing is sent to Vercel before step 4.
STRIPE_DONE=0
if has STRIPE_SECRET_KEY && has STRIPE_WEBHOOK_SECRET && has STRIPE_PRICE_ID && has STRIPE_PORTAL_CONFIGURATION && has STRIPE_LIVE; then STRIPE_DONE=1; fi
PRICE=""
PORTAL=""
if [ "$STRIPE_DONE" -eq 1 ]; then
  echo "Steps 1 and 2: Stripe is set up in Vercel already (the key, the signing secret, the price, the portal, live mode). Going on."
else
  echo "Step 1: the Stripe restricted live key."
  wait_for stripe
  printf '' | pbcopy
  echo "Picked up a restricted live key (not shown). The clipboard is cleared."

  echo "Step 2: the setup command (it asks one question before it makes anything)."
  SECRET_FILE="$WORK/webhook-secret"
  ( STRIPE_SECRET_KEY="$KEY" STRIPE_LIVE=yes PUBLIC_URL="$PUBLIC_URL" SITE_URL="$SITE_URL" node "$CLOUD/scripts/stripe-live-setup.mjs" --secret-file "$SECRET_FILE"; echo "$?" >"$WORK/setup.code" ) | tee "$WORK/setup.out"
  SETUP_CODE="$(cat "$WORK/setup.code" 2>/dev/null || echo 1)"
  if [ "$SETUP_CODE" -ne 0 ]; then
    echo "The setup command did not finish everything (exit $SETUP_CODE): the lines above say what is missing. Nothing was sent to Vercel. Run this again after fixing it." >&2
    exit 1
  fi
  PRICE="$(sed -n 's/^STRIPE_PRICE_ID=\(price_[A-Za-z0-9_]*\)$/\1/p' "$WORK/setup.out" | head -1)"
  PORTAL="$(sed -n 's/^STRIPE_PORTAL_CONFIGURATION=\(bpc_[A-Za-z0-9_]*\)$/\1/p' "$WORK/setup.out" | head -1)"
  if [ -z "$PRICE" ] || [ -z "$PORTAL" ]; then
    echo "The setup command did not print the price and the portal configuration. Nothing was sent to Vercel." >&2
    exit 1
  fi
  if [ -s "$SECRET_FILE" ]; then
    SECRET="$(tr -d '[:space:]' <"$SECRET_FILE")"
    rm -f "$SECRET_FILE"
    echo "Took the new endpoint's signing secret (not shown) and deleted its file."
  elif has STRIPE_WEBHOOK_SECRET; then
    echo "The webhook endpoint existed already, and Vercel has its signing secret."
  else
    # Stripe gives an endpoint's signing secret only when it is made, so for an endpoint that exists
    # the owner copies it from the endpoint's page.
    echo "The webhook endpoint existed already, and Vercel does not have its signing secret."
    wait_for signing
    printf '' | pbcopy
    echo "Picked up the signing secret (not shown). The clipboard is cleared."
  fi
fi

# Step 3: the three model providers' keys, one after another. A key Vercel has already is skipped.
for kind in openrouter anthropic openai; do
  case "$kind" in
    openrouter) name=OPENROUTER_KEY; who=OpenRouter ;;
    anthropic) name=ANTHROPIC_KEY; who=Anthropic ;;
    *) name=OPENAI_KEY; who=OpenAI ;;
  esac
  if has_key "$name"; then
    echo "Step 3: Vercel has the $who key already. Going on."
    continue
  fi
  echo "Step 3: the $who key."
  wait_for "$kind"
  case "$kind" in
    openrouter) OPENROUTER="$PROVIDER" ;;
    anthropic) ANTHROPIC="$PROVIDER" ;;
    *) OPENAI="$PROVIDER" ;;
  esac
  PROVIDER=""
  printf '' | pbcopy
  echo "Picked up the $who key (not shown). The clipboard is cleared."
done

# Every value gathered is checked before anything is sent.
check() {
  if [ -n "$2" ] && ! printf '%s' "$2" | grep -Eq "$3"; then
    echo "Stopped: the $1 is not in the form expected. Nothing was sent to Vercel." >&2
    exit 1
  fi
}
if [ "${FLOWSHIP_ALLOW_SECRET_KEY:-}" = "yes" ]; then
  check "Stripe key" "$KEY" '^(rk|sk)_live_[A-Za-z0-9]{16,}$'
else
  check "Stripe key" "$KEY" '^rk_live_[A-Za-z0-9]{16,}$'
fi
check "signing secret" "$SECRET" '^whsec_[A-Za-z0-9]{24,}$'
check "price" "$PRICE" '^price_[A-Za-z0-9_]+$'
check "portal configuration" "$PORTAL" '^bpc_[A-Za-z0-9_]+$'
check "OpenRouter key" "$OPENROUTER" "$OPENROUTER_FORM"
check "Anthropic key" "$ANTHROPIC" "$ANTHROPIC_FORM"
check "OpenAI key" "$OPENAI" "$OPENAI_FORM"
case "$OPENAI" in sk-or-*|sk-ant-*) echo "Stopped: the OpenAI key is not in the form expected. Nothing was sent to Vercel." >&2; exit 1 ;; esac

# Step 4: the settings, one at a time. The Stripe key and live mode go last, so a run that stops half way never
# leaves a live key without live mode or live mode without the model key; and since no Git repository is
# connected, nothing deploys what is in place but this command.
echo "Step 4: the settings for Vercel (the Stripe key and live mode last)."
PLACED=""
put() {
  name="$1"
  VALUE="$2"
  if ! send "$name" "${3:-}"; then
    VALUE=""
    echo "Stopped: Vercel did not take $name. In place now from this run: ${PLACED:-nothing}. Nothing is live: no deployment was made, and none should be until this command has run to its end. Run it again." >&2
    exit 1
  fi
  PLACED="${PLACED:+$PLACED, }$name"
}
has NODEJS_HELPERS || put NODEJS_HELPERS 0
[ -n "$PRICE" ] && put STRIPE_PRICE_ID "$PRICE"
[ -n "$PORTAL" ] && put STRIPE_PORTAL_CONFIGURATION "$PORTAL"
[ -n "$SECRET" ] && put STRIPE_WEBHOOK_SECRET "$SECRET" sensitive
SECRET=""
[ -n "$OPENROUTER" ] && put OPENROUTER_KEY "$OPENROUTER" sensitive
OPENROUTER=""
[ -n "$ANTHROPIC" ] && put ANTHROPIC_KEY "$ANTHROPIC" sensitive
ANTHROPIC=""
[ -n "$OPENAI" ] && put OPENAI_KEY "$OPENAI" sensitive
OPENAI=""
[ -n "$KEY" ] && put STRIPE_SECRET_KEY "$KEY" sensitive
KEY=""
[ "$STRIPE_DONE" -eq 1 ] || put STRIPE_LIVE yes
printf '' | pbcopy

# Step 5: deploy at once, with scripts/cloud-deploy.sh (it carries the repository's brand.json in, and removes the copy after).
echo "Step 5: deploying the service (this takes a minute)."
VERCEL_SCOPE="$VERCEL_SCOPE" VERCEL_PROJECT="$VERCEL_PROJECT" sh "$ROOT/scripts/cloud-deploy.sh" >>"$LOG" 2>&1
code=$?
if [ "$code" -ne 0 ]; then
  echo "The deploy did not finish (exit $code). Its output is not shown; run again with --keep-log to keep it in a file only you can read." >&2
  exit 1
fi
echo "Deployed."

# Step 6: is Premium open?
have_settings || exit 1
missing=""
for name in $NEEDED; do
  has_key "$name" || missing="$missing $name"
done
HEALTH="$(curl -fsS --max-time 20 "$PUBLIC_URL/health" 2>/dev/null)"
case "$HEALTH" in
  *'"premium":true'*)
    echo "Step 6: Premium is open ($PUBLIC_URL/health says so)."
    # The provider keys the service does not have (names only): Premium runs on the others.
    LACKS="$(printf '%s' "$HEALTH" | sed -n 's/.*"providersMissing":\[\([^]]*\)\].*/\1/p' | tr -d '"' | sed 's/,/, /g')"
    if [ -n "$LACKS" ]; then echo "The service runs without these provider keys: $LACKS. Premium uses the others."; fi ;;
  *'"premium":false'*)
    if [ -n "$missing" ]; then
      echo "Step 6: the service runs, but Premium is not open yet. Vercel lacks:$missing."
    else
      echo "Step 6: the service runs, but Premium is not open yet. Every setting is there; the deployment's log says what the service misses (vercel logs $PUBLIC_URL)."
    fi ;;
  *) echo "Step 6: the service did not answer its health address. The deployment's log says why (vercel logs $PUBLIC_URL)${missing:+; Vercel lacks:$missing}." ;;
esac
