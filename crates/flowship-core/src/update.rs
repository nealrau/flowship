//! Update channels and the rules for trusting a manifest. Stable builds come
//! from the master branch, dev builds from the dev branch (versions like
//! 0.3.0-dev.57). The app fetches `latest.json`, hands the facts to
//! [`evaluate`], and gets back one of three answers: up to date, an offer it may
//! download, or a refusal with the reason. Nothing in a manifest is trusted
//! before `evaluate` has looked at its version, its platform, its signature
//! (the key it names must be the key built into the app) and its address.
//! Lifecycle, retry, resume, and rollback rules live in `updates.rs`.
//! Standard library only: the cryptographic check of the downloaded bytes
//! happens in the app crate, which has the signature library.

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Channel {
    Stable,
    Dev,
}

impl Channel {
    pub fn parse(s: &str) -> Channel {
        if s.eq_ignore_ascii_case("dev") { Channel::Dev } else { Channel::Stable }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Version {
    pub major: u64,
    pub minor: u64,
    pub patch: u64,
    /// Prerelease identifiers, e.g. ["dev", "57"].
    pub pre: Vec<String>,
}

impl std::fmt::Display for Version {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}.{}.{}", self.major, self.minor, self.patch)?;
        if !self.pre.is_empty() {
            write!(f, "-{}", self.pre.join("."))?;
        }
        Ok(())
    }
}

impl Version {
    pub fn parse(s: &str) -> Option<Version> {
        let s = s.trim().trim_start_matches('v');
        let (core, pre) = match s.split_once('-') {
            Some((c, p)) => (c, p.split('.').map(str::to_string).collect()),
            None => (s, Vec::new()),
        };
        let core = core.split('+').next()?;
        let mut parts = core.split('.').map(|p| p.parse::<u64>().ok());
        Some(Version { major: parts.next()??, minor: parts.next()??, patch: parts.next()??, pre })
    }

    pub fn is_prerelease(&self) -> bool {
        !self.pre.is_empty()
    }
}

impl PartialOrd for Version {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}

impl Ord for Version {
    /// SemVer precedence: numbers first; a prerelease sorts before its release;
    /// numeric identifiers compare numerically.
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        use std::cmp::Ordering::*;
        let base = (self.major, self.minor, self.patch).cmp(&(other.major, other.minor, other.patch));
        if base != Equal {
            return base;
        }
        match (self.pre.is_empty(), other.pre.is_empty()) {
            (true, true) => Equal,
            (true, false) => Greater,
            (false, true) => Less,
            (false, false) => {
                for (a, b) in self.pre.iter().zip(&other.pre) {
                    let ord = match (a.parse::<u64>(), b.parse::<u64>()) {
                        (Ok(x), Ok(y)) => x.cmp(&y),
                        (Ok(_), Err(_)) => Less,
                        (Err(_), Ok(_)) => Greater,
                        (Err(_), Err(_)) => a.cmp(b),
                    };
                    if ord != Equal {
                        return ord;
                    }
                }
                self.pre.len().cmp(&other.pre.len())
            }
        }
    }
}

/// Should the app offer `remote` to someone running `current` on `channel`?
///
/// * Stable users get newer stable versions.
/// * Dev users get anything newer, stable or dev.
/// * Someone who switched from Dev back to Stable while running a dev build is
///   offered the newest stable build even when its number is lower, so they
///   return to production instead of waiting.
pub fn should_offer(current: &str, remote: &str, channel: Channel) -> bool {
    let (Some(cur), Some(rem)) = (Version::parse(current), Version::parse(remote)) else {
        return false;
    };
    if cur == rem {
        return false;
    }
    match channel {
        Channel::Dev => rem > cur,
        Channel::Stable => {
            if rem.is_prerelease() {
                false
            } else if cur.is_prerelease() {
                true
            } else {
                rem > cur
            }
        }
    }
}

/* ------------------------------------------------------------ the manifest */

/// One platform's entry in `latest.json`: where the update file is and its signature.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Platform {
    /// Tauri's key, like `darwin-aarch64` or `windows-x86_64-nsis`.
    pub key: String,
    pub url: String,
    /// The `.sig` file's text, base64 encoded, as the manifest carries it.
    pub signature: String,
}

/// The facts the app reads out of `latest.json`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Manifest {
    pub version: String,
    pub notes: Option<String>,
    pub platforms: Vec<Platform>,
}

