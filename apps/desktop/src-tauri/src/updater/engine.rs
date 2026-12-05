//! The network side of an update, with no window and no Tauri: read the manifest,
//! decide with the core rules, download the file (resuming after a dropped
//! connection, retrying with backoff), and check its signature. Everything is
//! plain functions over a `reqwest` client and a folder, so the tests run it
//! against a local server.

use super::verify::{self, Binding, VerifyError};
use flowship_core::update::{self, Channel, Check, Keys, Manifest, Offer, Platform, Refusal, Signer, Verdict};
use flowship_core::updates::{self, Backoff, Body, Disposition, Failure};
use futures_util::StreamExt;
use reqwest::header::{ACCEPT, CONTENT_LENGTH, CONTENT_RANGE, ETAG, IF_RANGE, RANGE};
use std::path::{Path, PathBuf};
use std::time::Duration;
use tokio::io::AsyncWriteExt;

/// A download that keeps making progress may take many reconnects; this stops a loop that never ends.
const MOST_REQUESTS_PER_DOWNLOAD: u32 = 60;

/// One client for all update requests. Redirects (GitHub serves files from another host) are followed, but only
/// to `https` addresses (or this computer), so a redirect can never turn a secure download into a plain one. The
/// policy is the one every download of FlowShip uses, models included (`models::secure_client`): https only, never a
/// plain address on this computer.
pub fn client() -> Result<reqwest::Client, reqwest::Error> {
    crate::models::secure_client(format!("FlowShip-updater/{}", env!("CARGO_PKG_VERSION")), crate::models::Addresses::Https)
        .connect_timeout(Duration::from_secs(15))
        .read_timeout(Duration::from_secs(30))
        .build()
}

// The redirect half of the one policy, for this module's tests.
#[cfg(test)]
use crate::models::redirect_policy;

/// What this installation is, for the rules.
#[derive(Clone, Debug)]
pub struct Install {
    pub current_version: String,
    pub channel: Channel,
    pub os: String,
    pub arch: String,
    pub installer: Option<String>,
    /// The update keys built into the app (base64 of each minisign `.pub` file).
    pub stable_key: String,
    pub dev_key: Option<String>,
    pub known_bad: Vec<String>,
    /// Where a build may be downloaded from: https only in the app (`Addresses::Https`); the tests' local server only in tests.
    pub addresses: crate::models::Addresses,
}

impl Install {
    /// The key that must have signed an offer.
    pub fn key_for(&self, signer: Signer) -> Option<&str> {
        self.keys().for_signer(signer)
    }

    pub fn keys(&self) -> Keys<'_> {
        Keys { stable: &self.stable_key, dev: self.dev_key.as_deref() }
    }
}

pub struct Engine {
    pub client: reqwest::Client,
    /// Where packages are kept while they download and until they are installed.
    pub cache: PathBuf,
    pub install: Install,
    pub manifest_backoff: Backoff,
    pub download_backoff: Backoff,
    pub binding: Binding,
}

impl Engine {
    /// Reads each manifest and decides. One manifest for Stable; Dev reads its own and the Stable one and takes the newest.
    /// Fails only when no manifest could be read at all.
    pub async fn check(&self, manifest_urls: &[String]) -> Result<Verdict, Failure> {
        let mut verdicts = Vec::new();
        let mut failure: Option<Failure> = None;
        for url in manifest_urls {
            match fetch_manifest(&self.client, url, self.manifest_backoff).await {
                Ok(manifest) => verdicts.push(self.judge(&manifest)),
                Err(f) => {
                    log::info!("update manifest not read: {f:?}");
                    failure = Some(worse(failure, f));
                }
            }
        }
        if verdicts.is_empty() {
            return Err(failure.unwrap_or(Failure::Unreachable));
        }
        Ok(update::best_verdict(verdicts))
    }

    pub fn judge(&self, manifest: &Manifest) -> Verdict {
        let i = &self.install;
        update::evaluate(
            &Check {
                current: &i.current_version,
                channel: i.channel,
                os: &i.os,
                arch: &i.arch,
                installer: i.installer.as_deref(),
                keys: i.keys(),
                known_bad: &i.known_bad,
                this_computer: i.addresses.this_computer(),
            },
            manifest,
        )
    }

    /// The package for `offer`, downloaded and verified. A copy from an earlier run is reused when it still verifies.
    pub async fn fetch_package(&self, offer: &Offer, progress: &mut (dyn FnMut(u64, Option<u64>) + Send)) -> Result<PathBuf, Failure> {
        if let Some(path) = self.cached(offer) {
            return Ok(path);
        }
        // A file that downloads whole but fails its signature is thrown away and fetched once more, from the first byte.
        for round in 0..2 {
            let path = download(&self.client, &self.cache, offer, self.download_backoff, progress).await?;
            match self.verify_file(&path, offer) {
                Ok(()) => return Ok(path),
                Err(e) => {
                    log::warn!("update {} failed its check: {e}", offer.version);
                    let _ = std::fs::remove_file(&path);
                    if round == 1 || matches!(e, VerifyError::Unreadable(_) | VerifyError::Unbound(_)) {
                        return Err(Failure::Damaged);
                    }
                }
            }
        }
        Err(Failure::Damaged)
    }

