#!/usr/bin/env node
// Check 9.3: the Windows bundle is configured (idea 9). Reads the config and
// the code that ships it; builds nothing. The real proof is the release job on
// windows-latest (see docs/flow-upgrade/owner-steps-windows.md).
//
// - Installer: tauri.conf.json bundles "nsis", per user, with icon.ico.
// - Updater: updater artifacts on, a public key, an endpoint, a Windows install mode.
// - Sidecars: tauri.windows.conf.json lists the voice worker and the MCP
//   bridge (not the macOS-only Swift engine); build.rs builds them for Windows
//   targets with the .exe name Tauri expects; the app looks for them with the
//   platform's executable suffix.
// - The language model worker (W43): built for Windows with llama.cpp on the
//   processor (flowship-llm's windows-cpu feature, which build.rs turns on) and
//   shipped, but a failed build of it never fails the app's, the app does not count
//   it as available on Windows, and polish is off by default there, until the owner
//   step in docs/flow-upgrade/owner-steps-windows.md confirms it on a Windows PC.
// - Release: the release workflow builds x86_64-pc-windows-msvc on windows-latest.
// - Updates (idea 15 on Windows, W42): the Windows build makes only the NSIS installer, its updater artifact is
//   the signed installer itself (not the old zip), the app prefers the manifest's windows-x86_64-nsis entry,
//   checks that the verified bytes are a Windows program, and starts that installer per user in passive mode
//   with a restart, instead of the updater plugin. Whether the release workflows check the nsis entry and its
//   signature file is builder-updates' side: this check names it as a note, it does not fail on it.
import { existsSync, readFileSync } from 'node:fs';
import { dirname, join } from 'node:path';
import { fileURLToPath } from 'node:url';

const root = join(dirname(fileURLToPath(import.meta.url)), '..');
const app = join(root, 'apps/desktop/src-tauri');
const read = (path) => readFileSync(path, 'utf8');
const json = (path) => JSON.parse(read(path));

const problems = [];
const check = (ok, what) => {
  console.log(`${ok ? 'ok  ' : 'FAIL'} ${what}`);
  if (!ok) problems.push(what);
};

const main = json(join(app, 'tauri.conf.json'));
const win = existsSync(join(app, 'tauri.windows.conf.json')) ? json(join(app, 'tauri.windows.conf.json')) : null;
const bundle = main.bundle ?? {};

check(Array.isArray(bundle.targets) && bundle.targets.includes('nsis'), 'the bundle targets include the NSIS installer');
const nsisMode = win?.bundle?.windows?.nsis?.installMode ?? bundle.windows?.nsis?.installMode;
check(nsisMode === 'currentUser', 'the installer installs for the current user (no administrator prompt)');
check((bundle.icon ?? []).some((i) => i.endsWith('.ico') && existsSync(join(app, i))), 'a Windows icon (.ico) is listed and exists');
check(bundle.createUpdaterArtifacts === true, 'updater artifacts are created');
const updater = main.plugins?.updater ?? {};
check(typeof updater.pubkey === 'string' && updater.pubkey.length > 40, 'the updater has a public key');
check(Array.isArray(updater.endpoints) && updater.endpoints.length > 0, 'the updater has an endpoint');
check(['passive', 'basicUi', 'quiet'].includes(updater.windows?.installMode), 'the updater has a Windows install mode');