/// An update the app may download.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Offer {
    pub version: String,
    pub notes: Option<String>,
    /// The manifest key that matched this computer.
    pub target: String,
    pub url: String,
    pub signature: String,
    /// Which key must verify the file.
    pub signer: Signer,
}

/// Why a manifest was not trusted.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Refusal {
    /// The version is not a version.
    BadVersion,
    /// The Stable manifest names a prerelease.
    PrereleaseOnStable,
    /// There is no build for this computer in the manifest.
    NoBuildForThisPlatform,
    /// The signature is missing, damaged, or made by another key.
    BadSignature(&'static str),
    /// The update file is not at an `https` address.
    UntrustedUrl,
    /// This version failed to start here before and was rolled back.
    KnownBad,
    /// A dev build is offered, but this app has no Dev key to check it with (it predates the Dev key).
    NoDevKey,
}

impl Refusal {
    /// A plain sentence for the person who asked for the check.
    pub fn plain(&self) -> String {
        match self {
            Refusal::BadVersion => "The update list had a version FlowShip could not read, so nothing was installed.".into(),
            Refusal::PrereleaseOnStable => "The newest Stable release is marked as a test build, so FlowShip is waiting for a proper one.".into(),
            Refusal::NoBuildForThisPlatform => "The newest release has no build for this computer yet.".into(),
            Refusal::BadSignature(_) => "The update did not pass its safety check (its signature does not match), so nothing was installed.".into(),
            Refusal::UntrustedUrl => "The update was offered over an unsafe connection, so nothing was installed.".into(),
            Refusal::KnownBad => "That version did not start on this computer last time. FlowShip is waiting for a newer one.".into(),
            Refusal::NoDevKey => "This copy of FlowShip cannot check dev builds yet. Update to the newest Stable release, then switch to Dev again.".into(),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Verdict {
    UpToDate,
    Offer(Offer),
    Refused(Refusal),
}

/// What the rules need to know about this installation.
pub struct Check<'a> {
    pub current: &'a str,
    pub channel: Channel,
    /// Tauri's names: `darwin` or `windows`, `aarch64` or `x86_64`.
    pub os: &'a str,
    pub arch: &'a str,
    /// The bundle kind that is installed, like `app` or `nsis`, when known.
    pub installer: Option<&'a str>,
    /// The update keys built into the app.
    pub keys: Keys<'a>,
    /// Versions that failed to start here before.
    pub known_bad: &'a [String],
    /// A build on this computer (plain http to 127.0.0.1, localhost or ::1) may be offered: only tests set this, for
    /// their local release server. The app sets false, so an offer can never send it to a service on this computer.
    pub this_computer: bool,
}

/// Which of the two update keys signed a build. Stable releases are signed by the Stable key, which only the
/// release workflow on `master` can use (behind the owner's approval). Dev builds (prereleases) are signed by
/// the Dev key, which any push to the `dev` branch can use. So a dev build can never pass as a stable one.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Signer {
    Stable,
    Dev,
}

/// The update public keys built into the app (each is the base64 of a minisign `.pub` file).
#[derive(Clone, Copy, Debug)]
pub struct Keys<'a> {
    pub stable: &'a str,
    /// Not set until the owner has made the Dev key; then dev builds are not offered at all.
    pub dev: Option<&'a str>,
}

impl<'a> Keys<'a> {
    pub fn for_signer(&self, signer: Signer) -> Option<&'a str> {
        match signer {
            Signer::Stable => Some(self.stable),
            Signer::Dev => self.dev,
        }
    }
}

/// Who must have signed `version`: a release signs with the Stable key, a prerelease with the Dev key.
pub fn required_signer(version: &Version) -> Signer {
    if version.is_prerelease() { Signer::Dev } else { Signer::Stable }
}

/// The version a signature says it was made for: the `version:` field of its trusted comment
/// (tab separated `key:value` pairs, which the Tauri build writes next to `timestamp` and `file`).
pub fn signed_version(trusted_comment: &str) -> Option<&str> {
    trusted_comment.split('\t').find_map(|field| field.strip_prefix("version:"))
}

