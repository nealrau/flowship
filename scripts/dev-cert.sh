#!/bin/sh
# Creates (once) a local, self-signed code-signing identity in a dedicated
# keychain, so locally built FlowShip.app bundles keep their macOS privacy
# grants (Microphone, Accessibility) across rebuilds: TCC records a designated
# requirement tied to this certificate instead of the per-build hash that
# ad-hoc signatures use. The login keychain and the keychain search list are
# not touched. Remove everything with: sh scripts/dev-cert.sh --remove
set -eu
NAME="FlowShip Local Development"
KC="$HOME/Library/Keychains/flowship-dev.keychain-db"
SECRET_DIR="$HOME/.flowship-dev"
PW_FILE="$SECRET_DIR/keychain-password"

if [ "${1:-}" = "--remove" ]; then
  security delete-keychain "$KC" 2>/dev/null || true
  rm -rf "$SECRET_DIR"
  echo "Removed the FlowShip development keychain and its password file."
  exit 0
fi

mkdir -p "$SECRET_DIR" && chmod 700 "$SECRET_DIR"
[ -f "$PW_FILE" ] || { /usr/bin/openssl rand -base64 24 | tr -d '\n' > "$PW_FILE"; chmod 600 "$PW_FILE"; }
KCPW="$(cat "$PW_FILE")"

if [ ! -f "$KC" ]; then
  security create-keychain -p "$KCPW" "$KC"
  security set-keychain-settings "$KC"   # no auto-lock timeout
fi
security unlock-keychain -p "$KCPW" "$KC"

if ! security find-certificate -c "$NAME" "$KC" >/dev/null 2>&1; then
  TMP="$(mktemp -d)"
  trap 'rm -rf "$TMP"' EXIT
  cat > "$TMP/cert.cnf" <<CNF
[req]
distinguished_name = dn
x509_extensions = ext
prompt = no
[dn]
CN = $NAME
[ext]
basicConstraints = critical, CA:false
keyUsage = critical, digitalSignature
extendedKeyUsage = critical, codeSigning
CNF
  /usr/bin/openssl req -x509 -newkey rsa:2048 -nodes -days 3650 -keyout "$TMP/key.pem" -out "$TMP/cert.pem" -config "$TMP/cert.cnf" 2>/dev/null
  P12PW="$(/usr/bin/openssl rand -hex 16)"
  /usr/bin/openssl pkcs12 -export -inkey "$TMP/key.pem" -in "$TMP/cert.pem" -name "$NAME" -out "$TMP/dev.p12" -passout "pass:$P12PW"
  security import "$TMP/dev.p12" -k "$KC" -P "$P12PW" -T /usr/bin/codesign >/dev/null
  security set-key-partition-list -S apple-tool:,apple:,codesign: -s -k "$KCPW" "$KC" >/dev/null
fi

security find-certificate -c "$NAME" -Z "$KC" | awk '/SHA-1/{print $NF}'