check(win !== null, 'tauri.windows.conf.json exists');
const bins = win?.bundle?.externalBin ?? [];
for (const name of ['flowship-voice', 'flowship-mcp']) {
  check(bins.includes(`binaries/${name}`), `the Windows bundle ships ${name}`);
}
const build = read(join(app, 'build.rs'));
const llmMain = read(join(root, 'crates/flowship-llm/src/main.rs'));
const llmCargo = read(join(root, 'crates/flowship-llm/Cargo.toml'));
check(
  /#\[cfg\(any\(target_os = "macos", all\(windows, feature = "windows-cpu"\)\)\)\]\s*mod llama;/.test(llmMain) && /windows-cpu = \["dep:llama-cpp-2"\]/.test(llmCargo),
  'the language model worker has a Windows build: llama.cpp on the processor (windows-cpu)',
);
check(bins.includes('binaries/flowship-llm'), 'the Windows bundle ships flowship-llm');
check(/const LLM_WINDOWS: Sidecar = Sidecar \{[^}]*features: "windows-cpu",\s*required: false,/.test(build) && /target_os_is_windows \{\s*sidecar\(&manifest_dir, &target, &LLM_WINDOWS\)/.test(build), 'build.rs builds it for Windows, and a failed build of it never fails a release');
check(/crt-static/.test(build) && /LLAMA_STATIC_CRT/.test(build), 'the Windows workers carry their C runtime (no Visual C++ runtime needed on the PC)');
const llm = read(join(app, 'src/llm.rs'));
check(
  /pub const RUNS_HERE: bool = cfg!\(target_os = "macos"\);/.test(llm) && /if !RUNS_HERE \{\s*return None;/.test(llm),
  'the app does not use the worker on Windows yet (until the owner step confirms it)',
);
check(/polish_model: if windows \{ "off"\.into\(\) \}/.test(read(join(app, 'src/settings.rs'))), 'polish is off by default on Windows');
check(!bins.some((b) => b.includes('flowship-engine')), 'the Windows bundle does not list the macOS-only Swift engine');
check(!(main.bundle?.externalBin ?? []).length, 'tauri.conf.json lists no sidecars for every system (each system lists its own)');

check(/target_os == "macos" \|\| target_os_is_windows/.test(build) && /sidecar\(&manifest_dir, &target, &MCP\)/.test(build), 'build.rs builds the voice worker and the MCP bridge for Windows targets');
check(/\.exe/.test(build) && /exe_suffix\(\)/.test(build), 'build.rs names Windows workers <name>-<triple>.exe');
for (const [file, name] of [
  ['src/voice/phonon.rs', 'flowship-voice'],
  ['src/mcp/mod.rs', 'flowship-mcp'],
]) {
  const source = read(join(app, file));
  check(source.includes(`format!("${name}{}", std::env::consts::EXE_SUFFIX)`), `${file} finds ${name}.exe next to the app`);
}

const release = read(join(root, '.github/workflows/release.yml'));
check(/windows-latest/.test(release) && /x86_64-pc-windows-msvc/.test(release), 'the release workflow builds Windows x64 on windows-latest');

// Updates on Windows (W42).
check(JSON.stringify(win?.bundle?.targets) === JSON.stringify(['nsis']), 'the Windows build makes only the NSIS installer');
check(bundle.createUpdaterArtifacts === true, 'the updater artifact is the signed installer itself (createUpdaterArtifacts true, not the old zip)');
const updaterRs = read(join(app, 'src/updater.rs'));
check(/cfg!\(target_os = "windows"\) \{\s*Some\("nsis"\)/.test(updaterRs), 'the app prefers the windows-x86_64-nsis entry of the update manifest');
check(/#\[cfg\(target_os = "windows"\)\]\s*return run_windows_installer\(/.test(updaterRs), 'the Windows install starts the verified installer itself, not the updater plugin');
const installerRs = read(join(app, 'src/updater/installer.rs'));
check(/pub const ARGS: \[&str; 4\] = \["\/P", "\/UPDATE", "\/R", "\/ARGS"\];/.test(installerRs) && updater.windows?.installMode === 'passive', 'the installer runs passive (progress only, no questions), as an update, and starts FlowShip again');
const windowsRs = read(join(app, 'src/updater/windows.rs'));
check(/share_mode\(FILE_SHARE_READ\)/.test(windowsRs) && /on_disk != bytes/.test(windowsRs), 'the installer started is the verified file, held so nothing can change it');
check(/installer::is_windows_program\(&bytes\)/.test(updaterRs), 'a package that verifies but is not a Windows program is never started');
check(/reloadWords\(onWindows\(\)/.test(read(join(root, 'apps/desktop/src/routes/main/update-dialog.tsx'))), 'the Reload dialog does not promise going back on Windows');
for (const [file, text] of [
  ['.github/workflows/release.yml', release],
  ['.github/workflows/dev-release.yml', read(join(root, '.github/workflows/dev-release.yml'))],
]) {
  const ok = /windows-x86_64-nsis/.test(text);
  console.log(`${ok ? 'ok  ' : 'note'} ${file} ${ok ? 'checks' : 'does not check yet'} the windows-x86_64-nsis manifest entry (builder-updates' file; the lines are in docs/flow-upgrade/owner-steps-windows.md)`);
}

if (problems.length) {
  console.log(`\n${problems.length} problem(s). The Windows bundle is not ready.`);
  process.exit(1);
}
console.log('\nThe Windows bundle is configured. Not verified on hardware: the release job on windows-latest is the first real build.');
