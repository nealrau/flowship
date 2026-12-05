#!/bin/sh
# Checks that every FlowShip build for the Mac is signed with the same, stable identity.
#
# Why: macOS remembers permissions (TCC) and keychain access by the app's
# designated requirement. An ad hoc signature ("-") makes that requirement the
# build's own code hash, so every build looks like a different app: the
# permissions are asked again and the keychain asks for its password on every
# read. A certificate identity keeps the requirement the same across builds.
# With the self-signed certificate macOS still asks for the keychain password
# once per new build (it has no Apple team ID); only a Developer ID makes
# updates silent.
#
# Two channels, two identities (scripts/signing-identity.txt):
#   stable   the release identity: team-id (Developer ID) or certificate-sha1
#   dev      the "FlowShip Dev Channel" certificate: dev-certificate-sha1
# A dev build signed with the release identity, or a stable build signed with
# the dev certificate, fails: code pushed to dev must never be able to sign an
# app that macOS treats as the released FlowShip.
#
# Usage:
#   sh scripts/check-signing.sh                                     checks the build scripts and release workflows
#   sh scripts/check-signing.sh --app X.app [--channel stable|dev]  also checks a built app (stable is the default)
#   sh scripts/check-signing.sh --self-test                         checks this script's decisions with a stand-in codesign
#
# For --self-test only: CHECK_SIGNING_IDENTITY names another identity file,
# and CHECK_SIGNING_APP_ONLY=1 skips the scripts and workflows.
set -u
ROOT="$(cd "$(dirname "$0")/.." && pwd)"
SELF="$ROOT/scripts/check-signing.sh"
FAIL=0
APP=""
CHANNEL="stable"
SELF_TEST=0
while [ $# -gt 0 ]; do
  case "$1" in
    --app) APP="${2:-}"; if [ $# -ge 2 ]; then shift 2; else shift; fi ;;
    --channel) CHANNEL="${2:-}"; if [ $# -ge 2 ]; then shift 2; else shift; fi ;;
    --self-test) SELF_TEST=1; shift ;;
    *) echo "unknown argument: $1" >&2; exit 2 ;;
  esac
done
case "$CHANNEL" in
  stable|dev) ;;
  *) echo "--channel is stable or dev, not \"$CHANNEL\"" >&2; exit 2 ;;
esac

ok() { echo "ok    $1"; }
bad() { echo "FAIL  $1"; FAIL=1; }

# --------------------------------------------------------------- self-test
# Feeds the --app check a stand-in codesign in a scratch folder: no real app,
# no keychain, no network. Each case says what the stand-in reports and what
# the check must answer.
if [ "$SELF_TEST" -eq 1 ]; then
  TMP="$(mktemp -d "${TMPDIR:-/tmp}/check-signing.XXXXXX")" || exit 1
  trap 'rm -rf "$TMP"' EXIT
  mkdir -p "$TMP/bin" "$TMP/FlowShip.app"
  cat > "$TMP/bin/codesign" <<'FAKE'
#!/bin/sh
# Stand-in for codesign: answers from FAKE_REQ and FAKE_TEAM.
case "$*" in
  *--verify*) exit 0 ;;
  *-r-*) echo "Executable=/stand-in" >&2; echo "designated => $FAKE_REQ" >&2 ;;
  *-dvv*) echo "Identifier=io.github.nealrau.flowship" >&2; echo "TeamIdentifier=$FAKE_TEAM" >&2 ;;