    /// A finished download for this exact offer that still passes its signature.
    pub fn cached(&self, offer: &Offer) -> Option<PathBuf> {
        let path = paths(&self.cache, offer).done;
        if !path.is_file() {
            return None;
        }
        match self.verify_file(&path, offer) {
            Ok(()) => Some(path),
            Err(e) => {
                log::info!("a kept update file no longer verifies ({e}); removing it");
                let _ = std::fs::remove_file(&path);
                None
            }
        }
    }

    /// Checks a file against the signature of `offer`, with the key that must have signed it.
    pub fn verify_file(&self, path: &Path, offer: &Offer) -> Result<(), VerifyError> {
        let key = self.install.key_for(offer.signer).ok_or_else(|| VerifyError::Unreadable("no key for these builds".into()))?;
        verify::verify_file(path, &offer.signature, key, &offer.version, self.binding)
    }

    /// Removes every kept package and partial download except those for `keep`.
    pub fn tidy(&self, keep: Option<&Offer>) {
        let keep_name = keep.map(|o| paths(&self.cache, o).stem);
        let Ok(entries) = std::fs::read_dir(&self.cache) else { return };
        for entry in entries.flatten() {
            let name = entry.file_name().to_string_lossy().to_string();
            if keep_name.as_deref().is_some_and(|k| name.starts_with(k)) {
                continue;
            }
            let _ = std::fs::remove_file(entry.path());
        }
    }
}

/// The version a kept file is for, from its name (`update-<version>-<os>-<arch>...`).
fn version_in_name(name: &str) -> Option<String> {
    let rest = name.strip_prefix("update-")?;
    let end = ["-darwin-", "-windows-", "-linux-"].iter().filter_map(|t| rest.find(t)).min()?;
    Some(rest[..end].to_string())
}

/// At launch: removes kept packages that are for this version or older (they were installed or are no use) and
/// anything untouched for two weeks. A package for a newer version, or a partial download of one, stays so the
/// next launch can use it or resume it.
pub fn tidy_stale(cache: &Path, running: &str) {
    let Ok(entries) = std::fs::read_dir(cache) else { return };
    let current = update::Version::parse(running);
    for entry in entries.flatten() {
        let name = entry.file_name().to_string_lossy().to_string();
        let old = version_in_name(&name).and_then(|v| update::Version::parse(&v)).zip(current.clone()).is_none_or(|(kept, now)| kept <= now);
        let abandoned = entry.metadata().and_then(|m| m.modified()).ok().and_then(|t| t.elapsed().ok()).is_some_and(|age| age > Duration::from_secs(14 * 24 * 60 * 60));
        if old || abandoned {
            let _ = std::fs::remove_file(entry.path());
        }
    }
}

/// Offline is more telling than unreachable, which is more telling than "nothing published".
fn worse(a: Option<Failure>, b: Failure) -> Failure {
    let rank = |f: &Failure| match f {
        Failure::Offline => 3,
        Failure::Unreachable => 2,
        Failure::NotPublished => 1,
        _ => 0,
    };
    match a {
        Some(a) if rank(&a) >= rank(&b) => a,
        _ => b,
    }
}

fn failure_of(e: &reqwest::Error) -> Failure {
    if e.is_connect() { Failure::Offline } else { Failure::Unreachable }
}

/* ------------------------------------------------------------ the manifest */

/// Reads the static form of `latest.json`: version, notes, and one entry per platform.
pub fn parse_manifest(json: &serde_json::Value) -> Option<Manifest> {
    let version = json.get("version")?.as_str()?.to_string();
    let notes = json.get("notes").and_then(|n| n.as_str()).map(str::trim).filter(|n| !n.is_empty()).map(str::to_string);
    let mut platforms = Vec::new();
    for (key, entry) in json.get("platforms")?.as_object()? {
        let (Some(url), Some(signature)) = (entry.get("url").and_then(|u| u.as_str()), entry.get("signature").and_then(|s| s.as_str())) else { continue };
        platforms.push(Platform { key: key.clone(), url: url.to_string(), signature: signature.to_string() });
    }
    Some(Manifest { version, notes, platforms })
}

pub async fn fetch_manifest(client: &reqwest::Client, url: &str, backoff: Backoff) -> Result<Manifest, Failure> {
    let mut failed = 0;
    loop {
        let attempt: Result<serde_json::Value, Failure> = async {
            let response = client.get(url).header(ACCEPT, "application/json").timeout(Duration::from_secs(30)).send().await.map_err(|e| failure_of(&e))?;
            let status = response.status().as_u16();
            if !(200..300).contains(&status) {
                return Err(match updates::classify_status(status) {
                    Disposition::Retry => Failure::Unreachable,
                    _ if status == 404 => Failure::NotPublished,
                    _ => Failure::Unreachable,
                });
            }
            // A body that is not JSON is the server being wrong, not the network being down: do not retry it.
            let body = response.bytes().await.map_err(|e| failure_of(&e))?;
            serde_json::from_slice(&body).map_err(|_| Failure::Refused(Refusal::BadVersion))
        }
        .await;
        let failure = match attempt {
            Ok(json) => return parse_manifest(&json).ok_or(Failure::Refused(Refusal::BadVersion)),
            Err(f) => f,
        };
        failed += 1;
        let worth_retrying = matches!(failure, Failure::Offline | Failure::Unreachable);
        match backoff.delay_after(failed) {
            Some(delay) if worth_retrying => tokio::time::sleep(delay).await,
            _ => return Err(failure),
        }
    }
}

