#!/bin/sh
# Check 10.3: the memory of the light profile, measured on this Mac.
#
# The light profile is what a MacBook Neo (A18 Pro, 8 GB) gets with "Longest battery": Parakeet v2 for
# speech, Qwen3 1.7B for Flow's model with a kept context of 1,536 tokens growing to 3,072, requests
# of up to 4,096 tokens beside it (the kept context is let go while one runs), longer ones run alone up to
# 16,384 tokens (nothing is refused), and the system voice (nothing loaded). This measures the first two on
# this Mac with the real models, including a dictation of about 20,000 characters that needs the full
# 16,384 tokens alone, checks that the worker answers the same with and without the kept context at those
# sizes, and compares the total with the larger share the rules give this device for that moment
# (crates/flowship-core/src/device.rs, `long_budget_mb`).
#
# It is a substitute for a real MacBook Neo. The result is labelled "not verified on hardware" and must
# stay that way until someone runs it on one.
#
# It never downloads or deletes anything. Put the three files below in a folder and point
# FLOWSHIP_MEASURE_MODELS at it (a scratch folder is fine; the owner's models folder is only read, and
# is what it uses when the variable is not set). A file that is missing, or whose size or checksum is
# not the pinned one, is named and its part is not measured.
#
# Pass: the measured footprints, with the model files counted in full the way the rules count them, plus
# 430 MB for the app and the wake listener (an estimate), stay within the share the rules hold this device
# to for the longest request, and every answer is the same with and without the kept context.
#
# Exit codes: 0 pass, 1 fail, 3 something was not measured (the table says what), 2 cannot run here.
#
#   sh scripts/measure-light-profile.sh
#   FLOWSHIP_MEASURE_MODELS=/path/to/folder sh scripts/measure-light-profile.sh
export PATH="$HOME/.cargo/bin:$HOME/Library/Python/3.9/bin:$PATH"
cd "$(dirname "$0")/.." || exit 2

if [ "$(uname -s)" != "Darwin" ] || [ "$(uname -m)" != "arm64" ]; then
  echo "This measures Apple silicon with Metal. It cannot run on $(uname -s) $(uname -m)."
  exit 2
fi

MODELS="${FLOWSHIP_MEASURE_MODELS:-$HOME/Library/Application Support/FlowShip/models}"
# The pinned files, from apps/desktop/src-tauri/src/models.rs (a test keeps this list in step with it).
SPEECH_FILE="parakeet-tdt-0.6b-v2-Q4_K_M.gguf"; SPEECH_BYTES=475491840; SPEECH_SHA="4853f9653f641d376e6f7de65d73c7a34a73677704a606727bf51acc83f999f3"
VAD_FILE="silero-vad-v6.2-F32.gguf"; VAD_BYTES=1241056; VAD_SHA="0d871a800c420fdd5d1b17a3aea4296d1c39608f0ff4a9295eb76457eb1c88e6"
LLM_FILE="Qwen3-1.7B-Q4_K_M.gguf"; LLM_BYTES=1107409472; LLM_SHA="b139949c5bd74937ad8ed8c8cf3d9ffb1e99c866c823204dc42c0d91fa181897"
CACHE="1536,3072"; REQUEST_TOKENS=4096
SPEECH_WEIGHTS_MB=455; LLM_WEIGHTS_MB=1056; APP_AND_WAKE_MB=430

CHIP="$(sysctl -n machdep.cpu.brand_string 2>/dev/null)"
MEMORY_GB="$(( $(sysctl -n hw.memsize 2>/dev/null) / 1073741824 ))"
echo "Light profile, measured on: $CHIP, $MEMORY_GB GB"
echo "Standing in for: MacBook Neo (A18 Pro, 8 GB), preference \"Longest battery\""
echo "NOT VERIFIED ON HARDWARE"
echo
echo "Models folder: $MODELS"
echo "It expects these files there (name, size in bytes, SHA-256):"
echo "  $SPEECH_FILE  $SPEECH_BYTES  $SPEECH_SHA"
echo "  $VAD_FILE  $VAD_BYTES  $VAD_SHA"
echo "  $LLM_FILE  $LLM_BYTES  $LLM_SHA"
echo

