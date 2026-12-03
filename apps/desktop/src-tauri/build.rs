//! Build script for the FlowShip app crate.
//!
//! 1. On macOS targets, builds the Swift engine (`apps/desktop/engine`) with
//!    SwiftPM and copies it to `binaries/flowship-engine-<target triple>`, the
//!    name Tauri expects for the `externalBin` sidecar. In a debug profile a
//!    failed Swift build leaves a small placeholder script instead, so the Rust
//!    side still builds and the app reports that the engine is missing. In a
//!    release profile a failed Swift build fails the build.
//!    Set `FLOWSHIP_SKIP_ENGINE_BUILD=1` to skip the Swift build (a placeholder
//!    is written only when no engine binary exists yet).
//! 2. On macOS targets, builds the Phonon voice worker (`crates/flowship-voice`,
//!    D73) with a nested `cargo build` into its own target folder (the outer
//!    build holds the lock on the shared one) and copies it to
//!    `binaries/flowship-voice-<target triple>`, the second `externalBin`
//!    sidecar. Without the `phonon-tts` feature, or with
//!    `FLOWSHIP_SKIP_VOICE_BUILD=1`, a placeholder stands in. A failed build
//!    leaves the placeholder in a debug profile (Flow then speaks with the Mac
//!    voice) and fails a release build.
//! 3. Detects the tray icon PNGs. When both exist they are embedded; otherwise
//!    the app draws a simple fallback icon at runtime.
//! 4. Runs `tauri_build::build()`.

use std::env;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

fn main() {
    println!("cargo::rustc-check-cfg=cfg(flowship_tray_png)");
    println!("cargo::rustc-check-cfg=cfg(flowship_tray_png_2x)");
    let target = env::var("TARGET").unwrap_or_default();
    println!("cargo::rustc-env=FLOWSHIP_TARGET_TRIPLE={target}");

    let manifest_dir = PathBuf::from(env::var("CARGO_MANIFEST_DIR").unwrap_or_else(|_| ".".into()));
    tray_icons(&manifest_dir);

    if env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("macos") {
        engine(&manifest_dir, &target);
        voice_worker(&manifest_dir, &target);
    }

    tauri_build::build();
}

fn tray_icons(manifest_dir: &Path) {
    let dir = manifest_dir.join("icons").join("tray");
    // Watch whichever folder exists so adding the PNGs later triggers a rebuild.
    for watch in [dir.clone(), manifest_dir.join("icons")] {
        if watch.exists() {
            println!("cargo::rerun-if-changed={}", watch.display());
            break;
        }
    }
    if dir.join("tray-idle.png").is_file() && dir.join("tray-listening.png").is_file() {
        println!("cargo::rustc-cfg=flowship_tray_png");
    }
    // The menu bar draws icons 18 pt tall, so the 36 px versions stay crisp on Retina screens.
    if dir.join("tray-idle@2x.png").is_file() && dir.join("tray-listening@2x.png").is_file() {
        println!("cargo::rustc-cfg=flowship_tray_png_2x");
    }
}

const PLACEHOLDER: &str = r#"#!/bin/sh
# Placeholder written by apps/desktop/src-tauri/build.rs because the Swift engine
# could not be built. FlowShip starts, reports that the speech engine is missing,
# and keeps everything else working. Rebuild after fixing the Swift build.
echo '{"id":null,"error":{"code":"engine_not_built","message":"The FlowShip speech engine was not built. Install the Xcode Command Line Tools, then rebuild FlowShip."}}'
exit 1
"#;