esac
exit 0
FAKE
  chmod +x "$TMP/bin/codesign"
  RELEASE=1111111111111111111111111111111111111111
  DEV=2222222222222222222222222222222222222222
  TEAM=ABCDE12345
  BY_CERT() { echo "identifier \"io.github.nealrau.flowship\" and certificate leaf = H\"$1\""; }
  BY_TEAM="anchor apple generic and identifier \"io.github.nealrau.flowship\" and (certificate leaf[field.1.2.840.113635.100.6.1.9] /* exists */ or certificate 1[field.1.2.840.113635.100.6.2.6] /* exists */ and certificate leaf[field.1.2.840.113635.100.6.1.13] /* exists */ and certificate leaf[subject.OU] = $TEAM)"
  AD_HOC='cdhash H"3333333333333333333333333333333333333333"'
  TESTS=0
  WRONG=0
  # case <name> <identity file text> <channel> <designated requirement> <team> <expected exit> <text the output must hold>
  case_() {
    TESTS=$((TESTS + 1))
    printf '%s\n' "$2" > "$TMP/identity.txt"
    out="$(CHECK_SIGNING_IDENTITY="$TMP/identity.txt" CHECK_SIGNING_APP_ONLY=1 FAKE_REQ="$4" FAKE_TEAM="$5" PATH="$TMP/bin:$PATH" sh "$SELF" --app "$TMP/FlowShip.app" --channel "$3" 2>&1)"
    code=$?
    if [ "$code" -ne "$6" ]; then
      echo "FAIL  self-test: $1: exit $code, expected $6"; printf '%s\n' "$out" | sed 's/^/        /'; WRONG=$((WRONG + 1))
    elif ! printf '%s' "$out" | grep -qF -- "$7"; then
      echo "FAIL  self-test: $1: the output does not say \"$7\""; printf '%s\n' "$out" | sed 's/^/        /'; WRONG=$((WRONG + 1))
    else
      echo "ok    self-test: $1"
    fi
  }
  FULL="$(printf 'certificate-sha1=%s\nteam-id=%s\ndev-certificate-sha1=%s' "$RELEASE" "$TEAM" "$DEV")"
  SELF_SIGNED="$(printf 'certificate-sha1=%s\nteam-id=\ndev-certificate-sha1=%s' "$RELEASE" "$DEV")"
  NO_DEV="$(printf 'certificate-sha1=%s\nteam-id=\ndev-certificate-sha1=' "$RELEASE")"
  case_ "stable, signed by the expected team" "$FULL" stable "$BY_TEAM" "$TEAM" 0 "signed by the expected team $TEAM"
  case_ "stable, signed by the expected certificate" "$SELF_SIGNED" stable "$(BY_CERT $RELEASE)" "not set" 0 "signed by the expected certificate $RELEASE"
  case_ "dev, signed by the dev certificate" "$SELF_SIGNED" dev "$(BY_CERT $DEV)" "not set" 0 "signed by the dev certificate $DEV"
  case_ "dev, with no dev certificate in the identity file" "$NO_DEV" dev "$(BY_CERT $DEV)" "not set" 1 "The owner must put the SHA-1 of the FlowShip Dev Channel certificate on the dev-certificate-sha1= line"
  case_ "dev, signed by the release certificate" "$SELF_SIGNED" dev "$(BY_CERT $RELEASE)" "not set" 1 "a dev build signed with the release identity"
  case_ "dev, signed by the release team" "$FULL" dev "$BY_TEAM" "$TEAM" 1 "a dev build signed with the release identity"
  case_ "stable, signed by the dev certificate" "$SELF_SIGNED" stable "$(BY_CERT $DEV)" "not set" 1 "a stable build signed with the dev certificate"
  case_ "stable, ad hoc" "$FULL" stable "$AD_HOC" "not set" 1 "ad hoc"
  case_ "dev, ad hoc" "$FULL" dev "$AD_HOC" "not set" 1 "ad hoc"
  case_ "stable, a Developer ID the identity file does not name yet" "$SELF_SIGNED" stable "$BY_TEAM" "$TEAM" 1 "team-id=$TEAM"
  case_ "stable, another certificate" "$SELF_SIGNED" stable "$(BY_CERT 4444444444444444444444444444444444444444)" "not set" 1 "signed by another identity"
  TESTS=$((TESTS + 1))
  if sh "$SELF" --channel nightly >/dev/null 2>&1; then echo "FAIL  self-test: an unknown channel is refused"; WRONG=$((WRONG + 1)); else echo "ok    self-test: an unknown channel is refused"; fi
  if [ "$WRONG" -ne 0 ]; then
    echo "Signing self-test failed: $WRONG of $TESTS."
    exit 1
  fi
  echo "Signing self-test passed: $TESTS cases."
  exit 0