/* ------------------------------------------------------------ the download */

struct Paths {
    stem: String,
    part: PathBuf,
    meta: PathBuf,
    done: PathBuf,
}

fn clean(s: &str) -> String {
    s.chars().map(|c| if c.is_ascii_alphanumeric() || c == '.' || c == '-' { c } else { '_' }).collect()
}

fn paths(dir: &Path, offer: &Offer) -> Paths {
    let stem = format!("update-{}-{}", clean(&offer.version), clean(&offer.target));
    Paths { part: dir.join(format!("{stem}.part")), meta: dir.join(format!("{stem}.part.meta")), done: dir.join(format!("{stem}.pkg")), stem }
}

/// What a partial download is a partial download of.
#[derive(Default)]
struct Meta {
    url: String,
    signature: String,
    etag: Option<String>,
    total: Option<u64>,
}

impl Meta {
    fn read(path: &Path) -> Option<Meta> {
        let text = std::fs::read_to_string(path).ok()?;
        let get = |k: &str| text.lines().find_map(|l| l.strip_prefix(k)?.strip_prefix('=')).map(str::to_string);
        Some(Meta { url: get("url")?, signature: get("signature")?, etag: get("etag"), total: get("total").and_then(|t| t.parse().ok()) })
    }

    fn write(&self, path: &Path) -> std::io::Result<()> {
        let mut text = format!("url={}\nsignature={}\n", self.url, self.signature);
        if let Some(e) = &self.etag {
            text.push_str(&format!("etag={e}\n"));
        }
        if let Some(t) = self.total {
            text.push_str(&format!("total={t}\n"));
        }
        std::fs::write(path, text)
    }
}

fn disk(e: std::io::Error) -> Failure {
    log::warn!("update file could not be written: {e}");
    Failure::Disk
}

/// Downloads `offer` into `dir`, resuming a partial file from an earlier attempt, retrying with backoff.
/// Returns the finished file. It is renamed into place only when every byte is there, so a half
/// download is never mistaken for a package.
pub async fn download(client: &reqwest::Client, dir: &Path, offer: &Offer, backoff: Backoff, progress: &mut (dyn FnMut(u64, Option<u64>) + Send)) -> Result<PathBuf, Failure> {
    std::fs::create_dir_all(dir).map_err(disk)?;
    let p = paths(dir, offer);
    let mut meta = Meta::read(&p.meta).filter(|m| m.url == offer.url && m.signature == offer.signature).unwrap_or_default();
    if meta.url.is_empty() {
        // Not the same file as before (or nothing before): start clean.
        let _ = std::fs::remove_file(&p.part);
        meta = Meta { url: offer.url.clone(), signature: offer.signature.clone(), ..Meta::default() };
        meta.write(&p.meta).map_err(disk)?;
    }
    let (mut failed, mut requests, mut restarts) = (0u32, 0u32, 0u32);
    let mut last = Failure::Unreachable;
    loop {
        let have = std::fs::metadata(&p.part).map(|m| m.len()).unwrap_or(0);
        if updates::is_complete(have, meta.total) {
            return finish(&p);
        }
        requests += 1;
        if requests > MOST_REQUESTS_PER_DOWNLOAD {
            return Err(Failure::RanOutOfTries);
        }
        let mut request = client.get(&offer.url).header(ACCEPT, "application/octet-stream");
        if have > 0 {
            request = request.header(RANGE, format!("bytes={have}-"));
            if let Some(etag) = &meta.etag {
                request = request.header(IF_RANGE, etag.as_str());
            }
        }
        let response = match request.send().await {
            Ok(r) => r,
            Err(e) => {
                last = failure_of(&e);
                failed += 1;
                match backoff.delay_after(failed) {
                    Some(d) => {
                        tokio::time::sleep(d).await;
                        continue;
                    }
                    None => return Err(last),
                }
            }
        };
        let status = response.status().as_u16();
        let header = |name| response.headers().get(name).and_then(|v| v.to_str().ok()).map(str::to_string);
        let body = updates::plan_body(have, status, header(CONTENT_RANGE).as_deref(), header(CONTENT_LENGTH).and_then(|l| l.parse().ok()));
        let body = match body {
            Ok(b) if b.total().is_some_and(|t| t > updates::MAX_PACKAGE_BYTES) => return Err(Failure::TooLarge),
            Ok(b) => b,
            Err(Disposition::Retry) => {
                last = Failure::Unreachable;
                failed += 1;
                match backoff.delay_after(failed) {
                    Some(d) => {
                        tokio::time::sleep(d).await;
                        continue;
                    }
                    None => return Err(last),
                }
            }
            Err(Disposition::StartOver) => {
                restarts += 1;
                if restarts > 3 {
                    return Err(Failure::Unreachable);
                }
                let _ = std::fs::remove_file(&p.part);
                meta.etag = None;
                meta.total = None;
                continue;
            }
            Err(Disposition::Fail) => return Err(if status == 404 { Failure::NotPublished } else { Failure::Unreachable }),
        };
        let mut file = match body {
            Body::Append { .. } => tokio::fs::OpenOptions::new().append(true).open(&p.part).await.map_err(disk)?,
            Body::Restart { .. } => tokio::fs::File::create(&p.part).await.map_err(disk)?,
        };
        let start = if matches!(body, Body::Append { .. }) { have } else { 0 };
        if matches!(body, Body::Restart { .. }) {
            meta.etag = header(ETAG);
        }
        meta.total = body.total();
        meta.write(&p.meta).map_err(disk)?;

        let mut got = start;
        let mut broke = false;
        let mut stream = response.bytes_stream();
        while let Some(chunk) = stream.next().await {
            match chunk {
                Ok(bytes) => {
                    if got + bytes.len() as u64 > updates::MAX_PACKAGE_BYTES {
                        // No length was promised, or more came than promised: stop before the disk fills.
                        drop(file);
                        let _ = std::fs::remove_file(&p.part);
                        let _ = std::fs::remove_file(&p.meta);
                        return Err(Failure::TooLarge);
                    }
                    file.write_all(&bytes).await.map_err(disk)?;
                    got += bytes.len() as u64;
                    progress(got, meta.total);
                }
                Err(e) => {
                    last = failure_of(&e);
                    broke = true;
                    break;
                }
            }
        }
        file.flush().await.map_err(disk)?;
        drop(file);

        if !broke && (meta.total.is_none() || updates::is_complete(got, meta.total)) {
            return finish(&p);
        }
        if meta.total.is_some_and(|t| got > t) {
            // More bytes than the file has: what we hold is not this file.
            let _ = std::fs::remove_file(&p.part);
            restarts += 1;
            if restarts > 3 {
                return Err(Failure::Unreachable);
            }
            continue;
        }
        // Cut short. Whatever arrived stays; the next request asks for the rest.
        if got > have {
            failed = 0;
        }
        failed += 1;
        match backoff.delay_after(failed) {
            Some(d) => tokio::time::sleep(d).await,
            None => return Err(if matches!(last, Failure::Offline) { Failure::Offline } else { Failure::RanOutOfTries }),
        }
    }
}