fn engine(manifest_dir: &Path, target: &str) {
    let engine_dir = manifest_dir.join("..").join("engine");
    // SwiftPM 6.4 recompiles on about every other no-op build, so only run it when these change.
    println!("cargo::rerun-if-changed={}", engine_dir.join("Package.swift").display());
    println!("cargo::rerun-if-changed={}", engine_dir.join("Sources").display());
    println!("cargo::rerun-if-changed={}", engine_dir.join("Support").join("Info.plist").display());
    println!("cargo::rerun-if-env-changed=FLOWSHIP_SKIP_ENGINE_BUILD");

    let binaries = manifest_dir.join("binaries");
    let dest = binaries.join(format!("flowship-engine-{target}"));
    let release = env::var("PROFILE").as_deref() == Ok("release");

    if let Err(e) = fs::create_dir_all(&binaries) {
        fail(release, &format!("could not create {}: {e}", binaries.display()));
        return;
    }

    if env::var("FLOWSHIP_SKIP_ENGINE_BUILD").is_ok_and(|v| !v.is_empty() && v != "0") {
        if release {
            panic!("FLOWSHIP_SKIP_ENGINE_BUILD is set, but a release build needs the Swift engine.");
        }
        if !dest.exists() {
            write_placeholder(&dest);
        }
        println!("cargo::warning=Skipped the Swift engine build (FLOWSHIP_SKIP_ENGINE_BUILD is set).");
        return;
    }

    match build_swift(&engine_dir, release) {
        Ok(product) => {
            if let Err(e) = fs::copy(&product, &dest) {
                fail(release, &format!("could not copy {} to {}: {e}", product.display(), dest.display()));
                if !dest.exists() {
                    write_placeholder(&dest);
                }
            } else if release {
                // Local symbols are not needed at run time; stripping roughly halves the size.
                match Command::new("strip").arg("-x").arg(&dest).status() {
                    Ok(s) if s.success() => {}
                    Ok(s) => println!("cargo::warning=strip -x on the engine exited with {s}; keeping it unstripped"),
                    Err(e) => println!("cargo::warning=could not run strip on the engine ({e}); keeping it unstripped"),
                }
            }
        }
        Err(message) => {
            fail(release, &message);
            // Keep a previously built engine if there is one; otherwise leave a placeholder.
            if !dest.exists() || is_placeholder(&dest) {
                write_placeholder(&dest);
            }
        }
    }
}

/// Runs `swift build` and returns the path of the built executable.
fn build_swift(engine_dir: &Path, release: bool) -> Result<PathBuf, String> {
    if !engine_dir.join("Package.swift").is_file() {
        return Err(format!("no Swift package at {}", engine_dir.display()));
    }
    let config = if release { "release" } else { "debug" };
    let package = engine_dir.to_string_lossy().to_string();

    let status = Command::new("swift")
        .args(["build", "-c", config, "--package-path", &package])
        // Cargo's own variables mean nothing to SwiftPM; keep its environment clean.
        .env_remove("RUSTFLAGS")
        .env_remove("CARGO_ENCODED_RUSTFLAGS")
        .status()
        .map_err(|e| format!("could not run `swift build` ({e}); install the Xcode Command Line Tools"))?;
    if !status.success() {
        return Err(format!("`swift build -c {config}` failed with {status}"));
    }

    let output = Command::new("swift")
        .args(["build", "-c", config, "--package-path", &package, "--show-bin-path"])
        .output()
        .map_err(|e| format!("could not ask SwiftPM for its output folder: {e}"))?;
    if !output.status.success() {
        return Err("`swift build --show-bin-path` failed".to_string());
    }
    let bin_dir = PathBuf::from(String::from_utf8_lossy(&output.stdout).trim());
    let product = bin_dir.join("flowship-engine");
    if product.is_file() {
        Ok(product)
    } else {
        Err(format!("SwiftPM reported success but {} does not exist", product.display()))
    }
}

const VOICE_PLACEHOLDER: &str = r#"#!/bin/sh
# Placeholder written by apps/desktop/src-tauri/build.rs: this build has no Phonon
# voice worker, so FlowShip speaks Agent replies with the Mac voice instead.
exit 1
"#;

