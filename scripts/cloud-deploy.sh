#!/bin/sh
# Deploys the FlowShip cloud service (services/cloud) to Vercel production:
#   sh scripts/cloud-deploy.sh
# The lead runs it for the first deployment; scripts/go-live.sh runs it in its
# step 6. It needs the Vercel CLI, signed in to the team below (vercel login).
#
# The service reads the repository's brand.json (the model names). Vercel
# uploads only services/cloud, so a copy goes there for the deploy
# (vercel.json includes it in the function) and is removed after, also when the
# deploy fails. The copy is never committed (services/cloud/.gitignore).
# Nothing here reads or prints a key: the settings stay in Vercel.
set -u

VERCEL_SCOPE="${VERCEL_SCOPE:-veramast}"
VERCEL_PROJECT="${VERCEL_PROJECT:-flowship-cloud}"

ROOT="$(cd "$(dirname "$0")/.." && pwd)"
CLOUD="$ROOT/services/cloud"

if ! command -v vercel >/dev/null 2>&1; then
  echo "This needs the Vercel CLI (vercel), which is not available here." >&2
  exit 2
fi
if [ ! -f "$ROOT/brand.json" ]; then
  echo "There is no brand.json at the top of the repository, and the service reads it. Nothing was deployed." >&2
  exit 1
fi

COPIED=""
cleanup() {
  if [ -n "$COPIED" ]; then rm -f "$CLOUD/brand.json"; fi
}
# Ctrl+C (or a stop) ends the script at once; the exit removes the copy.
trap cleanup EXIT
trap 'exit 130' INT TERM

if [ ! -f "$CLOUD/.vercel/project.json" ]; then
  if ! ( cd "$CLOUD" && vercel link --yes --project "$VERCEL_PROJECT" --scope "$VERCEL_SCOPE" ); then
    echo "The Vercel CLI did not link services/cloud to the project $VERCEL_PROJECT. Nothing was deployed." >&2
    exit 1
  fi
fi

COPIED=yes
cp "$ROOT/brand.json" "$CLOUD/brand.json" || exit 1

( cd "$CLOUD" && vercel deploy --prod --yes --scope "$VERCEL_SCOPE" )
code=$?
if [ "$code" -ne 0 ]; then
  echo "The Vercel CLI did not deploy (exit $code). The lines above say why." >&2
  exit "$code"
fi
echo "Deployed to production."