fi

IDENTITY="${CHECK_SIGNING_IDENTITY:-$ROOT/scripts/signing-identity.txt}"
read_line() { sed -n "s/^$1=//p" "$IDENTITY" 2>/dev/null | head -n 1 | tr -d '[:space:]'; }
EXPECT_CERT="$(read_line certificate-sha1 | tr 'A-F' 'a-f')"
EXPECT_TEAM="$(read_line team-id)"
EXPECT_DEV="$(read_line dev-certificate-sha1 | tr 'A-F' 'a-f')"

if [ "${CHECK_SIGNING_APP_ONLY:-0}" != "1" ]; then
  if [ -n "$EXPECT_CERT" ] || [ -n "$EXPECT_TEAM" ]; then
    ok "expected release identity: ${EXPECT_TEAM:+team $EXPECT_TEAM }${EXPECT_CERT:+certificate $EXPECT_CERT}"
  else
    bad "scripts/signing-identity.txt names no certificate and no team ID"
  fi
  if [ -n "$EXPECT_DEV" ]; then
    ok "expected dev identity: certificate $EXPECT_DEV"
  else
    echo "note  no dev certificate in scripts/signing-identity.txt yet: dev builds fail their --app check until the owner adds it"
  fi

  # 1. Dev builds: the bundle script signs with the development identity.
  PKG="$ROOT/apps/desktop/package.json"
  if grep -q '"bundle:dev":.*scripts/sign-dev.sh' "$PKG"; then
    ok "dev bundles are signed by scripts/sign-dev.sh"
  else
    bad "apps/desktop/package.json bundle:dev does not run scripts/sign-dev.sh"
  fi
  if grep -q 'HASH="$(sh "$ROOT/scripts/dev-cert.sh")"' "$ROOT/scripts/sign-dev.sh" && ! grep -Eq -- '--sign[ ]+"?-"?( |$)' "$ROOT/scripts/sign-dev.sh"; then
    ok "sign-dev.sh signs with the certificate from dev-cert.sh, never ad hoc"
  else
    bad "sign-dev.sh must sign with the dev-cert.sh identity, not ad hoc"
  fi
  if grep -q 'extendedKeyUsage = critical, codeSigning' "$ROOT/scripts/dev-cert.sh"; then
    ok "dev-cert.sh makes a code-signing certificate"
  else
    bad "dev-cert.sh does not make a code-signing certificate"
  fi

  # 2. The Tauri config must not pin ad hoc signing.
  PINNED=0
  for conf in "$ROOT"/apps/desktop/src-tauri/tauri*.conf.json; do
    if grep -Eq '"signingIdentity"[[:space:]]*:[[:space:]]*"-"' "$conf"; then
      bad "$(basename "$conf") pins ad hoc signing"
      PINNED=1
    fi
  done
  [ "$PINNED" -eq 0 ] && ok "the Tauri config does not pin ad hoc signing"

  # 3. Release and dev-release workflows: a stable identity, no ad hoc fallback,
  #    and a check of the built app's signature against its own channel's identity.
  for pair in release.yml:stable dev-release.yml:dev; do
    wf="${pair%%:*}"
    want="${pair##*:}"
    file="$ROOT/.github/workflows/$wf"
    [ -f "$file" ] || { bad "$wf is missing"; continue; }
    if grep -Eq "APPLE_SIGNING_IDENTITY:.*(\|\|[[:space:]]*'-'|\"-\"|'-'[[:space:]]*$)" "$file"; then
      bad "$wf signs ad hoc (APPLE_SIGNING_IDENTITY falls back to \"-\")"
    elif grep -q 'APPLE_SIGNING_IDENTITY' "$file"; then
      ok "$wf signs with APPLE_SIGNING_IDENTITY and no ad hoc fallback"
    else
      bad "$wf does not set APPLE_SIGNING_IDENTITY"
    fi
    if ! grep -q 'check-signing.sh --app' "$file"; then
      bad "$wf does not run scripts/check-signing.sh --app on the built app"
    elif grep -Eq "check-signing\.sh --app .*--channel $want([[:space:]]|\$)" "$file"; then
      ok "$wf checks the built app with check-signing.sh --app ... --channel $want"
    else
      bad "$wf runs check-signing.sh --app without --channel $want, so its build is not checked against the $want identity"
    fi
  done