# A model counts as there when the file has exactly the pinned size and checksum.
check() {
  [ "$(stat -f %z "$MODELS/$1" 2>/dev/null)" = "$2" ] || return 1
  [ "$(shasum -a 256 "$MODELS/$1" 2>/dev/null | cut -d' ' -f1)" = "$3" ]
}
MISSING=""
check "$SPEECH_FILE" "$SPEECH_BYTES" "$SPEECH_SHA" || MISSING="$MISSING\n  $SPEECH_FILE (speech model, 475 MB)"
check "$VAD_FILE" "$VAD_BYTES" "$VAD_SHA" || MISSING="$MISSING\n  $VAD_FILE (voice gate, 1.2 MB)"
check "$LLM_FILE" "$LLM_BYTES" "$LLM_SHA" || MISSING="$MISSING\n  $LLM_FILE (language model, 1.1 GB)"

# What the rules estimate for this device and choice (the fixtures table of the core tests).
ESTIMATE_LINE="$(cargo test -p flowship-core --offline device::tests::the_fixtures_table -- --nocapture 2>/dev/null | grep "MacBook Neo" | grep "| battery |")"
EST_PEAK="$(echo "$ESTIMATE_LINE" | sed -n 's/.*| \([0-9]*\) MB of \([0-9]*\) MB |.*/\1/p')"
EST_BUDGET="$(echo "$ESTIMATE_LINE" | sed -n 's/.*| \([0-9]*\) MB of \([0-9]*\) MB |.*/\2/p')"
# The same line for the moment a request of 16,384 tokens runs alone: "| long 4213 MB of 4915 MB |".
EST_LONG_PEAK="$(echo "$ESTIMATE_LINE" | sed -n 's/.*| long \([0-9]*\) MB of \([0-9]*\) MB |.*/\1/p')"
EST_LONG_BUDGET="$(echo "$ESTIMATE_LINE" | sed -n 's/.*| long \([0-9]*\) MB of \([0-9]*\) MB |.*/\2/p')"

SPEECH_FP=""; SPEECH_PEAK=""; LLM_PEAK=""; ANSWERS=""

if check "$SPEECH_FILE" "$SPEECH_BYTES" "$SPEECH_SHA" && check "$VAD_FILE" "$VAD_BYTES" "$VAD_SHA"; then
  echo "Measuring the speech model (asr_bench, the gate on, warmed up)..."
  OUT="$(sh scripts/heavy.sh cargo run -q -p flowship --offline --example asr_bench -- "$MODELS/$SPEECH_FILE" apps/desktop/engine/Tests/fixtures --vad "$MODELS/$VAD_FILE" --warmup 2>&1)"
  LINE="$(echo "$OUT" | grep "^memory: ")"
  SPEECH_FP="$(echo "$LINE" | sed -n 's/.*footprint now \([0-9]*\) MB.*/\1/p')"
  SPEECH_PEAK="$(echo "$LINE" | sed -n 's/.*peak footprint \([0-9]*\) MB.*/\1/p')"
  [ -n "$SPEECH_PEAK" ] || { echo "The speech benchmark gave no memory line:"; echo "$OUT" | tail -5; }
fi

if check "$LLM_FILE" "$LLM_BYTES" "$LLM_SHA"; then
  echo "Measuring Flow's model (flowship-llm, kept context $CACHE, requests up to $REQUEST_TOKENS tokens, with and without the kept context)..."
  if sh scripts/heavy.sh cargo build -q -p flowship-llm --offline 2>/dev/null; then
    RESULT="$(node scripts/measure-light-worker.mjs target/debug/flowship-llm "$MODELS/$LLM_FILE" "$CACHE" "$REQUEST_TOKENS" 2>&1)"
    LLM_PEAK="$(echo "$RESULT" | sed -n 's/.*"peak":\([0-9]*\).*/\1/p')"
    LLM_REST="$(echo "$RESULT" | sed -n 's/.*"atRest":\([0-9]*\).*/\1/p')"
    LLM_LOAD="$(echo "$RESULT" | sed -n 's/.*"loadMs":\([0-9]*\).*/\1/p')"
    CONTEXTS="$(echo "$RESULT" | sed -n 's/.*"contexts":\(\[[0-9,]*\]\).*/\1/p')"
    ANSWERS="$(echo "$RESULT" | sed -n 's/.*"identical":\(true\|false\).*/\1/p')"
    [ -n "$LLM_PEAK" ] || { echo "The worker gave no memory figure:"; echo "$RESULT" | tail -3; }
  else
    echo "flowship-llm did not build here."
  fi
