# macOS code signing, TCC persistence, Gatekeeper, and release/updater practice for a Tauri v2 app without the paid Apple Developer Program (as of 2026-12-02)

Tag legend used on every claim:
- **[verified]**: primary source. This covers Apple docs, technotes, Apple DTS forum answers, Apple open-source code, Tauri official docs and source, GitHub and Homebrew official docs/changelogs, and **LOCAL** results. LOCAL means a man page or experiment on this build machine: macOS 27.2.1 (build 26B7131), arm64, Xcode Command Line Tools 27.2.0 only, `xcode-select -p` = `/Library/Developer/CommandLineTools`. LOCAL results have no URL; the command is named instead.
- **[community]**: first-hand report from a third-party developer (GitHub issue/PR, blog, forum user). Credible and specific, but not authoritative.
- **[inferred]**: my deduction, with the reason given.

Method note: local experiments were limited to the scratch directory. I deliberately did **not** create a keychain, change the keychain search list, or touch trust settings on this machine, because those are persistent user security settings. The keychain half of the self-signed recipe (Q2) is therefore assembled from the local man pages, Tauri's own CI keychain code, and community reports. It was not run end-to-end here.

---

## Q1. Do TCC grants persist across rebuilds with a stable self-signed identity, and with ad-hoc signing? What is the exact mechanism?

### Takeaway
When the user grants access, TCC stores the app's **designated requirement (DR)**, a `csreq` code-requirement blob. On every later access it checks the running code against that DR.
- **Ad-hoc** signatures have DR `cdhash H"<hash of this exact build>"`. Every rebuild or auto-update therefore invalidates Microphone/Accessibility/Input Monitoring grants. The entry can still look enabled in System Settings.
- **Self-signed** certificates get a DR of `identifier "<bundle id>" and certificate leaf|root = H"<SHA-1 of that cert>"`. Grants survive rebuilds and updates as long as the same certificate and bundle ID are used.
- **Developer ID** DRs are anchored to Apple plus the Team ID. Grants survive rebuilds and certificate renewals.
- Every switch between these identity types costs users one re-grant.