/// A signature must name the version it was made for, and it must be the one announced, compared in full
/// (`0.2.5-dev.9` is not `0.2.5`). The manifest is not signed, so without this a manifest could pair a new
/// version number with an old, validly signed package, or a dev build with a stable number.
pub fn check_signed_version(trusted_comment: &str, announced: &str) -> Result<(), &'static str> {
    let Some(signed) = signed_version(trusted_comment) else {
        return Err("the signature does not say which version it was made for");
    };
    match (Version::parse(signed), Version::parse(announced)) {
        (Some(a), Some(b)) if a == b => Ok(()),
        _ => Err("the signature was made for a different version than the one announced"),
    }
}

/// The trusted comment as written in the signature file text, read without checking the signature.
/// Only good for refusing early; the real value is read after the signature has verified.
pub fn trusted_comment_of(signature_base64: &str) -> Option<String> {
    let lines = minisign_lines(signature_base64)?;
    lines.get(2)?.strip_prefix("trusted comment: ").map(str::to_string)
}

/// The manifest keys to try for this computer, best first.
pub fn target_keys(os: &str, arch: &str, installer: Option<&str>) -> Vec<String> {
    let mut keys = Vec::new();
    if let Some(i) = installer {
        keys.push(format!("{os}-{arch}-{i}"));
    }
    keys.push(format!("{os}-{arch}"));
    keys
}

/// Decides what to do with a manifest. The order is the order of trust: is it a
/// newer version for this channel, did it fail here before, does it have a build
/// for this computer, is that build signed by the key in the app, is it fetched
/// over a safe connection.
pub fn evaluate(check: &Check, manifest: &Manifest) -> Verdict {
    let Some(remote) = Version::parse(&manifest.version) else {
        return Verdict::Refused(Refusal::BadVersion);
    };
    if Version::parse(check.current).is_none() {
        // We do not know what we are running: offering anything could be a downgrade.
        return Verdict::Refused(Refusal::BadVersion);
    }
    if check.channel == Channel::Stable && remote.is_prerelease() {
        return Verdict::Refused(Refusal::PrereleaseOnStable);
    }
    if !should_offer(check.current, &manifest.version, check.channel) {
        return Verdict::UpToDate;
    }
    if check.known_bad.iter().any(|v| Version::parse(v).is_some_and(|bad| bad == remote)) {
        return Verdict::Refused(Refusal::KnownBad);
    }
    let keys = target_keys(check.os, check.arch, check.installer);
    let Some(platform) = keys.iter().find_map(|k| manifest.platforms.iter().find(|p| &p.key == k)) else {
        return Verdict::Refused(Refusal::NoBuildForThisPlatform);
    };
    // A release must carry the Stable key's signature and a dev build the Dev key's: the key says who built it.
    let signer = required_signer(&remote);
    let Some(key) = check.keys.for_signer(signer) else {
        return Verdict::Refused(Refusal::NoDevKey);
    };
    if let Err(why) = signature_matches_key(&platform.signature, key) {
        return Verdict::Refused(Refusal::BadSignature(why));
    }
    // The signature must be bound to this exact version (read here only to refuse early; verified after the download).
    if let Err(why) = check_signed_version(&trusted_comment_of(&platform.signature).unwrap_or_default(), &manifest.version) {
        return Verdict::Refused(Refusal::BadSignature(why));
    }
    if !is_trusted_url(&platform.url, check.this_computer) {
        return Verdict::Refused(Refusal::UntrustedUrl);
    }
    Verdict::Offer(Offer { version: manifest.version.clone(), notes: manifest.notes.clone(), target: platform.key.clone(), url: platform.url.clone(), signature: platform.signature.clone(), signer })
}

/// Dev users read two manifests (the dev one and the stable one) and take the
/// newest offer, so a dev channel that fell behind never holds someone below
/// the current stable. The first refusal is reported when there is no offer.
pub fn best_verdict(verdicts: Vec<Verdict>) -> Verdict {
    let mut best: Option<Offer> = None;
    let mut refused: Option<Refusal> = None;
    for verdict in verdicts {
        match verdict {
            Verdict::Offer(o) => {
                let newer = match &best {
                    None => true,
                    Some(b) => Version::parse(&o.version) > Version::parse(&b.version),
                };
                if newer {
                    best = Some(o);
                }
            }
            Verdict::Refused(r) => {
                refused.get_or_insert(r);
            }
            Verdict::UpToDate => {}
        }
    }
    match (best, refused) {
        (Some(o), _) => Verdict::Offer(o),
        (None, Some(r)) => Verdict::Refused(r),
        (None, None) => Verdict::UpToDate,
    }
}