fi

echo
echo "                              measured (footprint)              estimate in the rules"
[ -n "$SPEECH_PEAK" ] && echo "  speech model + gate         ${SPEECH_FP} MB now, ${SPEECH_PEAK} MB peak         629 MB (footprint plus the 455 MB of weights)" || echo "  speech model + gate         not measured"
[ -n "$LLM_PEAK" ] && echo "  Flow's model, 1.7B          ${LLM_REST} MB at rest, ${LLM_PEAK} MB peak, loaded in ${LLM_LOAD} ms; contexts used ${CONTEXTS}" || echo "  Flow's model, 1.7B          not measured"
echo "  system voice                0 MB (the system's own service)   0 MB"
echo "  app and wake listener       not measured here                 ${APP_AND_WAKE_MB} MB (estimate)"

STATUS=0
if [ -n "$SPEECH_PEAK" ] && [ -n "$LLM_PEAK" ]; then
  TOTAL=$((SPEECH_PEAK + SPEECH_WEIGHTS_MB + LLM_PEAK + LLM_WEIGHTS_MB + APP_AND_WAKE_MB))
  echo
  echo "  total with the weights counted in full: ${TOTAL} MB"
  echo "  the rules' estimate for this device:    ${EST_PEAK} MB with a request of 4,096 tokens beside the kept context (budget for \"Longest battery\" on 8 GB: ${EST_BUDGET} MB)"
  echo "                                          ${EST_LONG_PEAK} MB with the longest request alone, the kept context let go (budget for that moment: ${EST_LONG_BUDGET} MB)"
  # The measured peak includes the dictation of about 20,000 characters, which needs the longest context alone.
  if [ -n "$EST_LONG_BUDGET" ] && [ "$TOTAL" -le "$EST_LONG_BUDGET" ]; then
    echo "  memory: PASS (within the budget for the longest request)"
  else
    echo "  memory: FAIL (over the budget for the longest request, or the budget could not be read)"
    STATUS=1
  fi
  case "$CONTEXTS" in
    *3072*) echo "  the kept context grew to 3,072 tokens: yes" ;;
    *) echo "  the kept context grew to 3,072 tokens: NO (the longer request did not reach it)"; STATUS=1 ;;
  esac
  if [ "$ANSWERS" = "true" ]; then
    echo "  answers identical with and without the kept context at 1,536/3,072: PASS"
  else
    echo "  answers identical with and without the kept context at 1,536/3,072: FAIL ($RESULT)"
    STATUS=1
  fi
fi
echo
if [ -n "$MISSING" ]; then
  printf "Not measured, because these are missing or are not the pinned files (this script downloads nothing):$MISSING\n"
  echo "Get them in FlowShip (Settings, Speech engine and models, and Polish model), or copy the files into a"
  echo "folder and set FLOWSHIP_MEASURE_MODELS to it."
  echo "RESULT: incomplete. NOT VERIFIED ON HARDWARE."
  exit 3
fi
if [ -z "$SPEECH_PEAK" ] || [ -z "$LLM_PEAK" ]; then
  echo "RESULT: incomplete. NOT VERIFIED ON HARDWARE."
  exit 3
fi
if [ "$STATUS" -ne 0 ]; then
  echo "RESULT: FAIL on $CHIP, $MEMORY_GB GB. NOT VERIFIED ON HARDWARE."
  exit 1
fi
echo "RESULT: pass on $CHIP, $MEMORY_GB GB. NOT VERIFIED ON HARDWARE (a real MacBook Neo has not been used)."