fi

# 4. A built app, when given: signed, with a certificate requirement, by its channel's identity.
if [ -n "$APP" ]; then
  if [ ! -d "$APP" ]; then
    bad "no app at $APP"
  elif ! command -v codesign >/dev/null 2>&1; then
    bad "codesign is not available here"
  else
    if codesign --verify --strict "$APP" 2>/dev/null; then ok "the signature of $(basename "$APP") is valid"; else bad "the signature of $APP does not verify"; fi
    REQ="$(codesign -d -r- "$APP" 2>&1 | sed -n 's/^designated => //p')"
    TEAM="$(codesign -dvv "$APP" 2>&1 | sed -n 's/^TeamIdentifier=//p')"
    [ "$TEAM" = "not set" ] && TEAM=""
    LEAF="$(printf '%s' "$REQ" | sed -n 's/.*certificate leaf = H"\([0-9a-fA-F]*\)".*/\1/p' | tr 'A-F' 'a-f')"
    RELEASE_ID=0
    if { [ -n "$EXPECT_TEAM" ] && [ "$TEAM" = "$EXPECT_TEAM" ]; } || { [ -n "$EXPECT_CERT" ] && [ "$LEAF" = "$EXPECT_CERT" ]; }; then RELEASE_ID=1; fi
    case "$REQ" in
      *cdhash*) bad "designated requirement is the build's hash (ad hoc): $REQ" ;;
      "") bad "no designated requirement" ;;
      *)
        if [ "$CHANNEL" = "dev" ]; then
          if [ -z "$EXPECT_DEV" ]; then
            bad "scripts/signing-identity.txt has no dev certificate yet. The owner must put the SHA-1 of the FlowShip Dev Channel certificate on the dev-certificate-sha1= line (docs/flow-upgrade/owner-steps-updates.md says how)."
          elif [ "$RELEASE_ID" -eq 1 ]; then
            bad "a dev build signed with the release identity (team ${TEAM:-none}, certificate ${LEAF:-none}): dev builds must use the dev certificate"
          elif [ "$LEAF" = "$EXPECT_DEV" ]; then
            ok "signed by the dev certificate $LEAF"
          else
            bad "signed by another identity (team ${TEAM:-none}, certificate ${LEAF:-none}), not the dev certificate in scripts/signing-identity.txt"
          fi
        else
          if [ -n "$EXPECT_DEV" ] && [ "$LEAF" = "$EXPECT_DEV" ]; then
            bad "a stable build signed with the dev certificate $LEAF: releases must use the release identity"
          elif [ -n "$EXPECT_TEAM" ] && [ "$TEAM" = "$EXPECT_TEAM" ]; then
            ok "signed by the expected team $TEAM: the keychain keeps Always Allow across updates"
          elif [ -n "$EXPECT_CERT" ] && [ "$LEAF" = "$EXPECT_CERT" ]; then
            ok "signed by the expected certificate $LEAF"
            echo "note  no Apple team ID: macOS asks for the keychain password once per new build; only a Developer ID makes updates silent"
          elif [ -n "$TEAM" ] && [ -z "$EXPECT_TEAM" ]; then
            bad "signed with a Developer ID (team $TEAM) that scripts/signing-identity.txt does not name: put team-id=$TEAM there once that is the release identity"
          else
            bad "signed by another identity (team ${TEAM:-none}, certificate ${LEAF:-none}), not the one in scripts/signing-identity.txt"
          fi
        fi
        ;;
    esac
  fi
fi

if [ "$FAIL" -ne 0 ]; then
  echo "Signing check failed."
  exit 1
fi
echo "Signing check passed."