/// `https` anywhere. Plain `http` only to this computer, and only when `this_computer` is true: tests pass true for their
/// local server; the app always passes false, since a redirect from a real host to a plain address on this computer
/// would make it send a request to a service there.
pub fn is_trusted_url(url: &str, this_computer: bool) -> bool {
    let url = url.trim();
    let (secure, rest) = if let Some(r) = url.strip_prefix("https://") {
        (true, r)
    } else if let Some(r) = url.strip_prefix("http://") {
        (false, r)
    } else {
        return false;
    };
    let authority = rest.split(['/', '?', '#']).next().unwrap_or("");
    let authority = authority.rsplit('@').next().unwrap_or("");
    let host = if let Some(v6) = authority.strip_prefix('[') { v6.split(']').next().unwrap_or("") } else { authority.split(':').next().unwrap_or("") };
    if host.is_empty() {
        return false;
    }
    secure || (this_computer && matches!(host, "127.0.0.1" | "localhost" | "::1"))
}

/* -------------------------------------------------- signature (shape only) */

/// Standard base64, padding optional, whitespace ignored.
pub fn base64_decode(input: &str) -> Option<Vec<u8>> {
    let mut out = Vec::with_capacity(input.len() * 3 / 4);
    let (mut acc, mut bits) = (0u32, 0u32);
    for c in input.bytes() {
        let v = match c {
            b'A'..=b'Z' => c - b'A',
            b'a'..=b'z' => c - b'a' + 26,
            b'0'..=b'9' => c - b'0' + 52,
            b'+' => 62,
            b'/' => 63,
            b'=' => break,
            b' ' | b'\n' | b'\r' | b'\t' => continue,
            _ => return None,
        };
        acc = (acc << 6) | v as u32;
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push((acc >> bits) as u8);
            acc &= (1 << bits) - 1;
        }
    }
    Some(out)
}

fn minisign_lines(base64_file: &str) -> Option<Vec<String>> {
    let text = String::from_utf8(base64_decode(base64_file)?).ok()?;
    Some(text.lines().map(str::to_string).collect())
}

const UNREADABLE_KEY: &str = "the app's update key is not readable";

/// The 8 byte key id in a minisign public key (the config's base64 of the `.pub` file).
pub fn public_key_id(pubkey: &str) -> Result<[u8; 8], &'static str> {
    let lines = minisign_lines(pubkey).ok_or(UNREADABLE_KEY)?;
    let body = lines.get(1).and_then(|l| base64_decode(l)).ok_or(UNREADABLE_KEY)?;
    if body.len() != 42 || &body[..2] != b"Ed" {
        return Err(UNREADABLE_KEY);
    }
    Ok(body[2..10].try_into().expect("eight bytes"))
}

/// The key id a signature names, after checking it is a whole minisign signature file.
pub fn signature_key_id(signature: &str) -> Result<[u8; 8], &'static str> {
    let lines = minisign_lines(signature).ok_or("the signature is not readable")?;
    if lines.len() < 4 || !lines[0].starts_with("untrusted comment:") || !lines[2].starts_with("trusted comment:") {
        return Err("the signature file is incomplete");
    }
    let body = base64_decode(&lines[1]).ok_or("the signature is not readable")?;
    if body.len() != 74 || !(&body[..2] == b"Ed" || &body[..2] == b"ED") {
        return Err("the signature has the wrong shape");
    }
    if base64_decode(&lines[3]).is_none_or(|g| g.len() != 64) {
        return Err("the signature file is incomplete");
    }
    Ok(body[2..10].try_into().expect("eight bytes"))
}

