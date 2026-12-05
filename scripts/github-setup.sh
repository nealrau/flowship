#!/bin/sh
# Turns on the GitHub functions FlowShip uses that are free for this repository.
# It reads the repository's visibility first and never changes it.
#   sh scripts/github-setup.sh           shows what it would do
#   sh scripts/github-setup.sh --apply   does it
# Needs the GitHub CLI signed in as the owner, on a network that reaches github.com.
set -eu
REPO=$(node -e 'console.log(JSON.parse(require("fs").readFileSync("brand.json","utf8")).repo)')
APPLY=0
[ "${1:-}" = "--apply" ] && APPLY=1

if ! gh api "repos/$REPO" --jq .visibility >/dev/null 2>&1; then
  echo "Cannot reach GitHub or not signed in. Run: gh auth status" >&2
  exit 1
fi
VIS=$(gh api "repos/$REPO" --jq .visibility)
echo "Repository $REPO is $VIS."

step() { # description, then the gh command
  desc=$1; shift
  if [ "$APPLY" = 1 ]; then
    if "$@" >/dev/null 2>&1; then echo "done    $desc"; else echo "FAILED  $desc"; fi
  else
    echo "would   $desc"
  fi
}

# Free for public and private repositories.
step "turn GitHub Actions on (they were off: D92)" gh api -X PUT "repos/$REPO/actions/permissions" -F enabled=true -f allowed_actions=all
step "turn on Dependabot alerts" gh api -X PUT "repos/$REPO/vulnerability-alerts"
step "turn on Dependabot security updates" gh api -X PUT "repos/$REPO/automated-security-fixes"

if [ "$VIS" = "public" ]; then
  step "turn on secret scanning and push protection" gh api -X PATCH "repos/$REPO" --input - <<JSON
{"security_and_analysis":{"secret_scanning":{"status":"enabled"},"secret_scanning_push_protection":{"status":"enabled"}}}
JSON
  step "turn on code scanning (CodeQL default setup: Rust, Swift, JavaScript, workflows)" gh api -X PATCH "repos/$REPO/code-scanning/default-setup" -f state=configured
  step "turn on private vulnerability reporting" gh api -X PUT "repos/$REPO/private-vulnerability-reporting"
  step "turn on Discussions" gh api -X PATCH "repos/$REPO" -F has_discussions=true
  step "require the checks before a merge into master (ruleset)" gh api -X POST "repos/$REPO/rulesets" --input .github/rulesets/master.json
  step "protect dev from force pushes and deletion (ruleset)" gh api -X POST "repos/$REPO/rulesets" --input .github/rulesets/dev.json
else
  cat <<TXT
This repository is private, so these stay off (they cost money or do not exist for a private repository on GitHub Free):
  code scanning, secret scanning and push protection, artifact attestations, rulesets with required checks, GitHub Pages, private vulnerability reporting.
Actions minutes are limited for a private repository; macOS minutes count ten times and Windows twice.
The script does not make the repository public. That is the owner's decision.
TXT
fi
[ "$APPLY" = 1 ] || echo "Nothing was changed. Run again with --apply to do it."
