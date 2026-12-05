#!/bin/sh
# Check 9.1: type-checks FlowShip's Windows code on this Mac against the real
# Windows target (x86_64-pc-windows-msvc) and the real `windows` crate.
#
# Windows cannot run here, and the network blocks GitHub, so the windows-latest
# job in GitHub Actions is the real proof. This is the closest substitute:
#
# - `cargo check --target x86_64-pc-windows-msvc` on the whole app crate (with
#   its tests and default features), the Flow MCP bridge, the voice worker, and
#   flowship-core. Every `cfg(windows)` line is resolved and type-checked by
#   rustc, exactly as on Windows. Nothing is linked and nothing runs.
# - Crates with C or C++ build scripts (ring, SQLite, transcribe.cpp) need a
#   Windows C toolchain that this Mac does not have. A stand-in compiler,
#   archiver and resource compiler write empty outputs, so those build scripts
#   finish; type checks never read their outputs. transcribe.cpp gets an empty
#   install prefix (TRANSCRIBE_DIR) for the same reason.
# - The sidecar builds in build.rs are skipped (placeholders), since a nested
#   Windows build would need the MSVC linker.
# - flowship-llm is checked without its windows-cpu feature: llama.cpp's own
#   build (cmake, bindgen against the Windows headers, MSVC) cannot run here.
#   With the feature (W43), the worker's Windows build is the same llama code
#   the Mac build compiles, plus a thread count; its first proof is the
#   windows-latest CI job (tests/windows_llm_worker.rs). Flow's on-device
#   model does not run in FlowShip on Windows yet.
#
# Passing means "type-checks", not "works": label every result
# "not verified on hardware".
set -eu
export PATH="$HOME/.cargo/bin:$HOME/Library/Python/3.9/bin:$PATH"
root=$(cd "$(dirname "$0")/.." && pwd)
cd "$root"
target=x86_64-pc-windows-msvc

if ! rustup target list --installed 2>/dev/null | grep -qx "$target"; then
  echo "Adding the Rust standard library for $target (from static.rust-lang.org)."
  rustup target add "$target"
fi

tools="$root/target/windows-check-tools"
mkdir -p "$tools/transcribe/lib"
cat > "$tools/stand-in" <<'EOF'
#!/bin/sh
# Stand-in for cl, clang, lib, and llvm-rc during type checks: writes an empty
# file wherever the real tool would write its output and compiles nothing.
prev=""
for arg in "$@"; do
  case "$prev" in
    -o|/Fo|-Fo|/fo|-fo) : > "$arg" 2>/dev/null ;;
  esac
  case "$arg" in
    "/?") echo "OVERVIEW: LLVM Resource Converter (stand-in for type checks)"; echo "  /no-preprocess"; exit 0 ;;
    -E) echo "stand-in"; exit 0 ;;
    --version) echo "clang version 18.0.0 (stand-in for type checks)"; exit 0 ;;
    /Fo?*|-Fo?*) : > "${arg#?Fo}" 2>/dev/null ;;
    /OUT:*|-OUT:*|-out:*|/out:*) : > "${arg#*:}" 2>/dev/null ;;
  esac
  prev="$arg"
done
exit 0
EOF
chmod +x "$tools/stand-in"
printf '{"shared":false,"lib_dir":"lib","libraries":[],"system_libs":[],"frameworks":[],"link_flags":[]}\n' > "$tools/transcribe/lib/transcribe-link.json"

export CC_x86_64_pc_windows_msvc="$tools/stand-in"
export CXX_x86_64_pc_windows_msvc="$tools/stand-in"
export AR_x86_64_pc_windows_msvc="$tools/stand-in"
export RC_x86_64_pc_windows_msvc="$tools/stand-in"
export TRANSCRIBE_DIR="$tools/transcribe"
export FLOWSHIP_SKIP_ENGINE_BUILD=1 FLOWSHIP_SKIP_VOICE_BUILD=1 FLOWSHIP_SKIP_MCP_BUILD=1 FLOWSHIP_SKIP_LLM_BUILD=1

# The small crates pass clippy with warnings denied, as in CI. The app crate
# must compile with every target (lib, tests, examples), and no warning may
# point into a Windows file; warnings elsewhere are listed, not fatal (CI
# does not lint the app crate on any system).
lint="cargo clippy --offline --target $target --all-targets"
status=0
run() {
  echo "== $*"
  if ! "$@"; then status=1; fi
}
run $lint -p flowship-core -- -D warnings
run $lint -p flowship-mcp -- -D warnings
run $lint -p flowship-voice -- -D warnings
# flowship-llm has a clippy finding in shared code (not Windows code): compile only, without windows-cpu (see above).
run cargo check --offline --target $target --all-targets -p flowship-llm

# The app crate is heavy: one such build at a time across worktrees.
echo "== $lint -p flowship"
log="$tools/app.log"
if ! sh scripts/heavy.sh $lint -p flowship --message-format short > "$log" 2>&1; then
  grep -E "error" "$log" | head -40
  status=1
fi
windows_files='src/(platform/windows|uia/windows|mcp/pipe|mcp/chrome_pipe|sounds/windows|look/windows|knowledge/windows|updater/windows|updater/installer)'
if grep -E "^apps/desktop/src-tauri/$windows_files" "$log" | grep -E ": (warning|error)" ; then
  echo "Warnings or errors in Windows files (above)."
  status=1
fi

# The Windows modules that need only the standard library (kept answers, audio processing,
# sound synthesis, screen geometry, base64, what Flow knows, the device reading, bound second
# keys and the key hook's state machine, the presence rule, the vault file, Chrome's host registration) are compiled for this Mac
# and their unit tests run, so their logic is tested here too.
echo "== unit tests of the standard-library-only Windows modules (run on this Mac)"
pure="$tools/pure"
mkdir -p "$pure"
src="$root/apps/desktop/src-tauri/src/platform/windows"
{
  echo "#![allow(dead_code)]"
  for m in answers base64 chords dsp geometry keymap known nmhost rights sealed session sounds specs; do
    echo "#[path = \"$src/$m.rs\"] mod $m;"
  done
} > "$pure/lib.rs"
if rustc --edition 2024 --test "$pure/lib.rs" -o "$pure/tests" 2> "$pure/build.log" && "$pure/tests" > "$pure/run.log" 2>&1; then
  grep "test result" "$pure/run.log"
else
  cat "$pure/build.log" "$pure/run.log" 2>/dev/null | tail -30
  status=1
fi

others=$(grep -cE ": warning" "$log" || true)
echo "Warnings outside the Windows files: $others (listed in $log)"

if [ "$status" -ne 0 ]; then
  echo "Windows type check FAILED (not verified on hardware)."
  exit 1
fi
echo "Windows type check passed for flowship, flowship-mcp, flowship-voice, flowship-llm, flowship-core on $target. Type-checks only: not verified on hardware."
