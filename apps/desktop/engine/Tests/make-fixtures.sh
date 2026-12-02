#!/bin/bash
# Regenerates the speech fixtures used by `flowship-engine bench`, with macOS `say`.
#
# Each fixture is <name>.wav (16 kHz, mono, 16-bit PCM, canonical 44-byte header),
# <name>.txt (the reference transcript, written the way a careful typist would), and
# <name>.context (the contextual strings the app would pass: the names or terms in
# the utterance plus a fixed list of dictionary terms that appear in no fixture, so
# the benchmark also catches false insertions). A ".xx-YY" suffix on the name sets
# the locale (08-spanish.es-ES uses es-ES).
#
# Voices used: Samantha, Daniel, Flo (English (US)), Monica (Spanish). All ship with
# macOS. The quiet fixture is attenuated with python3 from the Command Line Tools,
# because `say` volume bottoms out near -38 dBFS.
#
# Usage: apps/desktop/engine/Tests/make-fixtures.sh
set -euo pipefail

here="$(cd "$(dirname "$0")" && pwd)"
out="$here/fixtures"
tmp="$(mktemp -d)"
trap 'rm -rf "$tmp"' EXIT
mkdir -p "$out"

distractors="Siobhan, Nguyen, Kubernetes, FlowShip, Zettelkasten"

# attenuate <wav> <dB>: scales 16-bit PCM samples in place.
attenuate() {
  /usr/bin/python3 -I - "$1" "$2" <<'PY'
import array, sys, wave
path, db = sys.argv[1], float(sys.argv[2])
with wave.open(path, "rb") as w:
    params = w.getparams()
    samples = array.array("h", w.readframes(w.getnframes()))
gain = 10 ** (db / 20)
samples = array.array("h", (int(round(s * gain)) for s in samples))
with wave.open(path, "wb") as w:
    w.setparams(params)
    w.writeframes(samples.tobytes())
PY
}

# fixture <name> <voice> <reference text> <spoken text> <context terms> [attenuation dB]
fixture() {
  local name="$1" voice="$2" text="$3" spoken="$4" context="$5" attenuation="${6:-}"
  say -v "$voice" -o "$tmp/$name.aiff" "$spoken"
  afconvert --no-filler -f WAVE -d LEI16@16000 -c 1 "$tmp/$name.aiff" "$out/$name.wav"
  if [ -n "$attenuation" ]; then attenuate "$out/$name.wav" "$attenuation"; fi
  printf '%s\n' "$text" > "$out/$name.txt"
  if [ -n "$context" ]; then
    printf '%s, %s\n' "$context" "$distractors" > "$out/$name.context"
  else
    printf '%s\n' "$distractors" > "$out/$name.context"
  fi
  echo "wrote $name ($voice)"
}

fixture 01-slack-ashlee "Samantha" \
  "Hey Ashlee, are you free for a quick call after lunch? I want to go over the launch checklist." \
  "Hey Ashlee, are you free for a quick call after lunch? I want to go over the launch checklist." \
  "Ashlee"

fixture 02-email-list "Samantha" \
  "Hi Marcus, please bring three things: first, your laptop, second, the signed forms, and third, an agenda." \
  "Hi Marcus, please bring three things: first, your laptop, second, the signed forms, and third, an agenda." \
  "Marcus"

fixture 03-self-correction "Samantha" \
  "Um, so can we move the sync to three, actually four, and bring the Q4 numbers?" \
  "Um, so can we move the sync to three, actually four, and bring the Q four numbers?" \
  ""

fixture 04-numbers-times "Daniel" \
  "The flight leaves at 7:45 on March 12th, and the hotel is \$189 a night." \
  "The flight leaves at seven forty-five on March twelfth, and the hotel is one hundred eighty-nine dollars a night." \
  ""

fixture 05-code-fetchprofile "Samantha" \
  "In the user service, rename fetchProfile to loadProfile and add a retry with a two-second timeout." \
  "In the user service, rename fetch profile to load profile and add a retry with a two second timeout." \
  "fetchProfile, loadProfile"

# Quiet, whisper-like level: `say` at its lowest volume, then 10 dB lower (near -48 dBFS RMS).
fixture 06-quiet "Samantha" \
  "Remind me to call the dentist tomorrow morning before work." \
  "[[volm 0.05]] Remind me to call the dentist tomorrow morning before work." \
  "" -10

fixture 07-meeting-priya "Flo (English (US))" \
  "Can you push the design review to next Tuesday and loop in Priya from the platform team?" \
  "Can you push the design review to next Tuesday and loop in Priya from the platform team?" \
  "Priya"

# Several rare names at once: the case contextual strings exist for.
fixture 09-names-context "Samantha" \
  "Tell Ashlee and Siobhan that Nguyen pushed the Zettelkasten notes to FlowShip." \
  "Tell Ashlee and Siobhan that Nguyen pushed the Zettelkasten notes to FlowShip." \
  "Ashlee"

fixture 08-spanish.es-ES "Mónica" \
  "Hola Marta, ¿podemos mover la reunión al jueves por la tarde?" \
  "Hola Marta, ¿podemos mover la reunión al jueves por la tarde?" \
  "Marta"

du -ch "$out"/*.wav | tail -1