fn voice_worker(manifest_dir: &Path, target: &str) {
    let workspace = manifest_dir.join("..").join("..").join("..");
    println!("cargo::rerun-if-changed={}", workspace.join("crates").join("flowship-voice").display());
    println!("cargo::rerun-if-changed={}", workspace.join("Cargo.lock").display());
    println!("cargo::rerun-if-changed={}", workspace.join("Cargo.toml").display());
    println!("cargo::rerun-if-env-changed=FLOWSHIP_SKIP_VOICE_BUILD");

    let binaries = manifest_dir.join("binaries");
    let dest = binaries.join(format!("flowship-voice-{target}"));
    let release = env::var("PROFILE").as_deref() == Ok("release");
    if let Err(e) = fs::create_dir_all(&binaries) {
        fail_voice(release, &format!("could not create {}: {e}", binaries.display()));
        return;
    }
    let placeholder = || {
        if !dest.exists() || is_placeholder(&dest) {
            write_script(&dest, VOICE_PLACEHOLDER);
        }
    };
    if env::var_os("CARGO_FEATURE_PHONON_TTS").is_none() {
        // Tauri still expects the sidecar file. A worker from a build with the
        // feature stays (this build never starts it), so switching features back
        // does not leave the other build with a placeholder.
        placeholder();
        return;
    }
    if env::var("FLOWSHIP_SKIP_VOICE_BUILD").is_ok_and(|v| !v.is_empty() && v != "0") {
        if release {
            panic!("FLOWSHIP_SKIP_VOICE_BUILD is set, but a release build with phonon-tts needs the voice worker.");
        }
        placeholder();
        println!("cargo::warning=Skipped the voice worker build (FLOWSHIP_SKIP_VOICE_BUILD is set).");
        return;
    }
    match build_voice(&workspace, target, release) {
        Ok(product) => {
            if let Err(e) = fs::copy(&product, &dest) {
                fail_voice(release, &format!("could not copy {} to {}: {e}", product.display(), dest.display()));
                placeholder();
            } else if release {
                match Command::new("strip").arg("-x").arg(&dest).status() {
                    Ok(s) if s.success() => {}
                    Ok(s) => println!("cargo::warning=strip -x on the voice worker exited with {s}; keeping it unstripped"),
                    Err(e) => println!("cargo::warning=could not run strip on the voice worker ({e}); keeping it unstripped"),
                }
            }
        }
        Err(message) => {
            fail_voice(release, &message);
            // Keep a previously built worker if there is one; otherwise leave the placeholder.
            placeholder();
        }
    }
}

/// Builds flowship-voice with the same cargo, profile, and target, in its own
/// target folder, and returns the built executable.
fn build_voice(workspace: &Path, target: &str, release: bool) -> Result<PathBuf, String> {
    let cargo = env::var_os("CARGO").unwrap_or_else(|| "cargo".into());
    // OUT_DIR sits under <target dir>/[<triple>/]<profile>/build/; the worker gets
    // its own folder beside the profile folders.
    let out_dir = PathBuf::from(env::var_os("OUT_DIR").ok_or("OUT_DIR is not set")?);
    let build_dir = out_dir.ancestors().find(|p| p.file_name().is_some_and(|n| n == "build")).ok_or("unexpected OUT_DIR")?;
    let target_dir = build_dir.parent().and_then(Path::parent).ok_or("unexpected OUT_DIR")?.join("flowship-voice-build");
    let build = |offline: bool| {
        let mut command = Command::new(&cargo);
        command
            .current_dir(workspace)
            .args(["build", "--locked", "-p", "flowship-voice", "--target", target, "--target-dir"])
            .arg(&target_dir)
            // Clippy's wrapper belongs to the outer build; under it the worker would rebuild on every switch.
            .env_remove("RUSTC_WORKSPACE_WRAPPER");
        if release {
            command.arg("--release");
        }
        if offline {
            command.arg("--offline");
        }
        command.status()
    };
    // Build scripts cannot see whether the outer build is offline. Try without the
    // network first (everything is usually cached), then let cargo fetch what is missing.
    let status = match build(true) {
        Ok(s) if s.success() => s,
        _ => build(false).map_err(|e| format!("could not run cargo for the voice worker ({e})"))?,
    };
    if !status.success() {
        return Err(format!("`cargo build -p flowship-voice` failed with {status}"));
    }
    let product = target_dir.join(target).join(if release { "release" } else { "debug" }).join("flowship-voice");
    if product.is_file() { Ok(product) } else { Err(format!("cargo reported success but {} does not exist", product.display())) }
}

fn fail_voice(release: bool, message: &str) {
    if release {
        panic!("FlowShip voice worker build failed: {message}");
    }
    println!("cargo::warning=FlowShip voice worker build failed: {message}. Flow will speak with the Mac voice until it builds.");
}

fn fail(release: bool, message: &str) {
    if release {
        panic!("FlowShip engine build failed: {message}");
    }
    println!("cargo::warning=FlowShip engine build failed: {message}. A placeholder engine is used; dictation will not work until the Swift engine builds.");
}

fn is_placeholder(path: &Path) -> bool {
    fs::read(path).map(|bytes| bytes.starts_with(b"#!/bin/sh")).unwrap_or(false)
}

fn write_placeholder(path: &Path) {
    write_script(path, PLACEHOLDER);
}

fn write_script(path: &Path, script: &str) {
    if let Err(e) = fs::write(path, script) {
        println!("cargo::warning=could not write the placeholder at {}: {e}", path.display());
        return;
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        if let Err(e) = fs::set_permissions(path, fs::Permissions::from_mode(0o755)) {
            println!("cargo::warning=could not make the placeholder at {} executable: {e}", path.display());
        }
    }
}