/// Refuses a signature that is damaged or made by a different key than the one in the app,
/// before anything is downloaded. The signature over the bytes is checked after the download.
pub fn signature_matches_key(signature: &str, pubkey: &str) -> Result<(), &'static str> {
    let key = public_key_id(pubkey)?;
    let named = signature_key_id(signature)?;
    if key == named { Ok(()) } else { Err("the signature was made by a different key") }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn semver_precedence() {
        let v = |s| Version::parse(s).unwrap();
        assert!(v("0.2.0") > v("0.2.0-dev.57"));
        assert!(v("0.2.0-dev.10") > v("0.2.0-dev.9"));
        assert!(v("1.0.0") > v("0.9.9"));
        assert!(v("v0.3.1") > v("0.3.0"));
        assert_eq!(Version::parse("nope"), None);
    }

    #[test]
    fn channel_policy() {
        assert!(should_offer("0.1.0", "0.1.1", Channel::Stable));
        assert!(!should_offer("0.1.1", "0.1.0", Channel::Stable));
        assert!(!should_offer("0.1.0", "0.2.0-dev.3", Channel::Stable));
        assert!(should_offer("0.1.0", "0.2.0-dev.3", Channel::Dev));
        assert!(should_offer("0.2.0-dev.3", "0.2.0-dev.4", Channel::Dev));
        assert!(should_offer("0.2.0-dev.9", "0.2.0", Channel::Dev));
        // Switched back to Stable while on a dev build: offered the latest stable even if lower.
        assert!(should_offer("0.3.0-dev.12", "0.2.4", Channel::Stable));
        assert!(!should_offer("0.2.4", "0.2.4", Channel::Stable));
    }

    const B64: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";

    fn b64(data: &[u8]) -> String {
        let mut out = String::new();
        for chunk in data.chunks(3) {
            let n = chunk.iter().enumerate().fold(0u32, |a, (i, b)| a | (*b as u32) << (16 - 8 * i));
            for i in 0..=chunk.len() {
                out.push(B64[((n >> (18 - 6 * i)) & 63) as usize] as char);
            }
            for _ in chunk.len()..3 {
                out.push('=');
            }
        }
        out
    }

    /// A minisign public key file for `id`, wrapped in base64 the way tauri.conf.json holds it.
    fn pubkey(id: [u8; 8]) -> String {
        let mut body = b"Ed".to_vec();
        body.extend(id);
        body.extend([7u8; 32]);
        b64(format!("untrusted comment: minisign public key\n{}\n", b64(&body)).as_bytes())
    }

    /// A minisign signature file made by key `id` for `version`, wrapped in base64 the way latest.json holds it.
    /// `version` None writes the comment the way an unversioned signer does: a timestamp and a file name only.
    fn signature_for(id: [u8; 8], version: Option<&str>) -> String {
        let mut body = b"ED".to_vec();
        body.extend(id);
        body.extend([9u8; 64]);
        let version = version.map(|v| format!("\tversion:{v}")).unwrap_or_default();
        b64(format!("untrusted comment: signature\n{}\ntrusted comment: timestamp:1\tfile:app.tar.gz{version}\n{}\n", b64(&body), b64(&[3u8; 64])).as_bytes())
    }

    const STABLE_KEY: [u8; 8] = [1, 2, 3, 4, 5, 6, 7, 8];
    const DEV_KEY: [u8; 8] = [4, 4, 4, 4, 4, 4, 4, 4];
    const OTHER_KEY: [u8; 8] = [8, 7, 6, 5, 4, 3, 2, 1];

    /// The key a build of `version` is rightly signed with.
    fn right_key(version: &str) -> [u8; 8] {
        if Version::parse(version).is_some_and(|v| v.is_prerelease()) { DEV_KEY } else { STABLE_KEY }
    }

    fn manifest_signed(version: &str, key: [u8; 8], signed_for: Option<&str>) -> Manifest {
        let sig = signature_for(key, signed_for);
        Manifest {
            version: version.into(),
            notes: Some("Notes".into()),
            platforms: vec![
                Platform { key: "darwin-aarch64".into(), url: "https://github.com/o/r/releases/download/v/FlowShip.app.tar.gz".into(), signature: sig.clone() },
                Platform { key: "windows-x86_64-nsis".into(), url: "https://github.com/o/r/releases/download/v/FlowShip-setup.exe".into(), signature: sig },
            ],
        }
    }

    /// A manifest whose build is signed by the right key for its version, for that version.
    fn manifest(version: &str) -> Manifest {
        manifest_signed(version, right_key(version), Some(version))
    }

    struct Keyring {
        stable: String,
        dev: Option<String>,
    }

    fn keyring() -> Keyring {
        Keyring { stable: pubkey(STABLE_KEY), dev: Some(pubkey(DEV_KEY)) }
    }

    fn mac<'a>(current: &'a str, channel: Channel, ring: &'a Keyring, bad: &'a [String]) -> Check<'a> {
        Check { current, channel, os: "darwin", arch: "aarch64", installer: Some("app"), keys: Keys { stable: &ring.stable, dev: ring.dev.as_deref() }, known_bad: bad, this_computer: false }
    }

    #[test]
    fn update_manifest_with_a_newer_signed_build_is_offered() {
        let ring = keyring();
        let Verdict::Offer(offer) = evaluate(&mac("0.1.0", Channel::Stable, &ring, &[]), &manifest("0.1.1")) else { panic!("expected an offer") };
        assert_eq!(offer.version, "0.1.1");
        assert_eq!(offer.target, "darwin-aarch64");
        assert_eq!(offer.signer, Signer::Stable);
        assert!(offer.url.ends_with("FlowShip.app.tar.gz"));
    }

    #[test]
    fn update_same_or_older_version_is_up_to_date_on_stable() {
        let ring = keyring();
        assert_eq!(evaluate(&mac("0.1.1", Channel::Stable, &ring, &[]), &manifest("0.1.1")), Verdict::UpToDate);
        assert_eq!(evaluate(&mac("0.1.2", Channel::Stable, &ring, &[]), &manifest("0.1.1")), Verdict::UpToDate);
    }

    #[test]
    fn update_dev_to_stable_installs_the_newest_stable_even_when_its_number_is_lower() {
        let ring = keyring();
        let verdict = evaluate(&mac("0.2.0-dev.57", Channel::Stable, &ring, &[]), &manifest("0.1.4"));
        let Verdict::Offer(offer) = verdict else { panic!("expected the stable build, got {verdict:?}") };
        assert_eq!(offer.version, "0.1.4");
        // And the other way: Stable to Dev offers the newer dev build, signed with the Dev key.
        let Verdict::Offer(dev) = evaluate(&mac("0.1.4", Channel::Dev, &ring, &[]), &manifest("0.2.0-dev.58")) else { panic!("expected a dev build") };
        assert_eq!((dev.version.as_str(), dev.signer), ("0.2.0-dev.58", Signer::Dev));
        // A dev build is never offered to Stable, even by a manifest that lists one.
        assert_eq!(evaluate(&mac("0.1.4", Channel::Stable, &ring, &[]), &manifest("0.2.0-dev.58")), Verdict::Refused(Refusal::PrereleaseOnStable));
    }

    #[test]
    fn update_manifest_signed_by_another_key_is_refused() {
        let ring = Keyring { stable: pubkey(OTHER_KEY), dev: None };
        let verdict = evaluate(&mac("0.1.0", Channel::Stable, &ring, &[]), &manifest("0.1.1"));
        assert!(matches!(verdict, Verdict::Refused(Refusal::BadSignature(_))), "{verdict:?}");
    }

    #[test]
    fn update_the_dev_key_cannot_sign_a_stable_release_and_the_stable_key_cannot_sign_a_dev_build() {
        let ring = keyring();
        // A package built on any branch with the Dev key, announced as stable 0.2.5: refused on both channels.
        let forged = manifest_signed("0.2.5", DEV_KEY, Some("0.2.5"));
        for channel in [Channel::Stable, Channel::Dev] {
            let verdict = evaluate(&mac("0.2.0", channel, &ring, &[]), &forged);
            assert!(matches!(verdict, Verdict::Refused(Refusal::BadSignature(why)) if why.contains("different key")), "{channel:?}: {verdict:?}");
        }
        // A dev build signed with the Stable key is not a dev build: refused too.
        let verdict = evaluate(&mac("0.2.0", Channel::Dev, &ring, &[]), &manifest_signed("0.2.5-dev.9", STABLE_KEY, Some("0.2.5-dev.9")));
        assert!(matches!(verdict, Verdict::Refused(Refusal::BadSignature(_))), "{verdict:?}");
        // With no Dev key in the app, dev builds are not offered at all.
        let no_dev = Keyring { stable: pubkey(STABLE_KEY), dev: None };
        let verdict = evaluate(&mac("0.2.0", Channel::Dev, &no_dev, &[]), &manifest("0.2.5-dev.9"));
        assert_eq!(verdict, Verdict::Refused(Refusal::NoDevKey));
        // And it says what is true, not "the signature does not match".
        let said = Refusal::NoDevKey.plain();
        assert!(said.contains("cannot check dev builds yet") && !said.contains("signature"), "{said}");
    }

    #[test]
    fn update_a_signature_must_name_the_exact_version_announced() {
        let ring = keyring();
        let c = mac("0.2.0", Channel::Dev, &ring, &[]);
        // No version in the signature at all.
        let verdict = evaluate(&c, &manifest_signed("0.2.5", STABLE_KEY, None));
        assert!(matches!(verdict, Verdict::Refused(Refusal::BadSignature(why)) if why.contains("which version")), "{verdict:?}");
        // An old signed package announced under a newer number.
        let verdict = evaluate(&c, &manifest_signed("0.2.5", STABLE_KEY, Some("0.2.1")));
        assert!(matches!(verdict, Verdict::Refused(Refusal::BadSignature(why)) if why.contains("different version")), "{verdict:?}");
        // A dev package passed off as the plain release: the whole version is compared, the prerelease part too.
        let verdict = evaluate(&c, &manifest_signed("0.2.5", STABLE_KEY, Some("0.2.5-dev.9")));
        assert!(matches!(verdict, Verdict::Refused(Refusal::BadSignature(_))), "{verdict:?}");
        assert_eq!(check_signed_version("timestamp:1\tfile:a\tversion:0.2.5", "0.2.5"), Ok(()));
        assert_eq!(check_signed_version("timestamp:1\tfile:a\tversion:v0.2.5", "0.2.5"), Ok(()));
        assert!(check_signed_version("timestamp:1\tfile:a\tversion:0.2.5-dev.1", "0.2.5").is_err());
        assert!(check_signed_version("timestamp:1\tfile:a", "0.2.5").is_err());
        assert!(check_signed_version("version:soon", "soon").is_err());
        assert_eq!(signed_version("timestamp:1\tversion:1.2.3\tfile:x"), Some("1.2.3"));
    }

    #[test]
    fn update_manifest_with_a_damaged_signature_is_refused() {
        let ring = keyring();
        let short = b64(format!("untrusted comment: s\n{}\ntrusted comment: t\n{}\n", b64(b"short"), b64(&[0u8; 64])).as_bytes());
        for bad in ["", "not base64 !!", &b64(b"untrusted comment: x\nonly two lines\n"), &short] {
            let mut m = manifest("0.1.1");
            m.platforms[0].signature = bad.to_string();
            let verdict = evaluate(&mac("0.1.0", Channel::Stable, &ring, &[]), &m);
            assert!(matches!(verdict, Verdict::Refused(Refusal::BadSignature(_))), "{bad:?} gave {verdict:?}");
        }
    }

    #[test]
    fn update_manifest_without_a_build_for_this_platform_is_refused() {
        let ring = keyring();
        let mut m = manifest("0.1.1");
        m.platforms.retain(|p| p.key != "darwin-aarch64");
        assert_eq!(evaluate(&mac("0.1.0", Channel::Stable, &ring, &[]), &m), Verdict::Refused(Refusal::NoBuildForThisPlatform));
        // An Intel Mac does not take the Apple silicon build.
        let intel = Check { arch: "x86_64", ..mac("0.1.0", Channel::Stable, &ring, &[]) };
        assert_eq!(evaluate(&intel, &manifest("0.1.1")), Verdict::Refused(Refusal::NoBuildForThisPlatform));
        // When the release is not newer there is nothing to refuse.
        assert_eq!(evaluate(&mac("0.1.1", Channel::Stable, &ring, &[]), &m), Verdict::UpToDate);
    }

    #[test]
    fn update_windows_prefers_the_installer_specific_entry_then_the_plain_one() {
        let ring = keyring();
        let win = Check { os: "windows", arch: "x86_64", installer: Some("nsis"), ..mac("0.1.0", Channel::Stable, &ring, &[]) };
        let Verdict::Offer(o) = evaluate(&win, &manifest("0.1.1")) else { panic!() };
        assert_eq!(o.target, "windows-x86_64-nsis");
        assert_eq!(target_keys("darwin", "aarch64", None), vec!["darwin-aarch64"]);
    }

    #[test]
    fn update_unreadable_versions_and_unsafe_addresses_are_refused() {
        let ring = keyring();
        assert_eq!(evaluate(&mac("0.1.0", Channel::Stable, &ring, &[]), &manifest("soon")), Verdict::Refused(Refusal::BadVersion));
        assert_eq!(evaluate(&mac("dev build", Channel::Stable, &ring, &[]), &manifest("0.1.1")), Verdict::Refused(Refusal::BadVersion));
        let mut m = manifest("0.1.1");
        m.platforms[0].url = "http://downloads.example.com/FlowShip.app.tar.gz".into();
        assert_eq!(evaluate(&mac("0.1.0", Channel::Stable, &ring, &[]), &m), Verdict::Refused(Refusal::UntrustedUrl));
        assert!(is_trusted_url("https://github.com/x", false));
        // Plain http to this computer is not trusted by the app's rule: a redirect could reach a service there.
        assert!(!is_trusted_url("http://127.0.0.1:8080/a.tar.gz", false));
        assert!(!is_trusted_url("http://localhost/a", false));
        assert!(!is_trusted_url("http://[::1]:8080/a", false));
        // Only the tests' rule takes their local server.
        assert!(is_trusted_url("http://127.0.0.1:8080/a.tar.gz", true));
        assert!(is_trusted_url("http://localhost/a", true));
        assert!(is_trusted_url("http://[::1]:8080/a", true));
        for this_computer in [false, true] {
            assert!(!is_trusted_url("http://github.com/x", this_computer));
            assert!(!is_trusted_url("http://127.0.0.1.evil.example/x", this_computer));
            assert!(!is_trusted_url("https:///nohost", this_computer));
            assert!(!is_trusted_url("ftp://x/y", this_computer));
            assert!(!is_trusted_url("file:///etc/passwd", this_computer));
        }
        // An offer whose build is on this computer is refused by the app's rule.
        let mut local = manifest("0.1.1");
        local.platforms[0].url = "http://127.0.0.1:8080/FlowShip.app.tar.gz".into();
        assert_eq!(evaluate(&mac("0.1.0", Channel::Stable, &ring, &[]), &local), Verdict::Refused(Refusal::UntrustedUrl));
        assert!(matches!(evaluate(&Check { this_computer: true, ..mac("0.1.0", Channel::Stable, &ring, &[]) }, &local), Verdict::Offer(_)));
    }

    #[test]
    fn update_a_version_that_failed_to_start_before_is_not_offered_again() {
        let ring = keyring();
        let bad = vec!["0.1.1".to_string()];
        assert_eq!(evaluate(&mac("0.1.0", Channel::Stable, &ring, &bad), &manifest("0.1.1")), Verdict::Refused(Refusal::KnownBad));
        // A newer one is fine.
        assert!(matches!(evaluate(&mac("0.1.0", Channel::Stable, &ring, &bad), &manifest("0.1.2")), Verdict::Offer(_)));
    }

    #[test]
    fn update_dev_reads_both_channels_and_takes_the_newest() {
        let ring = keyring();
        let c = mac("0.1.5-dev.3", Channel::Dev, &ring, &[]);
        let dev = evaluate(&c, &manifest("0.1.5-dev.4"));
        let stable = evaluate(&c, &manifest("0.1.6"));
        let Verdict::Offer(best) = best_verdict(vec![dev.clone(), stable]) else { panic!() };
        assert_eq!(best.version, "0.1.6");
        let Verdict::Offer(best) = best_verdict(vec![dev, Verdict::Refused(Refusal::NoBuildForThisPlatform)]) else { panic!() };
        assert_eq!(best.version, "0.1.5-dev.4");
        assert_eq!(best_verdict(vec![Verdict::UpToDate, Verdict::UpToDate]), Verdict::UpToDate);
        assert_eq!(best_verdict(vec![Verdict::UpToDate, Verdict::Refused(Refusal::KnownBad)]), Verdict::Refused(Refusal::KnownBad));
    }

    #[test]
    fn update_base64_round_trips_with_and_without_padding() {
        for data in [&b""[..], b"a", b"ab", b"abc", b"abcd", &[0u8, 255, 128, 7, 9]] {
            assert_eq!(base64_decode(&b64(data)).unwrap(), data);
            assert_eq!(base64_decode(b64(data).trim_end_matches('=')).unwrap(), data);
        }
        assert_eq!(base64_decode("a$b"), None);
    }

    #[test]
    fn update_versions_print_like_they_parse() {
        for v in ["0.1.2", "0.2.0-dev.57", "1.0.0"] {
            assert_eq!(Version::parse(v).unwrap().to_string(), v);
        }
    }
}