fn finish(p: &Paths) -> Result<PathBuf, Failure> {
    std::fs::rename(&p.part, &p.done).map_err(disk)?;
    let _ = std::fs::remove_file(&p.meta);
    Ok(p.done.clone())
}

#[cfg(test)]
mod tests {
    use super::super::test_server::{Reply, Request, Server};
    use super::super::verify::vector;
    use super::*;
    use serde_json::json;
    use std::sync::Arc;
    use std::sync::atomic::{AtomicUsize, Ordering};

    fn scratch(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("flowship-updater-{name}-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    /// The key a build of `version` is rightly signed with: Stable for a release, Dev for a prerelease.
    fn signing_key(version: &str) -> String {
        if flowship_core::update::Version::parse(version).is_some_and(|v| v.is_prerelease()) { vector::fake_pubkey([4; 8]) } else { vector::pubkey() }
    }

    fn manifest_json(version: &str, url: &str) -> Vec<u8> {
        json!({
            "version": version,
            "notes": "Faster and kinder.",
            "pub_date": "2026-12-04T00:00:00Z",
            "platforms": { "darwin-aarch64": { "url": url, "signature": vector::shaped_signature(version, &signing_key(version)) } }
        })
        .to_string()
        .into_bytes()
    }

    fn engine(cache: &Path, current: &str, channel: Channel) -> Engine {
        Engine {
            // The loopback server needs no proxy; a machine-wide one must not get in the way.
            client: reqwest::Client::builder().no_proxy().timeout(Duration::from_secs(20)).build().unwrap(),
            cache: cache.to_path_buf(),
            install: Install {
                current_version: current.into(),
                channel,
                os: "darwin".into(),
                arch: "aarch64".into(),
                installer: Some("app".into()),
                stable_key: vector::pubkey(),
                dev_key: Some(vector::fake_pubkey([4; 8])),
                known_bad: vec![],
                // The tests' rule: the release server is a plain server on this computer.
                addresses: crate::models::Addresses::ThisComputerToo,
            },
            manifest_backoff: updates::MANIFEST_BACKOFF.instant(),
            download_backoff: updates::DOWNLOAD_BACKOFF.instant(),
            // minisign's test vector predates versioned signatures; the binding has its own tests.
            binding: Binding::Skip,
        }
    }

    fn offer(server: &Server, version: &str) -> Offer {
        Offer { version: version.into(), notes: None, target: "darwin-aarch64".into(), url: server.url("/pkg"), signature: vector::signature(), signer: Signer::Stable }
    }

    /// A file of `len` bytes that no signature covers, for the download tests that do not check a signature.
    fn blob(len: usize) -> Vec<u8> {
        (0..len).map(|i| (i % 251) as u8).collect()
    }

    fn block_on<F: std::future::Future>(f: F) -> F::Output {
        tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap()
            .block_on(async { tokio::time::timeout(Duration::from_secs(60), f).await.expect("the test waited more than 60 seconds") })
    }

    #[test]
    fn updater_checks_reads_the_manifest_and_offers_the_signed_build() {
        let server = Server::start(|req, _| match req.path.as_str() {
            "/latest.json" => Reply::ok(&manifest_json("0.1.3", "http://127.0.0.1:1/pkg")),
            _ => Reply::status(404),
        });
        let cache = scratch("check");
        let verdict = block_on(engine(&cache, "0.1.2", Channel::Stable).check(&[server.url("/latest.json")])).unwrap();
        let Verdict::Offer(o) = verdict else { panic!("expected an offer, got {verdict:?}") };
        assert_eq!((o.version.as_str(), o.target.as_str(), o.notes.as_deref()), ("0.1.3", "darwin-aarch64", Some("Faster and kinder.")));
        // Up to date.
        assert_eq!(block_on(engine(&cache, "0.1.3", Channel::Stable).check(&[server.url("/latest.json")])).unwrap(), Verdict::UpToDate);
    }

    #[test]
    fn updater_refuses_a_manifest_it_cannot_trust_before_downloading_anything() {
        let server = Server::start(|req, _| match req.path.as_str() {
            "/other-key.json" => {
                // Same shape, but the signature names a key that is not the app's.
                let mut body: serde_json::Value = serde_json::from_slice(&manifest_json("0.1.3", "https://example.com/p")).unwrap();
                let other = vector::b64(format!("untrusted comment: s\n{}\ntrusted comment: t\n{}\n", vector::b64(&[b"ED".as_slice(), &[9u8; 72]].concat()), vector::b64(&[0u8; 64])).as_bytes());
                body["platforms"]["darwin-aarch64"]["signature"] = other.into();
                Reply::ok(body.to_string().as_bytes())
            }
            "/no-platform.json" => Reply::ok(json!({ "version": "0.1.3", "platforms": {} }).to_string().as_bytes()),
            "/garbage.json" => Reply::ok(b"<html>not json</html>"),
            _ => Reply::status(404),
        });
        let cache = scratch("refuse");
        let e = engine(&cache, "0.1.2", Channel::Stable);
        let verdict = |p: &str| block_on(e.check(&[server.url(p)]));
        assert!(matches!(verdict("/other-key.json"), Ok(Verdict::Refused(Refusal::BadSignature(_)))));
        assert_eq!(verdict("/no-platform.json"), Ok(Verdict::Refused(Refusal::NoBuildForThisPlatform)));
        assert_eq!(verdict("/garbage.json"), Err(Failure::Refused(Refusal::BadVersion)));
        assert_eq!(server.hits("/pkg"), 0, "nothing was downloaded");
    }

    #[test]
    fn updater_a_missing_release_and_a_failing_server_are_told_apart() {
        let tries = Arc::new(AtomicUsize::new(0));
        let counted = tries.clone();
        let server = Server::start(move |req, nth| match req.path.as_str() {
            "/down.json" => {
                counted.fetch_add(1, Ordering::SeqCst);
                Reply::status(503)
            }
            "/flaky.json" if nth < 2 => Reply::status(503),
            "/flaky.json" => Reply::ok(&manifest_json("0.1.3", "http://127.0.0.1:1/pkg")),
            _ => Reply::status(404),
        });
        let cache = scratch("failing");
        let e = engine(&cache, "0.1.2", Channel::Stable);
        assert_eq!(block_on(e.check(&[server.url("/none.json")])), Err(Failure::NotPublished));
        assert_eq!(server.hits("/none.json"), 1, "a 404 is not retried");
        assert_eq!(block_on(e.check(&[server.url("/down.json")])), Err(Failure::Unreachable));
        assert_eq!(tries.load(Ordering::SeqCst), 3, "the manifest is tried three times");
        assert!(matches!(block_on(e.check(&[server.url("/flaky.json")])), Ok(Verdict::Offer(_))), "two failures, then success");
        // Nothing listening at all reads as offline.
        let dead = {
            let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
            format!("http://127.0.0.1:{}/latest.json", l.local_addr().unwrap().port())
        };
        assert_eq!(block_on(e.check(&[dead])), Err(Failure::Offline));
    }

    #[test]
    fn updater_dev_reads_both_channels_and_installs_the_newest() {
        let server = Server::start(|req, _| match req.path.as_str() {
            "/dev.json" => Reply::ok(&manifest_json("0.1.4-dev.9", "http://127.0.0.1:1/dev")),
            "/stable.json" => Reply::ok(&manifest_json("0.1.5", "http://127.0.0.1:1/stable")),
            _ => Reply::status(404),
        });
        let cache = scratch("dev");
        let e = engine(&cache, "0.1.4-dev.8", Channel::Dev);
        let both = [server.url("/dev.json"), server.url("/stable.json")];
        let Ok(Verdict::Offer(o)) = block_on(e.check(&both)) else { panic!() };
        assert_eq!(o.version, "0.1.5", "a stable release newer than the dev build wins");
        // The dev manifest missing is fine as long as stable can be read.
        let Ok(Verdict::Offer(o)) = block_on(e.check(&[server.url("/missing.json"), server.url("/stable.json")])) else { panic!() };
        assert_eq!(o.version, "0.1.5");
        // Back to Stable from a dev build: the lower stable number is the offer.
        let down = engine(&cache, "0.2.0-dev.57", Channel::Stable);
        let Ok(Verdict::Offer(o)) = block_on(down.check(&[server.url("/stable.json")])) else { panic!() };
        assert_eq!(o.version, "0.1.5");
    }

    #[test]
    fn updater_downloads_verifies_and_keeps_the_package() {
        let server = Server::start(|req, _| if req.path == "/pkg" { Reply::file(vector::PAYLOAD, req) } else { Reply::status(404) });
        let cache = scratch("download");
        let e = engine(&cache, "0.1.2", Channel::Stable);
        let o = offer(&server, "0.1.3");
        let mut seen = Vec::new();
        let path = block_on(e.fetch_package(&o, &mut |got, total| seen.push((got, total)))).unwrap();
        assert_eq!(std::fs::read(&path).unwrap(), vector::PAYLOAD);
        assert_eq!(seen.last(), Some(&(4, Some(4))));
        assert!(!cache.join("update-0.1.3-darwin-aarch64.part").exists(), "no partial file is left");
        // A second request is answered from the kept file: no second download.
        block_on(e.fetch_package(&o, &mut |_, _| {})).unwrap();
        assert_eq!(server.hits("/pkg"), 1);
    }

    #[test]
    fn updater_resumes_a_dropped_download_from_the_byte_it_reached() {
        let file = blob(100_000);
        let served = file.clone();
        let server = Server::start(move |req, nth| {
            if req.path != "/pkg" {
                return Reply::status(404);
            }
            // The first answer drops the connection 30,000 bytes in; the next ones are whole.
            let reply = if nth == 0 { Reply::file_cut(&served, req, 30_000) } else { Reply::file(&served, req) };
            reply.with_header("ETag", "\"abc\"")
        });
        let cache = scratch("resume");
        let o = offer(&server, "0.1.3");
        let path = block_on(download(&engine(&cache, "0.1.2", Channel::Stable).client, &cache, &o, updates::DOWNLOAD_BACKOFF.instant(), &mut |_, _| {})).unwrap();
        assert_eq!(std::fs::read(path).unwrap(), file, "the pieces join into the same file");
        let asks: Vec<Option<u64>> = server.requests().iter().map(|r| r.range_from).collect();
        assert_eq!(asks.len(), 2);
        assert_eq!(asks[0], None);
        assert!(asks[1].is_some_and(|from| from > 0), "the second request asked for the rest: {asks:?}");
        // It also says which version of the file it holds, so a file that changed meanwhile is sent whole.
        assert_eq!(server.requests()[1].if_range.as_deref(), Some("\"abc\""));
    }

    #[test]
    fn updater_resumes_after_the_app_was_closed_midway() {
        let file = blob(60_000);
        let served = file.clone();
        let phase = Arc::new(AtomicUsize::new(0));
        let seen = phase.clone();
        let server = Server::start(move |req, _| if seen.load(Ordering::SeqCst) == 0 { Reply::file_cut(&served, req, 20_000) } else { Reply::file(&served, req) });
        let cache = scratch("relaunch");
        let o = offer(&server, "0.1.3");
        let client = engine(&cache, "0.1.2", Channel::Stable).client;
        // One try, then give up, as when the app quits: the partial file stays.
        let one_try = Backoff { tries: 1, ..updates::DOWNLOAD_BACKOFF.instant() };
        assert!(block_on(download(&client, &cache, &o, one_try, &mut |_, _| {})).is_err());
        let part = cache.join("update-0.1.3-darwin-aarch64.part");
        assert_eq!(std::fs::metadata(&part).unwrap().len(), 20_000);
        // Next launch.
        phase.store(1, Ordering::SeqCst);
        let path = block_on(download(&client, &cache, &o, updates::DOWNLOAD_BACKOFF.instant(), &mut |_, _| {})).unwrap();
        assert_eq!(std::fs::read(path).unwrap(), file);
        assert_eq!(server.requests().last().unwrap().range_from, Some(20_000));
    }

    #[test]
    fn updater_a_server_that_ignores_ranges_just_sends_the_whole_file_again() {
        let file = blob(40_000);
        let served = file.clone();
        let server = Server::start(move |req, nth| {
            let whole = Request { range_from: None, ..req.clone() };
            if nth == 0 { Reply::file_cut(&served, &whole, 10_000) } else { Reply::file(&served, &whole) }
        });
        let cache = scratch("no-range");
        let o = offer(&server, "0.1.3");
        let client = engine(&cache, "0.1.2", Channel::Stable).client;
        let path = block_on(download(&client, &cache, &o, updates::DOWNLOAD_BACKOFF.instant(), &mut |_, _| {})).unwrap();
        assert_eq!(std::fs::read(path).unwrap(), file, "no bytes are doubled");
    }

    #[test]
    fn updater_retries_with_backoff_then_gives_up_and_leaves_no_package() {
        let server = Server::start(|req, _| if req.path == "/pkg" { Reply::status(503) } else { Reply::status(404) });
        let cache = scratch("giveup");
        let e = engine(&cache, "0.1.2", Channel::Stable);
        let o = offer(&server, "0.1.3");
        assert_eq!(block_on(e.fetch_package(&o, &mut |_, _| {})), Err(Failure::Unreachable));
        assert_eq!(server.hits("/pkg"), updates::DOWNLOAD_BACKOFF.tries as usize, "all six tries were used");
        assert!(!cache.join("update-0.1.3-darwin-aarch64.pkg").exists());
        // A missing file is not retried.
        let gone = Server::start(|_, _| Reply::status(404));
        assert_eq!(block_on(e.fetch_package(&offer(&gone, "0.1.3"), &mut |_, _| {})), Err(Failure::NotPublished));
        assert_eq!(gone.hits("/pkg"), 1);
    }

    #[test]
    fn updater_waits_between_retries() {
        let server = Server::start(|_, _| Reply::status(503));
        let cache = scratch("waits");
        let mut e = engine(&cache, "0.1.2", Channel::Stable);
        e.download_backoff = Backoff { tries: 3, first: Duration::from_millis(60), cap: Duration::from_millis(500) };
        let started = std::time::Instant::now();
        let _ = block_on(e.fetch_package(&offer(&server, "0.1.3"), &mut |_, _| {}));
        // 60 ms, then 120 ms.
        assert!(started.elapsed() >= Duration::from_millis(170), "{:?}", started.elapsed());
        assert_eq!(server.hits("/pkg"), 3);
    }

    #[test]
    fn updater_a_download_that_fails_its_signature_is_discarded() {
        // The server serves different bytes than the signature covers.
        let server = Server::start(|_, _| Reply::ok(b"Test"));
        let cache = scratch("tampered");
        let e = engine(&cache, "0.1.2", Channel::Stable);
        assert_eq!(block_on(e.fetch_package(&offer(&server, "0.1.3"), &mut |_, _| {})), Err(Failure::Damaged));
        assert_eq!(server.hits("/pkg"), 2, "fetched once more from the first byte, then given up");
        let left: Vec<_> = std::fs::read_dir(&cache).unwrap().flatten().map(|e| e.file_name()).collect();
        assert!(left.is_empty(), "nothing kept: {left:?}");
    }

    #[test]
    fn updater_a_kept_package_that_no_longer_verifies_is_removed_and_fetched_again() {
        let server = Server::start(|req, _| Reply::file(vector::PAYLOAD, req));
        let cache = scratch("rotted");
        let e = engine(&cache, "0.1.2", Channel::Stable);
        let o = offer(&server, "0.1.3");
        let path = block_on(e.fetch_package(&o, &mut |_, _| {})).unwrap();
        std::fs::write(&path, b"bitrot").unwrap();
        assert_eq!(e.cached(&o), None);
        assert!(!path.exists());
        block_on(e.fetch_package(&o, &mut |_, _| {})).unwrap();
        assert_eq!(server.hits("/pkg"), 2);
    }

    #[test]
    fn updater_a_partial_file_for_another_release_is_not_continued() {
        let file = blob(10_000);
        let served = file.clone();
        let server = Server::start(move |req, _| Reply::file(&served, req));
        let cache = scratch("other-release");
        let o = offer(&server, "0.1.3");
        // A leftover from an earlier release of the same version and target, whose address and signature differ.
        std::fs::write(cache.join("update-0.1.3-darwin-aarch64.part"), vec![1u8; 5_000]).unwrap();
        std::fs::write(cache.join("update-0.1.3-darwin-aarch64.part.meta"), "url=http://127.0.0.1:1/old\nsignature=old\n").unwrap();
        let client = engine(&cache, "0.1.2", Channel::Stable).client;
        let path = block_on(download(&client, &cache, &o, updates::DOWNLOAD_BACKOFF.instant(), &mut |_, _| {})).unwrap();
        assert_eq!(std::fs::read(path).unwrap(), file);
        assert_eq!(server.requests()[0].range_from, None, "started from the first byte");
    }

    #[test]
    fn updater_a_stable_number_signed_with_the_dev_key_is_refused_before_any_download() {
        // Code pushed to any branch could sign with the Dev key. It must not pass as a stable release.
        let server = Server::start(|req, _| match req.path.as_str() {
            "/forged.json" => {
                let mut body: serde_json::Value = serde_json::from_slice(&manifest_json("0.1.3", "http://127.0.0.1:1/pkg")).unwrap();
                body["platforms"]["darwin-aarch64"]["signature"] = vector::shaped_signature("0.1.3", &vector::fake_pubkey([4; 8])).into();
                Reply::ok(body.to_string().as_bytes())
            }
            _ => Reply::status(404),
        });
        let cache = scratch("forged");
        for channel in [Channel::Stable, Channel::Dev] {
            let verdict = block_on(engine(&cache, "0.1.2", channel).check(&[server.url("/forged.json")]));
            assert!(matches!(verdict, Ok(Verdict::Refused(Refusal::BadSignature(why))) if why.contains("different key")), "{channel:?}: {verdict:?}");
        }
        assert_eq!(server.hits("/pkg"), 0);
    }

    #[test]
    fn updater_a_signature_without_the_version_fails_the_real_check_in_production_mode() {
        // Same download, signed with the real test key, but the engine runs the way the app does: the signature
        // must name the version. The vector's comment does not, so the file is thrown away.
        let server = Server::start(|req, _| Reply::file(vector::PAYLOAD, req));
        let cache = scratch("unbound");
        let mut e = engine(&cache, "0.1.2", Channel::Stable);
        e.binding = Binding::Required;
        assert_eq!(block_on(e.fetch_package(&offer(&server, "0.1.3"), &mut |_, _| {})), Err(Failure::Damaged));
        assert_eq!(std::fs::read_dir(&cache).unwrap().count(), 0, "nothing is kept");
    }

    #[test]
    fn updater_the_apps_client_refuses_a_redirect_to_this_computer() {
        // A service on this computer, and a host that redirects the package to it.
        let local = Server::start(|_, _| Reply::ok(b"a service on this computer"));
        let target = local.url("/pkg");
        let hop = Server::start(move |_, _| Reply::Full { status: 302, headers: vec![("Location".into(), target.clone())], body: Vec::new() });
        let cache = scratch("app-redirect");
        let result = block_on(download(&client().unwrap(), &cache, &offer(&hop, "0.1.3"), updates::DOWNLOAD_BACKOFF.instant(), &mut |_, _| {}));
        assert!(result.is_err(), "{result:?}");
        assert_eq!(local.hits("/pkg"), 0, "the app's client never follows a redirect to this computer");
    }

    #[test]
    fn updater_a_redirect_to_plain_http_is_not_followed() {
        let file_host = Server::start(|_, _| Reply::ok(b"the real file"));
        let file_url = file_host.url("/pkg").replace("127.0.0.1", "localhost");
        // A server that redirects the download to an address that is not https and not this computer.
        let server = Server::start(|_, _| Reply::Full { status: 302, headers: vec![("Location".into(), "http://downloads.example.invalid/pkg".into())], body: Vec::new() });
        let cache = scratch("redirect");
        let client = reqwest::Client::builder().no_proxy().redirect(redirect_policy(crate::models::Addresses::ThisComputerToo)).timeout(Duration::from_secs(20)).build().unwrap();
        let o = offer(&server, "0.1.3");
        assert_eq!(block_on(download(&client, &cache, &o, updates::DOWNLOAD_BACKOFF.instant(), &mut |_, _| {})), Err(Failure::Unreachable));
        assert_eq!(server.hits("/pkg"), 1, "asked once, not retried through the redirect");
        // To this computer or https it is followed (a local server stands in for GitHub's file host).
        let hop = Server::start(move |_, _| Reply::Full { status: 302, headers: vec![("Location".into(), file_url.clone())], body: Vec::new() });
        let path = block_on(download(&client, &cache, &offer(&hop, "0.1.3"), updates::DOWNLOAD_BACKOFF.instant(), &mut |_, _| {})).unwrap();
        assert_eq!(std::fs::read(path).unwrap(), b"the real file", "a redirect to this computer is allowed (the test's own file host)");
    }

    #[test]
    fn updater_a_file_larger_than_allowed_is_refused_by_its_length_and_without_one() {
        // Declared too large: refused before a byte is written.
        let declared = Server::start(|_, _| Reply::Cut { status: 200, headers: vec![], declared: (updates::MAX_PACKAGE_BYTES + 1) as usize, body: vec![0u8; 10] });
        let cache = scratch("toolarge");
        let e = engine(&cache, "0.1.2", Channel::Stable);
        assert_eq!(block_on(e.fetch_package(&offer(&declared, "0.1.3"), &mut |_, _| {})), Err(Failure::TooLarge));
        assert_eq!(std::fs::read_dir(&cache).unwrap().filter_map(Result::ok).filter(|f| f.file_name().to_string_lossy().ends_with(".part")).count(), 0);
    }

    #[test]
    fn updater_launch_tidy_keeps_what_a_newer_version_needs() {
        let cache = scratch("launch-tidy");
        for name in [
            "update-0.1.2-darwin-aarch64.pkg",
            "update-0.1.3-darwin-aarch64.pkg",
            "update-0.1.4-darwin-aarch64.part",
            "update-0.1.4-darwin-aarch64.part.meta",
            "update-0.2.0-dev.5-darwin-aarch64.pkg",
            "update-0.1.1-windows-x86_64-nsis.pkg",
            "stray.tmp",
        ] {
            std::fs::write(cache.join(name), b"x").unwrap();
        }
        tidy_stale(&cache, "0.1.3");
        let mut left: Vec<String> = std::fs::read_dir(&cache).unwrap().flatten().map(|e| e.file_name().to_string_lossy().to_string()).collect();
        left.sort();
        assert_eq!(left, vec!["update-0.1.4-darwin-aarch64.part", "update-0.1.4-darwin-aarch64.part.meta", "update-0.2.0-dev.5-darwin-aarch64.pkg"]);
        assert_eq!(version_in_name("update-0.2.0-dev.5-darwin-aarch64.pkg").as_deref(), Some("0.2.0-dev.5"));
    }

    #[test]
    fn updater_tidy_removes_everything_but_the_wanted_package() {
        let cache = scratch("tidy");
        let server = Server::start(|req, _| Reply::file(vector::PAYLOAD, req));
        let e = engine(&cache, "0.1.2", Channel::Stable);
        let (old, new) = (offer(&server, "0.1.2"), offer(&server, "0.1.3"));
        for o in [&old, &new] {
            block_on(e.fetch_package(o, &mut |_, _| {})).unwrap();
        }
        std::fs::write(cache.join("stray.part"), b"x").unwrap();
        e.tidy(Some(&new));
        let left: Vec<String> = std::fs::read_dir(&cache).unwrap().flatten().map(|e| e.file_name().to_string_lossy().to_string()).collect();
        assert_eq!(left, vec!["update-0.1.3-darwin-aarch64.pkg"]);
        e.tidy(None);
        assert_eq!(std::fs::read_dir(&cache).unwrap().count(), 0);
    }
}
