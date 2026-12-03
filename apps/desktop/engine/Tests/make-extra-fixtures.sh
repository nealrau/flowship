#!/bin/bash
# Writes a second, larger set of English dictation clips with macOS `say`, for
# comparing open speech models where the eight fixtures in fixtures/ are too
# few words to separate them (docs/benchmarks.md). Thirty sentences of the
# kind people dictate (messages, email, notes, code, numbers, names) in seven
# English voices from five regions. Same format as make-fixtures.sh: <name>.wav
# (16 kHz mono 16-bit), <name>.txt (the reference, written the way a careful
# typist would) and <name>.context (the names and terms in the sentence plus
# the same five distractor terms). The audio is not kept in the repository.
#
# Usage: apps/desktop/engine/Tests/make-extra-fixtures.sh <output dir>
set -euo pipefail

out="${1:?usage: make-extra-fixtures.sh <output dir>}"
tmp="$(mktemp -d)"
trap 'rm -rf "$tmp"' EXIT
mkdir -p "$out"

distractors="Siobhan, Nguyen, Kubernetes, FlowShip, Zettelkasten"

# clip <name> <voice> <reference text> <context terms>
clip() {
  local name="$1" voice="$2" text="$3" context="$4"
  say -v "$voice" -o "$tmp/$name.aiff" "$text"
  afconvert --no-filler -f WAVE -d LEI16@16000 -c 1 "$tmp/$name.aiff" "$out/$name.wav"
  printf '%s\n' "$text" > "$out/$name.txt"
  if [ -n "$context" ]; then
    printf '%s, %s\n' "$context" "$distractors" > "$out/$name.context"
  else
    printf '%s\n' "$distractors" > "$out/$name.context"
  fi
}

clip x01 "Samantha" "Can you send me the slides from yesterday's meeting before noon?" ""
clip x02 "Daniel" "Please book a table for four at the Italian place on Friday evening." ""
clip x03 "Karen" "Tell Mateo the invoice went out this morning and he should hear back soon." "Mateo"
clip x04 "Moira" "I think we should move the retro to Thursday so Grace can join us." "Grace"
clip x05 "Rishi" "The build failed again because the cache key changed after the update." ""
clip x06 "Tessa" "Remind me to renew my passport before the end of the month." ""
clip x07 "Eddy (English (US))" "Thanks for the quick turnaround, this looks great to me." ""
clip x08 "Samantha" "We need to restart the PostgreSQL server after the migration finishes." "PostgreSQL"
clip x09 "Daniel" "Ask Priyanka whether the client approved the new pricing page." "Priyanka"
clip x10 "Karen" "The meeting with Dr. Okafor has been moved to Wednesday at ten." "Okafor"
clip x11 "Moira" "Let's grab coffee near the station after your interview tomorrow." ""
clip x12 "Rishi" "Please review my pull request when you get a chance today." ""
clip x13 "Tessa" "The package should arrive by Tuesday, but the tracking number is missing." ""
clip x14 "Eddy (English (US))" "Could you share the Figma link with the design team and Jonah?" "Figma, Jonah"
clip x15 "Samantha" "I'll be working from home on Monday because the office is closed." ""
clip x16 "Daniel" "Our quarterly revenue grew faster than we expected this year." ""
clip x17 "Karen" "Don't forget to water the plants while I'm away next week." ""
clip x18 "Moira" "The new hire, Aoife, starts on the first of next month." "Aoife"
clip x19 "Rishi" "Run the tests again and paste the error message in the channel." ""
clip x20 "Tessa" "Happy birthday, Thandiwe! I hope you have a wonderful day." "Thandiwe"
clip x21 "Eddy (English (US))" "Let me know if the dashboard still shows the wrong numbers." ""
clip x22 "Samantha" "Add a note that the contract renewal needs legal review first." ""
clip x23 "Daniel" "The train was delayed, so I'll join the call about fifteen minutes late." ""
clip x24 "Karen" "Send the onboarding checklist to everyone who joined this week." ""
clip x25 "Moira" "Can we push the launch until the accessibility issues are fixed?" ""
clip x26 "Rishi" "Deploy the hotfix to staging first, then watch the logs for an hour." ""
clip x27 "Tessa" "I really enjoyed your talk about distributed systems yesterday." ""
clip x28 "Eddy (English (US))" "Please cancel my subscription and confirm by email." ""
clip x29 "Samantha" "Ask Wojciech to update the README with the new install steps." "Wojciech"
clip x30 "Daniel" "The weather looks good, so let's have the team lunch outside." ""

echo "wrote 30 clips to $out"