### Cited Findings
- Apple's TN3127 calls the DR the code's way of identifying itself. For privacy resources such as the microphone, macOS records the app's DR in its authorization database. On each access it checks that the current version still satisfies that recorded DR. [verified] — [TN3127 Inside Code Signing: Requirements](https://developer.apple.com/documentation/technotes/tn3127-inside-code-signing-requirements)
- TN3127: unsigned code has no DR. Ad-hoc ("Sign to Run Locally") code has a DR tied to that one specific version, so macOS cannot track its identity across versions. This is why a rebuilt test app keeps re-prompting for the microphone. [verified] — [TN3127](https://developer.apple.com/documentation/technotes/tn3127-inside-code-signing-requirements)
- Quinn "The Eskimo!" (Apple DTS), Aug 2025: macOS tracks code identity by DR. Ad-hoc code has no stable DR, so macOS cannot tell version N+1 is the "same code" as version N. He recommends a stable identity, ideally Apple-issued (Apple Development, Apple Distribution, or Developer ID). He considers ad-hoc fine for things like Homebrew but a problem for widely distributed Mac apps. [verified] — [Apple Developer Forums thread 795739](https://developer.apple.com/forums/thread/795739)
- **LOCAL experiment (macOS 27.2.1, arm64):**
  - A plain `clang` build is automatically *linker-signed* ad-hoc: `flags=0x20002(adhoc,linker-signed)`, `TeamIdentifier=not set`, and `codesign -d -r-` prints the implicit DR `# designated => cdhash H"cc626824…"`.
  - Re-signing with `codesign -s - -f -i com.example.hello` gives `cdhash H"7d18b825…"`.
  - Changing one byte of source and rebuilding gives `cdhash H"b011b302…"`, a different DR on every build. [verified LOCAL]
- Apple's open-source DR generator (`DRMaker`):
  - Ad-hoc (no certificates): no explicit DR is generated. The DR falls back to the cdhash, which matches the LOCAL `# designated => cdhash` output.
  - Non-Apple anchors: if the leaf has no Organization (O=), the DR pins the hash of the **leaf** certificate. If O= is present and shared up to the anchor (always true for a single self-signed cert that has O=), it pins the **anchor/root** certificate.
  - For a self-signed cert, leaf and root are the same certificate, so either way the DR pins that one cert's hash. [verified source; the exact `leaf`/`root` keyword is inferred from the slot logic] — [apple-oss-distributions/Security drmaker.cpp](https://github.com/apple-oss-distributions/Security/blob/main/OSX/libsecurity_codesigning/lib/drmaker.cpp)
- Nick Liu, a developer write-up (May 2026, updated Aug 2026):
  - TCC computes the caller's current code identity and tests it against the stored `csreq`. After an ad-hoc rebuild the TCC.db row and the Accessibility toggle stay in place, but access fails (AppleScript error -1719).
  - Re-signing with a Keychain-Access-created self-signed code-signing cert produced the DR `identifier "…" and certificate leaf = H"…"`, which stays constant across rebuilds and keeps the grant. [community] — [TCC pins your Accessibility grant to a cdhash](https://nick-liu.com/posts/tcc-cdhash-trap/)
- skhd.zig, a hotkey daemon needing **Accessibility + Input Monitoring**:
  - A stable self-signed identity lets TCC recognize the binary across rebuilds.
  - Wrapping it in an `.app` lets TCC key the grant by bundle ID.
  - Replacing a binary breaks the grant once its signature no longer matches the stored `csreq`. [community] — [skhd.zig docs/CODE_SIGNING.md](https://github.com/jackielii/skhd.zig/blob/main/docs/CODE_SIGNING.md)
- OpenClaw's macOS signing docs say ad-hoc signing does not keep TCC permissions across rebuilds. They advise keeping the bundle ID and signature stable and the app at a fixed path. [community] — [OpenClaw mac signing](https://docs.openclaw.ai/platforms/mac/signing.md)
- Developer ID DR, from TN3127's example:

  ```
  anchor apple generic and identifier "<id>" and (certificate leaf[field.1.2.840.113635.100.6.1.9] or certificate 1[field.1.2.840.113635.100.6.2.6] and certificate leaf[field.1.2.840.113635.100.6.1.13] and certificate leaf[subject.OU] = <TEAMID>)
  ```

  It is keyed to Apple's CA plus the Team ID, not to one certificate. Mac App Store and Developer ID variants of the same app have compatible DRs and share grants. [verified] — [TN3127](https://developer.apple.com/documentation/technotes/tn3127-inside-code-signing-requirements)
- TN3127: the Apple Development DR pins `certificate leaf[subject.CN] = "Apple Development: …"`, which is incompatible with the Developer ID DR. A Developer ID build therefore re-prompts even after an Apple Development build was granted access. [verified] — [TN3127](https://developer.apple.com/documentation/technotes/tn3127-inside-code-signing-requirements)
- Apple's TCC reset guidance:
  - Syntax: `tccutil reset <service> [bundle-id]`. Without `sudo` it affects only the current user.
  - Relevant service names: `Microphone` (paired with `NSMicrophoneUsageDescription`), `Accessibility`, `ListenEvent` (Input Monitoring), `PostEvent` (sending keystrokes), `AppleEvents` (paired with `NSAppleEventsUsageDescription`), `ScreenCapture`, and `All`. [verified] — [Apple: Resetting access to protected resources in macOS](https://developer.apple.com/documentation/xcode/resetting-access-to-protected-resources-in-macos)
- A Qt engineer's write-up: TCC works out the **responsible process** and prompts for and stores the result against it. A child process started from Terminal or an IDE therefore inherits the parent app's responsibility. `launchctl procinfo <pid> | grep responsible` shows it. [community; seen via search excerpt only, the full page did not load] — [Qt blog: The curious case of the responsible process](https://www.qt.io/blog/the-curious-case-of-the-responsible-process)
- An Apple forum thread is titled "ScreenCaptureKit permissions lost after every build — solved by switching signing identity". This is the same pattern reported for another TCC service. [community; title/summary only] — [Apple Developer Forums 819406](https://developer.apple.com/forums/thread/819406)

### Inferences
- **Self-signed persistence conditions.** These are deduced from the DR content above. Grants survive rebuilds and updates only if:
  1. The certificate never changes. A regenerated cert means a new SHA-1, a new DR and a one-time loss of grants, so create it once with long validity (e.g. 10 years) and back it up.
  2. The signing identifier equals the same `CFBundleIdentifier`.
  3. The bundle is signed as a whole.
- **Developer ID** grants should survive certificate renewal, because the DR checks the Team ID (OU) and Apple OIDs, not a certificate hash. [inferred from TN3127's DR text]
- **Identity transitions cost one re-grant per user.** Moving ad-hoc → self-signed → Developer ID changes the DR each time. A preview channel that wants grants to survive auto-updates should start with a stable (self-signed) identity rather than ad-hoc. [inferred]
- **Ad-hoc builds leave stale entries.** After a rebuild the old row still shows a toggle but no longer matches. Remove and re-add the app in System Settings, or run:
  - `tccutil reset Microphone <bundle-id>`
  - `tccutil reset Accessibility <bundle-id>`
  - `tccutil reset ListenEvent <bundle-id>` [inferred from the Apple tccutil doc plus Nick Liu's stale-row report]
- **`tauri dev` attribution.** The dev binary is a bare, linker-signed executable started by the CLI from your terminal or IDE. TCC very likely attributes Microphone/Accessibility/Input Monitoring prompts to the terminal app (Terminal, iTerm, VS Code), which is the responsible process. Grants then appear to "persist" during `tauri dev` but belong to the terminal, not the app.
  - Permission onboarding must be tested on a bundled `.app` launched from Finder or with `open`.
  - Not verified against Tauri specifically; this is deduced from the responsible-process mechanism.
- The mechanism is the same for Microphone, Accessibility and Input Monitoring (all TCC `csreq` checks). TN3127 uses the microphone as its example, and the community sources cover Accessibility and Input Monitoring. [inferred]

### Gaps
- No Apple *prose* document states the default DR for self-signed code. The claim rests on Apple's open-source `drmaker.cpp` plus community `codesign -d -r-` output. Run `codesign -d -r- Flowship.app` once to confirm whether it prints `certificate leaf = H"…"` (no O= in the subject) or `certificate root = H"…"` (O= present).
- I found no macOS 26 or 27 change that makes TCC treat non-Apple-anchored DRs differently. The newest confirmation that self-signed works is community-level (Aug 2026), and its macOS version is not stated.
- Whether TCC also keys bundled-app grants by path (OpenClaw suggests path matters) is not documented by Apple.

---

## Q2. What is the exact, prompt-free command sequence to create and use a self-signed signing identity on a dev machine?

### Takeaway
1. Use macOS's own `/usr/bin/openssl` (LibreSSL 3.3.6) to create a 10-year self-signed leaf with `extendedKeyUsage=codeSigning`, and export it as PKCS#12. LibreSSL's defaults are the legacy algorithms `security import` accepts.
2. Put it in a **dedicated password-protected keychain**: `create-keychain -p`, `set-keychain-settings` with no timeout, `unlock-keychain -p`, and `import -P … -T /usr/bin/codesign`.
3. Run `set-key-partition-list -S apple-tool:,apple:,codesign: -s -k …`. Without the `apple:` partition, codesign would trigger a key-access prompt.
4. Put the keychain on the user search list.
5. Sign by SHA-1 or CN.

**Trust settings are not needed for signing.** `security add-trusted-cert` would itself require an authentication dialog (user domain) or root/admin (admin domain), so skip it. Because the cert is untrusted, `security find-identity -v` hides it; omit `-v`.

For Tauri, set `APPLE_SIGNING_IDENTITY` to the cert's CN or SHA-1. Do **not** use `APPLE_CERTIFICATE`: Tauri's auto-detection only accepts Apple-style certificate names that also have an OU.

### Cited Findings
- `man codesign` on macOS 27.2.1, SIGNING IDENTITIES section:
  - A signing identity must live in a keychain on the user's keychain **search list**.
  - `--keychain` restricts which keychain the identity is looked up in, but the search list is still used to build the certificate chain.
  - The identity argument is matched as a substring of the certificate's common name, and multiple matches fail.
  - Exactly 40 hex digits are treated as the certificate's SHA-1.
  - `-` means ad-hoc.
  - `--deep` is deprecated for signing as of macOS 13. [verified LOCAL: `man codesign`]
- `man security` on macOS 27.2.1:
  - `create-keychain -p` sets the password non-interactively; the man page notes `-p` is insecure.
  - `set-keychain-settings`: omitting `-t` means no timeout; `-l` locks on sleep and `-u` locks after the timeout.
  - `import`: `-P` supplies the passphrase (otherwise a GUI asks), `-T` names an app allowed to use the key, and `-A` (allow any app) is marked insecure.
  - `set-key-partition-list`: the partition list is an ACL element restricting key use by code signature, changing it requires the keychain password, and `apple:` must be in the list for `/usr/bin/codesign` to use the key.
  - `find-identity -v` shows only *valid* identities.
  - `add-trusted-cert`: per-user trust changes need an authentication dialog, and admin-domain changes need root or admin authentication. [verified LOCAL: `man security`]
- **LOCAL experiment** (scratch, files deleted afterwards):
  - `/usr/bin/openssl` is **LibreSSL 3.3.6**. `openssl req -x509 -newkey rsa:2048 -nodes -days 3650 -config <cnf>` worked with the extensions `basicConstraints=critical,CA:false`, `keyUsage=critical,digitalSignature` and `extendedKeyUsage=critical,codeSigning` (`-addext` is also supported).
  - `openssl pkcs12 -export` defaulted to RC2-40 for the certificate, 3DES for the key and an SHA-1 MAC. There is **no `-legacy` flag**, and none is needed.
  - `openssl x509 -noout -fingerprint -sha1` prints the SHA-1 that `codesign -s <40-hex>` accepts. [verified LOCAL]
- OpenSSL 3.x (e.g. Homebrew) writes modern PKCS#12 that older macOS can fail to import ("MAC verification failed during PKCS12 import (wrong password?)"). Adding `-legacy` is the usual fix. One report says macOS 14.8 fails while 15.x and 26.x import modern files. [community] — [Apple Forums 810723](https://developer.apple.com/forums/thread/810723), [Apple Forums 779466](https://developer.apple.com/forums/thread/779466)
- `codesign` signs with an **untrusted** self-signed identity; `find-identity -v` hides such identities. Several projects therefore dropped `-v` and match `find-identity -p codesigning` output instead. One project reports signing and verification both pass with an identity that is listed as `CSSMERR_TP_NOT_TRUSTED`. [community] — [garana/local-ca #3](https://github.com/garana/local-ca/issues/3), [garana/local-ca PR #4](https://github.com/garana/local-ca/pull/4), [whisp PR #3](https://github.com/bisheshabramhacharya/whisp/pull/3), [textassist PR #96](https://github.com/GagikNav/textassist/pull/96), [Nick Liu](https://nick-liu.com/posts/tcc-cdhash-trap/)
- Tauri's own CI keychain routine (`tauri-macos-sign`, used when `APPLE_CERTIFICATE` is set):
  1. Creates a keychain at `~/Library/Keychains/<random16>.keychain-db` with a random password.
  2. Unlocks it and runs `set-keychain-settings -t 3600 -u`.
  3. Imports the cert with `-f pkcs12 -t agg -T /usr/bin/codesign -T /usr/bin/pkgbuild -T /usr/bin/productbuild`.
  4. Runs `set-key-partition-list -S apple-tool:,apple:,codesign: -s -k <pw>`.
  5. Adds the keychain with `list-keychain -d user -s`.
  6. Deletes the keychain when done (on `Drop`). [verified source] — [tauri-macos-sign keychain.rs](https://github.com/tauri-apps/tauri/blob/dev/crates/tauri-macos-sign/src/keychain.rs)
- On that `APPLE_CERTIFICATE` path, Tauri finds identities with `security find-certificate -p -a -c <prefix>` for a fixed set of Apple prefixes (e.g. `Developer ID Application:`, `Apple Development:`). It takes the team from the cert's OU and **drops certs that have no OU**. If nothing is found it fails with `ResolveSigningIdentity`. A plain self-signed cert is therefore not auto-detected there. [verified source] — [identity.rs](https://github.com/tauri-apps/tauri/blob/dev/crates/tauri-macos-sign/src/keychain/identity.rs), [keychain.rs](https://github.com/tauri-apps/tauri/blob/dev/crates/tauri-macos-sign/src/keychain.rs)
- If only an identity is given (`signingIdentity` or `APPLE_SIGNING_IDENTITY`, without `APPLE_CERTIFICATE`), Tauri uses `Keychain::with_signing_identity(identity)` and runs `codesign --force -s <identity> [--options runtime] [--entitlements …]`. No `--keychain` is passed, so the identity must be on the default search list. If `APPLE_CERTIFICATE` is set *and* an identity is given, the two must match or the build errors. [verified source] — [tauri-bundler sign.rs](https://github.com/tauri-apps/tauri/blob/dev/crates/tauri-bundler/src/bundle/macos/sign.rs), [keychain.rs](https://github.com/tauri-apps/tauri/blob/dev/crates/tauri-macos-sign/src/keychain.rs)
- Tauri docs: find identities with `security find-identity -v -p codesigning`, and set the identity in `tauri.conf.json > bundle > macOS > signingIdentity` or via `APPLE_SIGNING_IDENTITY`. For a self-signed cert you must drop `-v`. [verified] — [Tauri: macOS code signing](https://v2.tauri.app/distribute/sign/macos/)
- When the key's ACL is not pre-authorized, signing pops a "codesign wants to sign using key … in your keychain" dialog. skhd.zig tells users to click Always Allow. [community] — [skhd.zig CODE_SIGNING.md](https://github.com/jackielii/skhd.zig/blob/main/docs/CODE_SIGNING.md)

### Inferences
**Recommended one-time script** [inferred: assembled from the man pages, Tauri's keychain code and the community reports above; the openssl part was LOCAL-tested, the keychain part was not run here]:

```bash
#!/usr/bin/env bash
# scripts/macos/setup-dev-signing.sh  — one time per developer Mac; no GUI prompts expected
set -euo pipefail
NAME="Flowship Local Dev Signing"                      # cert CN; keep unique among your identities
DIR="$HOME/.config/flowship-signing"; mkdir -p "$DIR"; chmod 700 "$DIR"
KC="$HOME/Library/Keychains/flowship-dev-signing.keychain-db"
[ -s "$DIR/keychain.pw" ] || { /usr/bin/openssl rand -hex 24 > "$DIR/keychain.pw"; chmod 600 "$DIR/keychain.pw"; }
KCPW="$(cat "$DIR/keychain.pw")"

# 1) 10-year self-signed leaf with codeSigning EKU (macOS /usr/bin/openssl = LibreSSL)
cat > "$DIR/cs.cnf" <<EOF
[ req ]
distinguished_name = dn
prompt             = no
x509_extensions    = v3
[ dn ]
CN = $NAME
[ v3 ]
basicConstraints     = critical,CA:false
keyUsage             = critical,digitalSignature
extendedKeyUsage     = critical,codeSigning
subjectKeyIdentifier = hash
EOF
/usr/bin/openssl req -x509 -newkey rsa:2048 -nodes -days 3650 -config "$DIR/cs.cnf" \
  -keyout "$DIR/key.pem" -out "$DIR/cert.pem"
P12PW="$(/usr/bin/openssl rand -hex 16)"
/usr/bin/openssl pkcs12 -export -inkey "$DIR/key.pem" -in "$DIR/cert.pem" -name "$NAME" \
  -out "$DIR/identity.p12" -passout "pass:$P12PW"     # Homebrew OpenSSL 3: add -legacy

# 2) dedicated keychain that does not auto-lock during the login session
security create-keychain -p "$KCPW" "$KC"
security set-keychain-settings "$KC"                   # no -t/-u/-l => no timeout, no lock on sleep
security unlock-keychain -p "$KCPW" "$KC"

# 3) non-interactive import + pre-authorize Apple tools (this is what prevents the key-access prompt)
security import "$DIR/identity.p12" -k "$KC" -f pkcs12 -P "$P12PW" -T /usr/bin/codesign
security set-key-partition-list -S apple-tool:,apple:,codesign: -s -k "$KCPW" "$KC" >/dev/null

# 4) codesign only uses identities on the user search list; keep the existing keychains
security list-keychains -d user -s "$KC" $(security list-keychains -d user | sed 's/"//g')

# 5) verify — NO -v (untrusted self-signed identities are filtered by -v)
security find-identity -p codesigning "$KC"
SHA1="$(/usr/bin/openssl x509 -in "$DIR/cert.pem" -noout -fingerprint -sha1 | sed 's/.*=//; s/://g')"
echo "export APPLE_SIGNING_IDENTITY=$SHA1"
# 6) back up identity.p12 + $P12PW in a password manager (losing it = everyone re-grants TCC), then:
rm -f "$DIR/key.pem"
```

**Per build** [inferred]:
- After a reboot or logout the keychain is locked again, so the dev script should run `security unlock-keychain -p "$(cat ~/.config/flowship-signing/keychain.pw)" ~/Library/Keychains/flowship-dev-signing.keychain-db`.
- Then run `APPLE_SIGNING_IDENTITY=<SHA1> pnpm tauri build` (or add `--bundles app` for speed; I did not verify that flag in this session).
- Check the result with `codesign -d -r- <path>/Flowship.app`. Expect `identifier "<bundle id>" and certificate leaf|root = H"<sha1>"`.
- Manual alternative: `codesign --force --options runtime --entitlements src-tauri/Entitlements.plist --sign "$SHA1" --keychain "$KC" Flowship.app`. Do not use `--deep` when signing.
- Use the 40-hex SHA-1 rather than the CN. The man page says CN substrings that match more than one identity fail, and the SHA-1 cannot be ambiguous.

Other notes [inferred]:
- Trust is deliberately omitted. Adding it would need `security add-trusted-cert -p codeSign …`, which is not prompt-free. Consequences of skipping it: `find-identity -v` and Tauri's documented `-v` command will not show the identity, and `spctl` will reject the app (Gatekeeper rejects ad-hoc apps anyway).
- Security caveat: anyone holding this private key can sign code that inherits that Mac's TCC grants for the bundle ID. Keep the key per developer and never commit it.
- Self-signed releases from CI (optional middle ground, so preview users keep grants across auto-updates):
  1. Store the `.p12` (base64) and its password as secrets.
  2. On the runner, import with the same commands into a throwaway keychain.
  3. Pass `APPLE_SIGNING_IDENTITY=<SHA1>`, and **do not** set `APPLE_CERTIFICATE` (Tauri would not detect a non-Apple cert).
  - Trade-offs: no revocation if the key leaks, Gatekeeper still blocks first launch, and switching to Developer ID later forces one re-grant.
- Tauri passes `--options runtime` by default even for ad-hoc and self-signed builds (see Q6). Local self-signed builds therefore need the audio-input entitlement, and any bundled non-system dylibs will hit library validation.

### Gaps
- The keychain half of the script was not executed on this Mac (to avoid changing the user's keychain search list). Run it once in a scratch macOS user account or VM.
- The current macOS 27 `security` man page no longer says whether `create-keychain` adds the new keychain to the search list. The explicit `list-keychains` step covers both cases.
- No Apple primary statement was found saying codesign ignores trust. The evidence is several independent community reports.
- Whether Gatekeeper shows the "Open Anyway" flow for a quarantined *self-signed* app exactly as it does for a sealed ad-hoc app was not confirmed.

---

## Q3. What must the README tell users to open an unnotarized DMG on current macOS?

### Takeaway
Since macOS 15 Sequoia, **Control-click → Open no longer bypasses Gatekeeper**. Apple's current guide (the page's version selector lists macOS 27) describes this flow:
1. Try to open the app.
2. Go to **System Settings → Privacy & Security → Security** and click **Open Anyway**. The button is offered for about an hour after the blocked attempt.
3. Authenticate with the login password, then confirm **Open**.

This only works if the bundle is properly signed (ad-hoc is enough, but it must *seal* the bundle). On Apple Silicon, an unsigned or unsealed bundle triggers the "is damaged" alert instead, which has no Open Anyway path. The fallback is `xattr -dr com.apple.quarantine /Applications/Flowship.app`, and only after the user has verified the checksum. Apple's official Homebrew cask route is no longer available to unnotarized apps.

### Cited Findings
- Apple (Aug 6, 2024): in macOS Sequoia, users can no longer Control-click to override Gatekeeper for software that isn't correctly signed or notarized. They must review it in System Settings > Privacy & Security before allowing it. [verified] — [Apple Developer News: Updates to runtime protection in macOS Sequoia](https://developer.apple.com/news/?id=saqachfa)
- Apple Mac User Guide, current page (its version selector lists macOS 27):
  - Path: System Settings → Privacy & Security → Security → Open, then **Open Anyway**.
  - The button is available for **about an hour** after the attempt to open.
  - You then enter your **login password** and click OK. [verified] — [Apple: Open a Mac app from an unknown developer](https://support.apple.com/guide/mac-help/open-a-mac-app-from-an-unknown-developer-mh40616/mac)
- Apple Support "Safely open apps on your Mac" (published May 27, 2026):
  - Try to open the app so the alert appears, then Privacy & Security → Open Anyway, then click Open in the follow-up prompt. The app is saved as an exception and later opens with a double-click.
  - Its example alert says Apple can't check the app for malicious software, with Move to Trash and Done buttons.
  - Notarization is required by default since macOS Catalina.
  - A separate alert covers apps that were modified or damaged. [verified] — [Apple Support 102445](https://support.apple.com/en-us/102445)
- Apple's Big Sur 11 release notes on Apple silicon:
  - Every native arm64 executable must be signed to run, and an ad-hoc signature is enough.
  - The toolchain linker-signs automatically, but those signatures cover only the executable, not resources.
  - Such binaries, in Apple's words, "cannot pass through Gatekeeper". [verified] — [macOS Big Sur 11.0.1 Universal Apps Release Notes](https://developer.apple.com/documentation/macos-release-notes/macos-big-sur-11_0_1-universal-apps-release-notes)
- Tauri docs: `"signingIdentity": "-"` ad-hoc signs the app. This helps on Apple Silicon, where downloaded code must be signed, but users still have to allow the app in Privacy & Security. A free Apple account cannot notarize. [verified] — [Tauri: macOS code signing](https://v2.tauri.app/distribute/sign/macos/)
- Several open-source projects in 2025–2026 report that a quarantined bundle with only linker signatures (no sealed resources), or a seal broken after signing, is reported as **"damaged"**. Ad-hoc signing the whole bundle changes the alert to the "could not verify / unidentified developer" style with **Open Anyway**. [community] — [recap PR #14](https://github.com/madebywelch/recap/pull/14), [Zenium PR #55](https://github.com/BenItBuhner/Zenium/pull/55), [core-hub PR #29](https://github.com/twuijri/core-hub/pull/29), [USB-helper #449](https://github.com/klangche/USB-helper/issues/449)
- The "damaged" alert offers no Open Anyway path and Control-click does not bypass it. The reported workaround is `xattr -dr com.apple.quarantine <app>`. [community] — [bugnet.io guide](https://bugnet.io/blog/how-to-fix-is-damaged-and-cant-be-opened-for-your-mac-game)
- Howard Oakley (Aug 10, 2024):
  - Sequoia refuses the *first* run of a quarantined, unnotarized app until the user adds a per-app exemption in Privacy & Security.
  - An ad-hoc-signed app *without* quarantine runs with no user action.
  - Stripping quarantine is a potentially dangerous workaround because it skips first-run malware checks.
  - The first-run check applies to code launched through LaunchServices with quarantine set. [community; reputable secondary] — [Eclectic Light: Gatekeeper and notarization in Sequoia](https://eclecticlight.co/2024/08/10/gatekeeper-and-notarization-in-sequoia/)
- Quinn's "Resolving Gatekeeper Problems": Gatekeeper requires notarization and otherwise blocks the app with a generic user-level message. macOS 14 added `gktool`, a minimal Gatekeeper interface. Verify signatures with `codesign -v -vvv --strict --deep MyApp.app`. [verified] — [Apple Developer Forums 706379](https://developer.apple.com/forums/thread/706379)
- Homebrew 5.0.0 (Nov 12, 2025):
  - `--no-quarantine` and `--quarantine` were deprecated.
  - Casks without code signing were deprecated.
  - Homebrew said it would **disable all Homebrew/homebrew-cask casks that fail Gatekeeper checks in September 2026**.
  - Homebrew's Acceptable Casks rules require artifacts to pass Homebrew's Gatekeeper check and forbid casks that need Gatekeeper disabled or bypassed. [verified] — [Homebrew 5.0.0](https://brew.sh/2025/11/12/homebrew-5.0.0/), [Acceptable Casks](https://docs.brew.sh/Acceptable-Casks); one cask notice gives 2026-09-01 [community] — [TomatoBar #102](https://github.com/ivoronin/TomatoBar/issues/102)
- Tauri does **not sign the DMG** when the identity is ad-hoc `-`. It does sign it with a real identity. [verified source] — [tauri-bundler dmg/mod.rs](https://github.com/tauri-apps/tauri/blob/dev/crates/tauri-bundler/src/bundle/macos/dmg/mod.rs)
- One 2026 blog claims Open Anyway lasts about an hour; this is consistent with Apple's guide. [community] — [macmdviewer](https://macmdviewer.com/blog/apple-could-not-verify-free-of-malware)

### Inferences
**Draft README section** [inferred from the sources above; dialog wording is approximate]:

> **Opening Flowship on macOS (preview builds are not notarized by Apple)**
> 1. Download `Flowship_<version>_aarch64.dmg` (Apple Silicon only). Optionally verify it with `shasum -a 256 -c SHA256SUMS.txt --ignore-missing`, or compare against the SHA-256 GitHub shows next to the asset.
> 2. Open the DMG and **drag Flowship to Applications**. Don't run it from the DMG or from Downloads.
> 3. Double-click Flowship in Applications. macOS will say it can't verify the app. Click **Done**, not Move to Trash.
> 4. Open **System Settings → Privacy & Security**, scroll to **Security**, and click **Open Anyway** next to Flowship. This button only appears for about an hour after step 3. Enter your login password, then click **Open**.
> 5. Terminal alternative, or if macOS says the app **"is damaged and can't be opened"**: run `xattr -dr com.apple.quarantine /Applications/Flowship.app`, then open it normally. Only do this for a download whose checksum you verified.
> 6. Then grant **Microphone**, **Accessibility** and **Input Monitoring** in System Settings → Privacy & Security when prompted. After an update, if a toggle is on but dictation or pasting doesn't work, remove Flowship from that list with "−" and add it again, or run `tccutil reset Accessibility <bundle-id>`, `tccutil reset ListenEvent <bundle-id>`, `tccutil reset Microphone <bundle-id>`.

Further inferences:
- **Moving to Applications first matters.** A quarantined app run from the DMG or Downloads is subject to App Translocation: a randomized read-only path. That interferes with the updater's in-place bundle swap and makes TCC entries confusing. [inferred; App Translocation was not researched in this session]
- **Always seal the bundle.** In practice, ad-hoc sign every preview build (`signingIdentity "-"`), and never use `--no-sign` for anything that is distributed. Otherwise arm64 users get the "damaged" alert with no Open Anyway path. [inferred from the Big Sur notes plus the community PRs]
- **Self-updates skip the Gatekeeper check.** Updates installed by the Tauri updater do not carry quarantine (see Q5), so users should only face the Gatekeeper flow at first install or when they manually download a new DMG. [inferred]

### Gaps
- I found no primary source describing Gatekeeper changes specific to macOS 26 Tahoe or macOS 27 beyond the Sequoia change. Apple's current guide still documents Open Anyway, but a broad search returned nothing on new 26/27 restrictions.
- I could not capture Apple-authored exact alert wording for 26/27. Community sources quote the "Apple could not verify '…' is free of malware…" style.
- Whether "Open Anyway" needs *admin* credentials for a standard (non-admin) user was not documented; Apple says only "login password".
- Whether a third-party Homebrew tap can still ship an unnotarized cask after September 2026 was not covered by the sources found.

---

## Q4. What does a release workflow look like where notarization steps activate only when secrets exist?

### Takeaway
- Run `tauri-apps/tauri-action@v1` on an **arm64 macOS 26 runner** (`macos-26`, or `macos-latest`, which now maps to macOS 26 arm64) with `--target aarch64-apple-darwin`, creating a **draft** release on tag push.
- GitHub forbids `secrets.*` directly in `if:`, so map "does the secret exist" into job-level `env` and branch on that. With no Apple secrets, build ad-hoc (`APPLE_SIGNING_IDENTITY='-'`). With them, pass `APPLE_CERTIFICATE`, `APPLE_CERTIFICATE_PASSWORD` and `APPLE_SIGNING_IDENTITY` plus either the App Store Connect API key variables or Apple ID variables.
- Tauri itself skips notarization with a warning when no notarization credentials are present. One exception: `APPLE_ID` + `APPLE_PASSWORD` without `APPLE_TEAM_ID` is a hard error.
- Upload a `SHA256SUMS.txt`, and publish the draft after all assets are attached. This is required if immutable releases are enabled.

### Cited Findings
- tauri-action README, currently `tauri-apps/tauri-action@v1`:
  - The example matrix includes `macos-latest` with `--target aarch64-apple-darwin`, `permissions: contents: write` and `GITHUB_TOKEN`.
  - `__VERSION__` in `tagName`/`releaseName` is replaced by the app version.
  - Inputs include `tagName`, `releaseName`, `releaseBody`, `releaseDraft` (default false), `prerelease`, `releaseId`, `args`, `tauriScript` (auto-detects npm/pnpm/yarn/bun), `projectPath`, `uploadUpdaterJson` (default true), `uploadUpdaterSignatures` (default true), `updaterJsonPreferNsis`, `releaseAssetNamePattern`, `uploadWorkflowArtifacts`, `retryAttempts` and `generateReleaseNotes`.
  - Outputs: `releaseId`, `releaseHtmlUrl`, `releaseUploadUrl`, `artifactPaths`, `appVersion`. [verified] — [tauri-apps/tauri-action README](https://github.com/tauri-apps/tauri-action)
- Tauri's macOS signing guide lists the variables:
  - Signing: `APPLE_CERTIFICATE` (base64 `.p12`, e.g. from `openssl base64 -A -in cert.p12`), `APPLE_CERTIFICATE_PASSWORD`, `APPLE_SIGNING_IDENTITY`.
  - Notarization via App Store Connect API key: `APPLE_API_ISSUER`, `APPLE_API_KEY`, `APPLE_API_KEY_PATH`. The key is created under Users and Access → Integrations and can be downloaded only once.
  - Notarization via Apple ID: `APPLE_ID`, `APPLE_PASSWORD` (app-specific password), `APPLE_TEAM_ID`.
  - `--skip-stapling` exists. Notarization is required with a Developer ID Application certificate, and only the Account Holder can create that certificate.
  - The guide's GHA example still pins `tauri-action@v0` and adds a manual `build.keychain` step using `KEYCHAIN_PASSWORD`. [verified] — [Tauri: macOS code signing](https://v2.tauri.app/distribute/sign/macos/)
- Tauri's credential detection (`notarize_auth`):
  - It uses the Apple ID trio if all three are set; `APPLE_ID` + `APPLE_PASSWORD` without `APPLE_TEAM_ID` returns `MissingTeamId`.
  - It uses the API key if `APPLE_API_KEY` and `APPLE_API_ISSUER` are set. Without `APPLE_API_KEY_PATH` it searches for `AuthKey_<id>.p8` in `./private_keys`, `~/private_keys`, `~/.private_keys` and `~/.appstoreconnect/private_keys`.
  - Otherwise it reports `MissingCredentials`. [verified source] — [tauri-bundler sign.rs](https://github.com/tauri-apps/tauri/blob/dev/crates/tauri-bundler/src/bundle/macos/sign.rs)
- Tauri's `app.rs` signing decision:
  - `--no-sign` skips signing and notarization, logging "Skipping signing due to --no-sign flag."
  - With no identity and no certificate, signing is silently skipped.
  - A notarization auth error other than `MissingTeamId` is logged as `skipping app notarization, …` and the build continues.
  - Nested frameworks and sidecars (`externalBin`) are signed inside-out before the bundle. [verified source] — [tauri-bundler app.rs](https://github.com/tauri-apps/tauri/blob/dev/crates/tauri-bundler/src/bundle/macos/app.rs)
- The `APPLE_CERTIFICATE` path in Tauri generates its own random keychain password. `KEYCHAIN_PASSWORD` is only for the docs' hand-rolled keychain step. [verified source] — [keychain.rs](https://github.com/tauri-apps/tauri/blob/dev/crates/tauri-macos-sign/src/keychain.rs)
- Tauri's codesign arguments are `--force -s <identity>`, plus `--options runtime` (when `hardenedRuntime` is true, for executables only), `--keychain` (when it created one) and `--entitlements`. **No explicit `--timestamp`.** [verified source] — [keychain.rs](https://github.com/tauri-apps/tauri/blob/dev/crates/tauri-macos-sign/src/keychain.rs). `man codesign` says omitting `--timestamp` gives a system-specific default, and that Apple's timestamp server may not support identities Apple did not issue. [verified LOCAL]
- DMG creation in Tauri:
  - It runs an embedded create-dmg-derived `bundle_dmg.sh`, which uses `hdiutil create/convert` (default format UDZO), `SetFile`, `bless` and `osascript`; the AppleScript drives Finder for window layout.
  - Tauri passes `--skip-jenkins`, which skips the Finder AppleScript, when `CI=true`, unless `TAURI_BUNDLER_DMG_IGNORE_CI=true`.
  - The DMG is signed only for a non-ad-hoc identity.
  - The file name is `{productName}_{version}_{arch}.dmg`, with arch one of `aarch64`, `x64` or `universal`. [verified source] — [dmg/mod.rs](https://github.com/tauri-apps/tauri/blob/dev/crates/tauri-bundler/src/bundle/macos/dmg/mod.rs), [bundle_dmg](https://github.com/tauri-apps/tauri/blob/dev/crates/tauri-bundler/src/bundle/macos/dmg/bundle_dmg)
- GitHub runners:
  - `macos-26` became GA on 2026-02-26. Labels: `macos-26` (arm64), `macos-26-intel` (x64), `macos-26-large` (x64), `macos-26-xlarge` (arm64). [verified] — [GitHub Changelog 2026-02-26](https://github.blog/changelog/2026-02-26-macos-26-is-now-generally-available-for-github-hosted-runners/)
  - The current runner-images README maps `macos-latest` to **macOS 26 arm64** (also `macos-26`, `macos-26-xlarge`) and `macos-latest-large` to macOS 26 x64. It also lists `macos-15` / `macos-15-xlarge` (arm64), `macos-15-intel` / `macos-15-large` (x64), and `xcode-27` / `xcode-27-xlarge` (arm64). macOS 14 is no longer listed. [verified] — [actions/runner-images](https://github.com/actions/runner-images)
  - The migration of `macos-latest` to macos-26 was announced for June 2026, to finish by July 15, 2026. [verified] — [runner-images #14167](https://github.com/actions/runner-images/issues/14167)
- GitHub docs: secrets cannot be referenced directly in `if:` conditionals. Set them as job-level environment variables and test those instead. [verified] — [GitHub Docs: Using secrets](https://docs.github.com/en/actions/how-tos/write-workflows/choose-what-workflows-do/use-secrets)
- GitHub release integrity:
  - Since 2025-06-03, GitHub computes and displays SHA-256 digests for uploaded release assets, exposed as `digest: "sha256:…"` in the REST API. [verified] — [GitHub Changelog 2025-06-03](https://github.blog/changelog/2025-06-03-releases-now-expose-digests-for-release-assets/). Older assets were not backfilled, so clients must handle a missing digest. [community] — [uv commit](https://app.semanticdiff.com/gh/astral-sh/uv/commit/327c2bcd8a9567f46de4f2d86a5a744968346cf7), [zen-browser #801](https://github.com/zen-browser/www/issues/801)
  - Immutable releases became GA on 2025-10-28. Assets and tag are locked after publish and the release gets a signed attestation. Verify with `gh release verify <tag>` and `gh release verify-asset <tag> <file>`. GitHub recommends creating a draft, attaching all assets, then publishing. [verified] — [GitHub Changelog 2025-10-28](https://github.blog/changelog/2025-10-28-immutable-releases-are-now-generally-available/), [gh release verify-asset](https://cli.github.com/manual/gh_release_verify-asset), [Immutable releases docs](https://docs.github.com/en/code-security/concepts/supply-chain-security/immutable-releases)
- LOCAL: `xcrun notarytool` and `xcrun stapler` exist in CLT 27.2 (`/Library/Developer/CommandLineTools/usr/bin/`). Notarizing and stapling therefore do not require full Xcode, even locally. [verified LOCAL]

### Inferences
**Workflow sketch** [inferred: assembled from the sources above; needs one dry run]:

```yaml
# .github/workflows/release.yml
name: release
on:
  push: { tags: ['v*.*.*'] }
  workflow_dispatch:
permissions:
  contents: write
jobs:
  macos-arm64:
    runs-on: macos-26                       # pin; macos-latest also = macOS 26 arm64 today
    env:
      # secrets can't be used in if: -> expose *presence* as env strings
      HAS_DEVELOPER_ID: ${{ secrets.APPLE_CERTIFICATE != '' }}
      HAS_NOTARY_KEY:   ${{ secrets.APPLE_API_KEY_P8 != '' }}
      TAURI_SIGNING_PRIVATE_KEY: ${{ secrets.TAURI_SIGNING_PRIVATE_KEY }}
      TAURI_SIGNING_PRIVATE_KEY_PASSWORD: ${{ secrets.TAURI_SIGNING_PRIVATE_KEY_PASSWORD }}
    steps:
      - uses: actions/checkout@v4
      - uses: pnpm/action-setup@v4
      - uses: actions/setup-node@v4
        with: { node-version: lts/*, cache: pnpm }
      - uses: dtolnay/rust-toolchain@stable
        with: { targets: aarch64-apple-darwin }
      - run: pnpm install --frozen-lockfile

      # A) preview: ad-hoc signed, not notarized (no Apple secrets configured)
      - name: Build + draft release (ad-hoc)
        if: env.HAS_DEVELOPER_ID != 'true'
        uses: tauri-apps/tauri-action@v1
        env:
          GITHUB_TOKEN: ${{ secrets.GITHUB_TOKEN }}
          APPLE_SIGNING_IDENTITY: '-'
        with: &release
          tagName: ${{ github.ref_name }}
          releaseName: Flowship ${{ github.ref_name }}
          releaseBody: See CHANGELOG.md and the README section "Opening on macOS".
          releaseDraft: true
          args: --target aarch64-apple-darwin

      # B) Developer ID + notarization: activates automatically once secrets exist
      - name: Materialize App Store Connect API key
        if: env.HAS_DEVELOPER_ID == 'true' && env.HAS_NOTARY_KEY == 'true'
        env: { P8: '${{ secrets.APPLE_API_KEY_P8 }}', KID: '${{ secrets.APPLE_API_KEY }}' }
        run: |
          install -d -m 700 "$RUNNER_TEMP/private_keys"
          printf '%s' "$P8" > "$RUNNER_TEMP/private_keys/AuthKey_$KID.p8"
          echo "APPLE_API_KEY_PATH=$RUNNER_TEMP/private_keys/AuthKey_$KID.p8" >> "$GITHUB_ENV"
      - name: Build + draft release (Developer ID, notarized)
        if: env.HAS_DEVELOPER_ID == 'true'
        uses: tauri-apps/tauri-action@v1
        env:
          GITHUB_TOKEN: ${{ secrets.GITHUB_TOKEN }}
          APPLE_CERTIFICATE: ${{ secrets.APPLE_CERTIFICATE }}                 # base64 .p12
          APPLE_CERTIFICATE_PASSWORD: ${{ secrets.APPLE_CERTIFICATE_PASSWORD }}
          APPLE_SIGNING_IDENTITY: ${{ secrets.APPLE_SIGNING_IDENTITY }}       # "Developer ID Application: … (TEAMID)"
          APPLE_API_ISSUER: ${{ secrets.APPLE_API_ISSUER }}
          APPLE_API_KEY: ${{ secrets.APPLE_API_KEY }}
        with: *release                                                       # (YAML anchors may need expanding; see note)

      - name: SHA-256 checksums
        env: { GH_TOKEN: '${{ secrets.GITHUB_TOKEN }}' }
        run: |
          B=src-tauri/target/aarch64-apple-darwin/release/bundle
          { (cd "$B/dmg" && shasum -a 256 *.dmg); (cd "$B/macos" && shasum -a 256 *.app.tar.gz); } > SHA256SUMS.txt
          gh release upload "${{ github.ref_name }}" SHA256SUMS.txt --clobber
```

Notes on the sketch [inferred]:
- **Why job-level `env` and not `secrets` in `if:`:** this follows GitHub's documented workaround. Tauri's own warn-and-skip also makes notarization safe when credentials are absent. Still keep the Developer ID step gated, so an ad-hoc identity is never combined with notarization variables.
- **Unverified details to check in a dry run:**
  - YAML anchors: GitHub Actions support for anchors is unverified here. If they aren't accepted, duplicate the `with:` block.
  - Precedence of `APPLE_SIGNING_IDENTITY='-'` over a config value.
  - Whether `gh release upload` can find a **draft** by tag. Otherwise use the `releaseId` output with the REST API.
  - The `--target` output path `target/aarch64-apple-darwin/release/bundle` (standard Cargo layout). The action's `artifactPaths` output is an alternative source of file paths.
- **The switch to Developer ID is configuration only**: add the secrets and nothing else changes, as long as these are already set up:
  - the same bundle identifier;
  - an entitlements file and hardened-runtime-compatible settings (Q6);
  - updater keys independent of Apple signing.
  - Consequences: existing ad-hoc or self-signed users re-grant TCC once (DR change), and get a Gatekeeper-clean app on their next *manual* download.
- **Preview channel and `releases/latest`:** GitHub's "latest release" is, as I understand it, the newest non-draft, non-prerelease release. So do not mark previews as `prerelease` if the updater endpoint is `releases/latest/download/latest.json`. Otherwise use a dedicated channel URL (see Q5). I did not fetch GitHub's definition in this session.
- **Immutable releases:** if enabled, keep `releaseDraft: true`, attach everything (DMG, `.app.tar.gz`, `.sig`, `latest.json`, `SHA256SUMS.txt`), and publish only at the end. After publishing, assets can't be replaced.
- **Optional provenance:** add build attestations (`gh attestation verify`). I did not research the `actions/attest-build-provenance` configuration in this session.

### Gaps
- I could not load the GitHub docs page itself (a socket error); the `if:` restriction is confirmed from GitHub's docs as indexed by search. I did not verify the rule that secrets are withheld from fork-triggered PR workflows. Release workflows triggered by tags are unaffected.
- No Tauri doc states the precedence between `APPLE_SIGNING_IDENTITY` and `bundle.macOS.signingIdentity`.
- I didn't confirm that codesign timestamps Developer ID signatures by default, though Tauri's successful notarizations in practice imply it does.

---

## Q5. What are the Tauri updater requirements and the key-handling best practices?

### Takeaway
- Updater signing is **mandatory and independent of Apple code signing**. It is a minisign keypair from `tauri signer generate`.
  - The **public key content** goes in `plugins.updater.pubkey`.
  - `bundle.createUpdaterArtifacts: true` produces `Flowship.app.tar.gz` plus `.sig` on macOS.
  - CI provides `TAURI_SIGNING_PRIVATE_KEY` (key content or path) and `TAURI_SIGNING_PRIVATE_KEY_PASSWORD`.
  - tauri-action uploads `latest.json`, which holds `version` and `platforms["darwin-aarch64"].{url, signature}`, where the signature is the **text** of the `.sig` file.
- On the client, the plugin verifies the minisign signature, and the signed version, before swapping the bundle atomically.
- Lose the private key and existing installs can never auto-update again. Protect it like a release key.

### Cited Findings
- Tauri updater docs:
  - Generate keys with `tauri signer generate -w ~/.tauri/myapp.key`. Signing **cannot be disabled**.
  - Losing the key means you can't publish updates to existing users. Never share it.
  - `TAURI_SIGNING_PRIVATE_KEY` takes a path or the key content. `TAURI_SIGNING_PRIVATE_KEY_PASSWORD` is optional. `.env` files do **not** work.
  - `createUpdaterArtifacts: true`; the `"v1Compatible"` option is slated for removal in v3.
  - macOS outputs: `myapp.app`, `myapp.app.tar.gz` and `myapp.app.tar.gz.sig` under `target/release/bundle/macos/`.
  - `pubkey` must be the key content, not a file path. `endpoints` is a list of URLs, TLS is enforced in production, and the next URL is tried only on a non-2XX response. `dangerousInsecureTransportProtocol` is opt-in.
  - Static JSON requires `version` plus `platforms.<os-arch>.url` and `.signature`; `notes` and `pub_date` are optional. The signature must be the `.sig` *content*, and the whole file is validated.
  - A GitHub endpoint example is given: `https://github.com/user/repo/releases/latest/download/latest.json`.
  - The `updater:default` capability must be added. [verified] — [Tauri updater plugin](https://v2.tauri.app/plugin/updater/)
- Updater client source:
  - Verification uses `minisign_verify`: the pubkey and signature are base64-decoded, then `PublicKey::decode` / `Signature::decode` / `verify`, and failures raise `Error::Minisign`. The version in the signed trusted comment is also compared with the announced version (`SignedVersionMismatch`, `MissingSignedVersion`).
  - Platform lookup tries `darwin-aarch64-app` first, then `darwin-aarch64`.
  - On macOS it extracts the `.tar.gz` into a temp dir on the same volume and **atomically swaps** bundles with `renamex_np(RENAME_SWAP)`, falling back to rename plus backup.
  - If permission is denied, it uses an AppleScript `do shell script … with administrator privileges` prompt.
  - It `touch`es the bundle. It has **no quarantine/xattr handling and no codesign calls**. [verified source] — [plugins-workspace updater.rs](https://github.com/tauri-apps/plugins-workspace/blob/v2/plugins/updater/src/updater.rs)
- CLI: `tauri signer generate` options are `-p/--password`, `-w/--write-keys <path>`, `-f/--force` and `--ci` (which also reads `CI`). With `--ci` and no `-p`, it generates a **passwordless** key and logs a warning recommending a password. It prints the private and public key paths plus the env vars to set. [verified source] — [tauri-cli signer/generate.rs](https://github.com/tauri-apps/tauri/blob/dev/crates/tauri-cli/src/signer/generate.rs)
- tauri-action: `uploadUpdaterJson` and `uploadUpdaterSignatures` default to true. When `releaseId` is set without `tagName`, the generated `latest.json` uses `releases/latest/download/<bundle>` URLs, which can break if the latest release lacks updater bundles. [verified] — [tauri-action README](https://github.com/tauri-apps/tauri-action)
- Quarantine is opt-in: programs that download things must explicitly set it. [verified, Quinn (DTS), May 2023] — [Apple Developer Forums 730314](https://developer.apple.com/forums/thread/730314)

### Inferences
- **Update installs skip Gatekeeper.** The Rust updater downloads and untars without setting `com.apple.quarantine`, so the swapped-in app is not re-checked on next launch, even if unnotarized. [inferred from updater.rs and Quinn's point that quarantine is opt-in]
- **TCC across updates depends on the identity:**
  - ad-hoc: every update changes the cdhash, so users lose Microphone/Accessibility/Input Monitoring grants on **every update** (stale toggles);
  - self-signed (same cert): grants persist;
  - Developer ID: grants persist.
  - This is the strongest argument for not shipping auto-updating previews ad-hoc. [inferred from Q1]
- **Key-handling practice.** Inferred from the "losing the key" warning and generic secret hygiene:
  1. Generate the keypair once on a trusted machine, **with a password** (`-p`). Avoid `--ci` passwordless keys.
  2. Store the private key and password in the team password manager plus an offline backup.
  3. Put them in GitHub Actions secrets used only by the tag-triggered release job. Environment-scoped secrets with required reviewers would add a gate, but I did not verify them this session.
  4. Commit only the public key (in `tauri.conf.json`).
  5. Use separate keys per app, and keep them separate from Apple `.p12` and API keys.
  6. To rotate, ship a release signed with the **old** key whose config contains the **new** pubkey, then switch CI to the new key.
  7. If the key is lost, users must reinstall manually.
- **Channels.** For a preview channel distinct from stable, point the preview build's `endpoints` at a channel-specific JSON rather than at `releases/latest/download/latest.json`. Examples: an asset on a fixed "preview-channel" release, or a file on GitHub Pages. [inferred]
- **SemVer for previews:** use `0.y.z`, or pre-release tags like `0.4.0-preview.1`, consistently. The updater compares versions, so a JSON version must be strictly newer to trigger. [inferred; the comparison details were not researched]

### Gaps
- I didn't verify how the plugin orders SemVer pre-release identifiers (e.g. `-preview.2` vs `-preview.10`). Nor did I verify Apple's numeric constraints on `CFBundleShortVersionString`/`CFBundleVersion` for pre-release strings, or whether Tauri maps them.
- `require_signed_version` / signed-version checks appear in current plugin source. I did not confirm which plugin release introduced them or whether `tauri signer sign` embeds the version by default.

---

## Q6 (coverage). Which hardened-runtime settings and entitlements does a dictation app need?

### Takeaway
- Hardened runtime is mandatory only for notarization, but **Tauri enables it by default (`hardenedRuntime: true`) even for ad-hoc builds**. So configure entitlements from day one:
  - `com.apple.security.device.audio-input`, plus `NSMicrophoneUsageDescription` in Info.plist;
  - `com.apple.security.automation.apple-events`, plus `NSAppleEventsUsageDescription`, only if the app sends Apple Events (e.g. to System Events).
- Accessibility and Input Monitoring have no entitlement; they are pure TCC grants.
- No JIT entitlement is expected for WKWebView (unconfirmed).
- Watch **library validation**: ad-hoc and self-signed builds have no Team ID, so under the hardened runtime they can load only platform libraries.

### Cited Findings
- Apple hardened runtime:
  - Runtime-exception entitlements: `com.apple.security.cs.allow-jit`, `allow-unsigned-executable-memory`, `allow-dyld-environment-variables`, `disable-library-validation`, `disable-executable-page-protection`, `debugger`.
  - Resource-access entitlements: `com.apple.security.device.audio-input` (microphone and Core Audio input), `device.camera`, `personal-information.location`, `addressbook`, `calendars`, `photos-library`, and `com.apple.security.automation.apple-events` (may prompt to send Apple Events).
  - Uploading for notarization requires the hardened runtime. [verified] — [Apple: Hardened Runtime](https://developer.apple.com/documentation/security/hardened-runtime)
- Apple's Audio Input entitlement page: add it via the Hardened Runtime capability → Resource Access → Audio Input. [verified] — [Apple: com.apple.security.device.audio-input](https://developer.apple.com/documentation/bundleresources/entitlements/com.apple.security.device.audio-input)
- Tauri config: `bundle.macOS.hardenedRuntime` defaults to **true**. `entitlements` is the path to the entitlements file, and `infoPlist` names an Info.plist to merge (Tauri also picks up an `Info.plist` next to the config). `minimumSystemVersion` defaults to `10.13`. [verified] — [Tauri config reference](https://v2.tauri.app/reference/config/)
- Tauri applies `--options runtime` only to executables, and only when `hardenedRuntime` is true, regardless of whether the identity is `-`. [verified source] — [sign.rs](https://github.com/tauri-apps/tauri/blob/dev/crates/tauri-bundler/src/bundle/macos/sign.rs), [keychain.rs](https://github.com/tauri-apps/tauri/blob/dev/crates/tauri-macos-sign/src/keychain.rs)
- Quinn (DTS), Apr–May 2025:
  - The hardened runtime on ad-hoc code is fine in itself.
  - It enables **library validation**, which allows only platform libraries or libraries with the main executable's Team ID. Ad-hoc code has no Team ID, so it can load only platform libraries.
  - `com.apple.security.cs.disable-library-validation` is a possible workaround, but he recommends a stable Apple identity instead.
  - He notes that **Apple Development signing needs only a (free) Apple Account**, not a paid team. [verified] — [Apple Developer Forums 782645](https://developer.apple.com/forums/thread/782645)
- Without the required entitlement, macOS silently denies microphone access: no TCC dialog and no TCC.db entry. [community] — [anthropics/claude-code #33023](https://github.com/anthropics/claude-code/issues/33023)
- Apple pairs the `Microphone` TCC service with `NSMicrophoneUsageDescription` and `AppleEvents` with `NSAppleEventsUsageDescription`. `Accessibility`, `ListenEvent` (Input Monitoring) and `PostEvent` (sending keystrokes) have no usage-description key. [verified] — [Apple: Resetting access to protected resources](https://developer.apple.com/documentation/xcode/resetting-access-to-protected-resources-in-macos)

### Inferences
- **Minimal entitlements** (`src-tauri/Entitlements.plist`, referenced from `bundle.macOS.entitlements`):
  - `com.apple.security.device.audio-input = true`
  - add `com.apple.security.automation.apple-events = true` only if the app sends Apple Events. Synthesizing ⌘V via CGEvent needs Accessibility / PostEvent TCC, not this entitlement.

  [inferred from Apple's entitlement list and the TCC service list]
- **Accessibility and Input Monitoring** don't appear in the hardened runtime's resource-access list, so no entitlement is needed. The user grant in System Settings is what matters, and it is subject to the DR rules in Q1. [inferred]
- **WKWebView JIT:** WebKit runs JavaScript in Apple-signed WebContent helper processes, so the Tauri host process should not need `allow-jit`. Test once with notarization. [inferred; no Apple or Tauri source found]
- **Library validation with bundled dylibs.** If the app bundles non-system dylibs or frameworks (e.g. ONNX Runtime, whisper.cpp or CoreML helper dylibs), ad-hoc and self-signed builds with the hardened runtime will fail to load them. Options:
  - link statically;
  - set `hardenedRuntime: false` for non-notarized preview builds, via a `--config` override (unverified in this session);
  - add `disable-library-validation`; Quinn discourages it, and there are forum reports of Gatekeeper and launch issues with it, which I did not read.

  Under Developer ID, signing all nested code with the same Team ID avoids the exception. [inferred]

### Gaps
- No Apple text found on the exact runtime behavior when `NSMicrophoneUsageDescription` is missing on macOS (crash vs. silent deny).
- No authoritative source confirming WKWebView needs no `allow-jit`.
- Did not read the forum threads [673889](https://developer.apple.com/forums/thread/673889) and [799497](https://developer.apple.com/forums/thread/799497); their titles report that the disable-library-validation entitlement can break Gatekeeper or launch.

---

## Q7 (coverage). Do `tauri dev` / `tauri build` / DMG creation work with only Xcode Command Line Tools, and what needs full Xcode?

### Takeaway
Yes, for desktop. Tauri says Command Line Tools suffice for desktop-only targets. Everything the macOS bundler and notarization pipeline calls is present with CLT 27.2 on this machine: `codesign`, `hdiutil`, `security`, `xattr`, `shasum`, `SetFile`, `notarytool`, `stapler`, `lipo` and `osascript`.

Full Xcode is needed for:
- iOS;
- `actool`, so Icon Composer `.icon` → `Assets.car` Liquid Glass icons (Tauri skips this with a warning if `actool` is missing);
- obtaining an Apple Development certificate with a free Apple Account, which is done through Xcode's account UI (inferred).

### Cited Findings
- Tauri prerequisites: full Xcode is required for iOS. For desktop-only targets, `xcode-select --install` (CLT) is enough. [verified] — [Tauri prerequisites](https://v2.tauri.app/start/prerequisites/) (source: [tauri-docs prerequisites.mdx](https://github.com/tauri-apps/tauri-docs/blob/v2/src/content/docs/start/prerequisites.mdx))
- **LOCAL** (macOS 27.2.1, CLT pkg `com.apple.pkg.CLTools_Executables` 27.2.0.0.1792721180):
  - `xcrun --find` returns `notarytool`, `stapler`, `SetFile` and `lipo` under `/Library/Developer/CommandLineTools/usr/bin`.
  - `codesign`, `hdiutil`, `security`, `xattr` and `shasum` are in `/usr/bin`; `spctl` is in `/usr/sbin`.
  - **`actool` and `altool` are not found.** [verified LOCAL]
- Tauri's `bundle_dmg` uses `hdiutil`, `SetFile`, `bless` and `osascript`, plus optional `codesign` and `xcrun notarytool/stapler`. [verified source] — [bundle_dmg](https://github.com/tauri-apps/tauri/blob/dev/crates/tauri-bundler/src/bundle/macos/dmg/bundle_dmg)
- Tauri's macOS icon step (tauri-bundler 2.9.2):
  - A `.icon` (Icon Composer) input is compiled with `actool` (`--compile … --app-icon Icon --platform macosx --minimum-deployment-target 26.0`) into `Assets.car`.
  - If `actool` is older than 26, or can't be run, it logs and **skips** `Assets.car` creation rather than failing.
  - `.icns` is copied from an existing `.icns` file or generated from the PNG inputs. [verified source] — [docs.rs tauri-bundler 2.9.2 icon.rs](https://docs.rs/crate/tauri-bundler/2.9.2/source/src/bundle/macos/icon.rs)
- Developers keep an `.icns` for macOS 15 and older, while `Assets.car` from Icon Composer serves macOS 26+. [community] — [Apple Developer Forums 794485](https://developer.apple.com/forums/thread/794485)
- A free Apple account can't notarize. [verified] — [Tauri: macOS code signing](https://v2.tauri.app/distribute/sign/macos/). Apple Development signing needs only an Apple Account. [verified] — [Apple Developer Forums 782645](https://developer.apple.com/forums/thread/782645)

### Inferences
- **Local DMG builds and Finder automation.** They drive Finder via AppleScript, so the first local `tauri build` may trigger an Automation (AppleEvents) consent prompt for the terminal app. Exporting `CI=true` locally makes Tauri pass `--skip-jenkins` and avoid it, at the cost of an unstyled DMG window. [inferred from dmg/mod.rs and the `--skip-jenkins` help text]
- **Icons:** ship a `.icns` (or PNG set) in `bundle.icon`. Add an `.icon` only if a maintainer with Xcode 26+ builds releases, or the CI runner has Xcode, which GitHub's macOS images include. [inferred]

### Gaps
- I did not run an actual `tauri build` on this CLT-only machine in this session. The conclusion rests on Tauri's documented prerequisite plus the presence of every tool the bundler invokes.

---

## Q8 (coverage). Checksums, SemVer and changelog conventions for a pnpm + Cargo monorepo

### Takeaway
- **Versioning:** keep **one version source**. `tauri.conf.json` `version` may point to `../package.json`.
- **Changelog:** Keep a Changelog 1.1.0 format, with release PRs generated by **release-please** in manifest mode. Use `extra-files` to bump `src-tauri/Cargo.toml` (TOML `$.package.version`), and `tauri.conf.json` if it holds a literal version. release-please has no built-in Tauri strategy.
- **Checksums:** publish `SHA256SUMS.txt` from `shasum -a 256`. Users verify with `shasum -a 256 -c`. GitHub also shows a SHA-256 digest for every new release asset.

### Cited Findings
- Tauri config: the top-level `version` is a SemVer string or a path to a `package.json` containing `version`. If it is removed, Tauri uses the Cargo.toml version. [verified] — [Tauri config reference](https://v2.tauri.app/reference/config/)
- release-please `extra-files` supports:
  - plain paths (generic `x-release-please-version` inline annotations);
  - `{ "type": "json", "path": …, "jsonpath": "$.…" }`;
  - `{ "type": "toml", "path": …, "jsonpath": "$.…" }`.

  Release types `node` (package.json + CHANGELOG.md) and `rust` (Cargo.toml crate or workspace + CHANGELOG.md) exist. [verified] — [release-please customizing.md](https://github.com/googleapis/release-please/blob/main/docs/customizing.md)
- release-please manifest mode:
  - The config file holds per-package settings and the manifest records versions.
  - Plugins: `node-workspace`, `cargo-workspace`, `linked-versions` (a group gets the highest version), `sentence-case`.
  - `"."` is the repo root.
  - `include-component-in-tag: false` gives `v<version>` tags.
  - `separate-pull-requests` and `bootstrap-sha` exist. [verified] — [release-please manifest-releaser.md](https://github.com/googleapis/release-please/blob/main/docs/manifest-releaser.md)
- There is an open request for a dedicated Tauri strategy (package.json + Cargo.toml + Cargo.lock); release-please has none built in. [community] — [release-please #2252](https://github.com/googleapis/release-please/issues/2252). Tauri's own monorepo uses Covector. [community] — [DeepWiki: Tauri covector](https://deepwiki.com/tauri-apps/tauri/10.3-version-management-with-covector)
- Keep a Changelog 1.1.0:
  - file `CHANGELOG.md`, latest version first, one entry per version, an `Unreleased` section at top;
  - change types Added / Changed / Deprecated / Removed / Fixed / Security;
  - ISO 8601 dates (YYYY-MM-DD);
  - state whether the project follows SemVer. [verified] — [Keep a Changelog 1.1.0](https://keepachangelog.com/en/1.1.0/)
- LOCAL: `shasum -a 256` supports `-c/--check` to verify against a sums file. [verified LOCAL: `shasum --help`]
- GitHub release digests and immutable-release attestations (see Q4). [verified] — [GitHub Changelog 2025-06-03](https://github.blog/changelog/2025-06-03-releases-now-expose-digests-for-release-assets/), [GitHub Changelog 2025-10-28](https://github.blog/changelog/2025-10-28-immutable-releases-are-now-generally-available/)

### Inferences
**Suggested `release-please-config.json`** [inferred from the docs above; verify that the TOML jsonpath matches the file]:

```json
{
  "release-type": "node",
  "include-component-in-tag": false,
  "packages": {
    ".": {
      "changelog-path": "CHANGELOG.md",
      "extra-files": [
        { "type": "toml", "path": "src-tauri/Cargo.toml", "jsonpath": "$.package.version" }
      ]
    }
  }
}
```

Use it together with `"version": "../package.json"` in `src-tauri/tauri.conf.json`. A follow-up job should refresh `Cargo.lock` (`cargo update -p <app-crate> --offline` or `cargo check`), because a TOML `extra-files` bump doesn't touch the lockfile.

- Merging the release PR creates the `vX.Y.Z` tag, which triggers the Q4 workflow.
- Write commits in Conventional Commits style (`feat:`, `fix:`, `feat!:`) so release-please can compute versions and changelog sections.
- release-please's generated sections are not literally Keep a Changelog's headings. Hand-editing the release PR's CHANGELOG to match is acceptable.
- **Changesets** fits npm package publishing. For an app with one product version spanning package.json, Cargo.toml and tauri.conf.json, release-please's `extra-files` is the simpler fit. Changesets was not researched in depth here.
- **Checksum naming:** `SHA256SUMS.txt` with lines of the form `<64-hex>  <filename>` (two spaces, bare filenames), generated *per directory* so `shasum -a 256 -c SHA256SUMS.txt --ignore-missing` works in the user's Downloads folder. [inferred convention]

### Gaps
- Changesets' Cargo support and release-plz (a Rust-native alternative) were not evaluated.
- Whether release-please's TOML updater preserves `Cargo.toml` formatting and comments was not checked.
