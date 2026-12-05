//! Replacing the installed app (macOS). The new version is unpacked next to the
//! old one, checked, and then the two folders are exchanged in a single step
//! (`renamex_np` with `RENAME_SWAP`), so the app's path never points at nothing
//! and never at half an app. The old version is kept beside it until the new one
//! has confirmed it started (see `rollback.rs`).
//!
//! Layout, for `/Applications/FlowShip.app` (hidden names, same folder, so every
//! move is a rename on one volume):
//!   .FlowShip-staging/       the archive unpacks here
//!   .FlowShip-incoming.app   the checked new version, waiting
//!   .FlowShip-previous.app   the old version, after the swap
//!   .FlowShip-failed.app     where a version that did not start is put while rolling back

use flowship_core::update::Version;
use flowship_core::updates;
use std::ffi::CString;
use std::io;
use std::os::unix::ffi::OsStrExt;
use std::os::unix::fs::PermissionsExt;
use std::path::{Component, Path, PathBuf};

#[derive(Debug)]
pub enum InstallError {
    /// The folder the app is in is not ours to change. The caller may try another way.
    Permission,
    /// The app runs from a disk image, a translocated copy, or another read-only place: moving it is the fix.
    ReadOnly,
    /// The package is not a proper copy of this app.
    Bad(String),
    Io(String),
}

impl std::fmt::Display for InstallError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            InstallError::Permission => write!(f, "this folder cannot be changed without an administrator"),
            InstallError::ReadOnly => write!(f, "this copy of the app is on a read-only disk or in a protected place"),
            InstallError::Bad(why) => write!(f, "{why}"),
            InstallError::Io(why) => write!(f, "{why}"),
        }
    }
}

impl From<io::Error> for InstallError {
    fn from(e: io::Error) -> Self {
        if e.raw_os_error() == Some(libc::EROFS) {
            InstallError::ReadOnly
        } else if e.kind() == io::ErrorKind::PermissionDenied {
            InstallError::Permission
        } else {
            InstallError::Io(e.to_string())
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Layout {
    pub app: PathBuf,
    pub staging: PathBuf,
    pub incoming: PathBuf,
    pub previous: PathBuf,
    pub failed: PathBuf,
}

pub fn layout(app: &Path) -> Layout {
    let parent = app.parent().unwrap_or(Path::new("/"));
    let stem = app.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_else(|| "App".into());
    Layout {
        app: app.to_path_buf(),
        staging: parent.join(format!(".{stem}-staging")),
        incoming: parent.join(format!(".{stem}-incoming.app")),
        previous: parent.join(format!(".{stem}-previous.app")),
        failed: parent.join(format!(".{stem}-failed.app")),
    }
}

/// The `.app` folder an executable lives in, or `None` when it does not run from one (a build folder).
pub fn bundle_of(exe: &Path) -> Option<PathBuf> {
    exe.ancestors().find(|p| p.extension().is_some_and(|e| e == "app") && p.is_dir()).map(Path::to_path_buf)
}

fn remove(path: &Path) {
    if path.symlink_metadata().is_ok() {
        let _ = std::fs::remove_dir_all(path);
    }
}

/// Can the app replace itself where it is? An app opened from a disk image, or run from the temporary copy macOS
/// makes of a downloaded app ("App Translocation"), sits on a read-only volume, and every attempt would fail the
/// same way. Say so up front, so the answer is "move FlowShip to Applications" and not a failure that repeats.
pub fn check_location(app: &Path) -> Result<(), InstallError> {
    if app.components().any(|c| c.as_os_str() == "AppTranslocation") {
        return Err(InstallError::ReadOnly);
    }
    let parent = app.parent().ok_or_else(|| InstallError::Io("the app has no folder".into()))?;
    let path = CString::new(parent.as_os_str().as_bytes()).map_err(|e| InstallError::Io(e.to_string()))?;
    // SAFETY: a valid NUL-terminated path that outlives the call; access only reads it.
    if unsafe { libc::access(path.as_ptr(), libc::W_OK) } == 0 {
        return Ok(());
    }
    Err(io::Error::last_os_error().into())
}

/// Unpacks `archive` (the bytes of the release's `.app.tar.gz`, the same bytes whose signature was just checked),
/// checks that it is this app at `version`, and leaves it at `layout.incoming`. The installed app is not touched.
pub fn stage(archive: &[u8], layout: &Layout, bundle_id: &str, version: &str) -> Result<(), InstallError> {
    for stale in [&layout.staging, &layout.incoming] {
        remove(stale);
    }
    std::fs::create_dir(&layout.staging)?;
    let staged = unpack_and_check(archive, layout, bundle_id, version);
    remove(&layout.staging);
    if staged.is_err() {
        remove(&layout.incoming);
    }
    staged
}

fn unpack_and_check(archive: &[u8], layout: &Layout, bundle_id: &str, version: &str) -> Result<(), InstallError> {
    let mut tar = tar::Archive::new(flate2::read::GzDecoder::new(archive));
    let (mut total, mut entries) = (0u64, 0u64);
    for entry in tar.entries().map_err(|e| InstallError::Bad(format!("not a readable archive: {e}")))? {
        let mut entry = entry.map_err(|e| InstallError::Bad(format!("damaged archive: {e}")))?;
        let path = entry.path().map_err(|e| InstallError::Bad(e.to_string()))?.to_path_buf();
        if path.components().any(|c| !matches!(c, Component::Normal(_) | Component::CurDir)) {
            return Err(InstallError::Bad(format!("the archive points outside itself: {}", path.display())));
        }
        entries += 1;
        total = total.saturating_add(entry.header().size().unwrap_or(0));
        if entries > updates::MAX_UNPACKED_ENTRIES || total > updates::MAX_UNPACKED_BYTES {
            return Err(InstallError::Bad("the archive is far larger than an app".into()));
        }
        entry.unpack_in(&layout.staging).map_err(|e| InstallError::Bad(format!("could not unpack {}: {e}", path.display())))?;
    }
    // Exactly one folder that is really a folder: a link named like an app is not one.
    let mut apps = std::fs::read_dir(&layout.staging)?.flatten().filter(|e| e.path().extension().is_some_and(|x| x == "app") && e.file_type().is_ok_and(|t| t.is_dir()));
    let (Some(found), None) = (apps.next(), apps.next()) else {
        return Err(InstallError::Bad("the archive does not hold exactly one app".into()));
    };
    check_bundle(&found.path(), bundle_id, version)?;
    // Folders made by the archive may be 0700 from the temp location; an app must be readable by anyone who may open it.
    let mut mode = std::fs::metadata(found.path())?.permissions();
    mode.set_mode(mode.mode() | 0o755);
    std::fs::set_permissions(found.path(), mode)?;
    std::fs::rename(found.path(), &layout.incoming)?;
    Ok(())
}

/// Is this folder our app, at the announced version, with a program in it?
/// The whole version is compared, the prerelease part too: a `0.2.5-dev.9` package is not `0.2.5`.
pub fn check_bundle(bundle: &Path, bundle_id: &str, version: &str) -> Result<(), InstallError> {
    let info = bundle.join("Contents/Info.plist");
    let value = plist::Value::from_file(&info).map_err(|e| InstallError::Bad(format!("the new app has no readable Info.plist: {e}")))?;
    let dict = value.as_dictionary().ok_or_else(|| InstallError::Bad("Info.plist is not a dictionary".into()))?;
    let text = |key: &str| dict.get(key).and_then(|v| v.as_string()).map(str::to_string);
    let id = text("CFBundleIdentifier").unwrap_or_default();
    if id != bundle_id {
        return Err(InstallError::Bad(format!("the package is for another app ({id})")));
    }
    let in_bundle = text("CFBundleShortVersionString").unwrap_or_default();
    let (found, wanted) = (Version::parse(&in_bundle), Version::parse(version));
    if found.is_none() || found != wanted {
        return Err(InstallError::Bad(format!("the package holds version {in_bundle}, not {version}")));
    }
    let exe = text("CFBundleExecutable").ok_or_else(|| InstallError::Bad("the new app names no program".into()))?;
    let exe = bundle.join("Contents/MacOS").join(exe);
    let runnable = std::fs::metadata(&exe).map(|m| m.is_file() && m.permissions().mode() & 0o111 != 0).unwrap_or(false);
    if !runnable {
        return Err(InstallError::Bad("the new app's program is missing".into()));
    }
    Ok(())
}

/// Exchanges two folders in one step.
fn swap_paths(a: &Path, b: &Path) -> io::Result<()> {
    let (a, b) = (CString::new(a.as_os_str().as_bytes())?, CString::new(b.as_os_str().as_bytes())?);
    // SAFETY: both are valid NUL-terminated strings that outlive the call; renamex_np only reads them.
    let result = unsafe { libc::renamex_np(a.as_ptr(), b.as_ptr(), libc::RENAME_SWAP) };
    if result == 0 { Ok(()) } else { Err(io::Error::last_os_error()) }
}

/// Puts `layout.incoming` where the app is and keeps the old app at `layout.previous`. All of it or none of it.
pub fn swap(layout: &Layout) -> Result<(), InstallError> {
    if !layout.incoming.is_dir() {
        return Err(InstallError::Bad("the new version is not ready".into()));
    }
    remove(&layout.previous);
    match swap_paths(&layout.incoming, &layout.app) {
        Ok(()) => {
            // The old app now sits at `incoming`: move it to its keeping place. If that fails, swap back.
            if let Err(e) = std::fs::rename(&layout.incoming, &layout.previous) {
                let _ = swap_paths(&layout.incoming, &layout.app);
                return Err(e.into());
            }
            Ok(())
        }
        // The disk cannot exchange two folders (not APFS): two renames, undone if the second fails.
        Err(e) if matches!(e.raw_os_error(), Some(libc::ENOTSUP | libc::EINVAL | libc::ENOSYS)) => {
            std::fs::rename(&layout.app, &layout.previous)?;
            if let Err(e) = std::fs::rename(&layout.incoming, &layout.app) {
                let _ = std::fs::rename(&layout.previous, &layout.app);
                return Err(e.into());
            }
            Ok(())
        }
        Err(e) => Err(e.into()),
    }
}

/// Undoes `swap` before anything has run: the previous app goes back in place and the new one is discarded.
pub fn undo(layout: &Layout) -> Result<(), InstallError> {
    swap_paths(&layout.previous, &layout.app)?;
    remove(&layout.previous);
    Ok(())
}

/// Removes everything the install left beside the app.
pub fn clean_up(layout: &Layout) {
    for p in [&layout.staging, &layout.incoming, &layout.previous, &layout.failed] {
        remove(p);
    }
}

#[cfg(test)]
pub mod fixtures {
    use super::*;

    pub const ID: &str = "io.github.nealrau.flowship";

    pub fn scratch(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("flowship-bundle-{name}-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    /// A minimal app: Info.plist, an executable, and a marker file that says which version it is.
    pub fn fake_app(dir: &Path, name: &str, version: &str, bundle_id: &str) -> PathBuf {
        let app = dir.join(name);
        std::fs::create_dir_all(app.join("Contents/MacOS")).unwrap();
        let mut info = plist::Dictionary::new();
        info.insert("CFBundleIdentifier".into(), bundle_id.into());
        info.insert("CFBundleShortVersionString".into(), version.into());
        info.insert("CFBundleExecutable".into(), "flowship".into());
        plist::Value::Dictionary(info).to_file_xml(app.join("Contents/Info.plist")).unwrap();
        std::fs::write(app.join("Contents/MacOS/flowship"), format!("#!/bin/sh\necho {version}\n")).unwrap();
        std::fs::set_permissions(app.join("Contents/MacOS/flowship"), std::fs::Permissions::from_mode(0o755)).unwrap();
        std::fs::write(app.join("Contents/version.txt"), version).unwrap();
        app
    }

    pub fn version_of(app: &Path) -> String {
        std::fs::read_to_string(app.join("Contents/version.txt")).unwrap_or_default()
    }

    /// The `.app.tar.gz` a release holds: the app folder at the top.
    pub fn archive_of(app: &Path, to: &Path) {
        let file = std::fs::File::create(to).unwrap();
        let mut builder = tar::Builder::new(flate2::write::GzEncoder::new(file, flate2::Compression::fast()));
        builder.append_dir_all(app.file_name().unwrap(), app).unwrap();
        builder.into_inner().unwrap().finish().unwrap();
    }
}

#[cfg(test)]
mod tests {
    use super::fixtures::*;
    use super::*;

    fn stage_file(archive: &Path, layout: &Layout, id: &str, version: &str) -> Result<(), InstallError> {
        stage(&std::fs::read(archive).unwrap(), layout, id, version)
    }

    fn installed(version: &str) -> (PathBuf, Layout) {
        let dir = scratch("install");
        let app = fake_app(&dir, "FlowShip.app", version, ID);
        let l = layout(&app);
        (dir, l)
    }

    fn package(dir: &Path, version: &str) -> PathBuf {
        let build = scratch("build");
        let app = fake_app(&build, "FlowShip.app", version, ID);
        let archive = dir.join("FlowShip.app.tar.gz");
        archive_of(&app, &archive);
        archive
    }

    #[test]
    fn updater_install_replaces_the_app_in_one_step_and_keeps_the_old_one() {
        let (dir, l) = installed("0.1.2");
        let archive = package(&dir, "0.1.3");
        stage_file(&archive, &l, ID, "0.1.3").unwrap();
        assert_eq!(version_of(&l.app), "0.1.2", "staging does not touch the installed app");
        assert_eq!(version_of(&l.incoming), "0.1.3");
        assert!(!l.staging.exists());
        swap(&l).unwrap();
        assert_eq!(version_of(&l.app), "0.1.3");
        assert_eq!(version_of(&l.previous), "0.1.2");
        assert!(!l.incoming.exists());
        // The new app is runnable.
        let program = l.app.join("Contents/MacOS/flowship");
        assert!(std::fs::metadata(program).unwrap().permissions().mode() & 0o111 != 0);
        // Putting it back before anything ran restores the old one exactly.
        undo(&l).unwrap();
        assert_eq!(version_of(&l.app), "0.1.2");
        assert!(!l.previous.exists());
    }

    #[test]
    fn updater_install_never_leaves_a_half_installed_app() {
        let (dir, l) = installed("0.1.2");
        // Not an archive at all.
        let junk = dir.join("junk.tar.gz");
        std::fs::write(&junk, b"this is not an archive").unwrap();
        assert!(matches!(stage_file(&junk, &l, ID, "0.1.3"), Err(InstallError::Bad(_))));
        // A truncated archive.
        let whole = package(&dir, "0.1.3");
        let bytes = std::fs::read(&whole).unwrap();
        let cut = dir.join("cut.tar.gz");
        std::fs::write(&cut, &bytes[..bytes.len() / 2]).unwrap();
        assert!(stage_file(&cut, &l, ID, "0.1.3").is_err());
        // Another app's package, or another version than announced.
        let other = {
            let build = scratch("other");
            let app = fake_app(&build, "FlowShip.app", "0.1.3", "com.example.other");
            let to = dir.join("other.tar.gz");
            archive_of(&app, &to);
            to
        };
        assert!(matches!(stage_file(&other, &l, ID, "0.1.3"), Err(InstallError::Bad(m)) if m.contains("another app")));
        assert!(matches!(stage_file(&whole, &l, ID, "0.2.0"), Err(InstallError::Bad(m)) if m.contains("not 0.2.0")));
        // Through all of it the installed app is the one it was, and nothing is left beside it.
        assert_eq!(version_of(&l.app), "0.1.2");
        for p in [&l.staging, &l.incoming, &l.previous, &l.failed] {
            assert!(!p.exists(), "{} was left behind", p.display());
        }
        // And a swap without a staged app changes nothing.
        assert!(matches!(swap(&l), Err(InstallError::Bad(_))));
        assert_eq!(version_of(&l.app), "0.1.2");
    }

    #[test]
    fn updater_install_refuses_an_archive_that_reaches_outside_itself() {
        let (dir, l) = installed("0.1.2");
        let evil = dir.join("evil.tar.gz");
        {
            let file = std::fs::File::create(&evil).unwrap();
            let mut gz = flate2::write::GzEncoder::new(file, flate2::Compression::fast());
            // A hand-made header: the tar builder refuses to write "..".
            let mut header = [0u8; 512];
            let name = b"../escaped.txt";
            header[..name.len()].copy_from_slice(name);
            header[100..108].copy_from_slice(b"0000644\0");
            header[124..136].copy_from_slice(b"00000000004\0");
            header[156] = b'0';
            header[257..263].copy_from_slice(b"ustar\0");
            header[148..156].copy_from_slice(b"        ");
            let sum: u32 = header.iter().map(|b| *b as u32).sum();
            header[148..156].copy_from_slice(format!("{sum:06o}\0 ").as_bytes());
            std::io::Write::write_all(&mut gz, &header).unwrap();
            let mut data = [0u8; 512];
            data[..4].copy_from_slice(b"evil");
            std::io::Write::write_all(&mut gz, &data).unwrap();
            std::io::Write::write_all(&mut gz, &[0u8; 1024]).unwrap();
            gz.finish().unwrap();
        }
        assert!(matches!(stage_file(&evil, &l, ID, "0.1.3"), Err(InstallError::Bad(m)) if m.contains("outside")));
        assert!(!dir.join("escaped.txt").exists());
        assert!(!l.app.parent().unwrap().parent().unwrap().join("escaped.txt").exists());
    }

    #[test]
    fn updater_install_in_a_folder_we_cannot_write_asks_for_another_way() {
        let (dir, l) = installed("0.1.2");
        let archive = package(&dir, "0.1.3");
        let apps = l.app.parent().unwrap().to_path_buf();
        std::fs::set_permissions(&apps, std::fs::Permissions::from_mode(0o555)).unwrap();
        let attempt = stage_file(&archive, &l, ID, "0.1.3");
        std::fs::set_permissions(&apps, std::fs::Permissions::from_mode(0o755)).unwrap();
        // Running as root ignores folder permissions; there is nothing to see then.
        if unsafe { libc::geteuid() } != 0 {
            assert!(matches!(attempt, Err(InstallError::Permission)), "{attempt:?}");
        }
        assert_eq!(version_of(&l.app), "0.1.2");
    }

    #[test]
    fn updater_install_finds_the_app_an_executable_runs_from() {
        let (_dir, l) = installed("0.1.2");
        let exe = l.app.join("Contents/MacOS/flowship");
        assert_eq!(bundle_of(&exe), Some(l.app.clone()));
        assert_eq!(bundle_of(Path::new("/Users/someone/project/target/debug/flowship")), None);
    }

    #[test]
    fn updater_install_a_dev_package_cannot_pass_as_the_stable_version() {
        let (dir, l) = installed("0.2.4");
        let dev = package(&dir, "0.2.5-dev.9");
        // Announced as the plain 0.2.5: the whole version is compared, so it is refused.
        assert!(matches!(stage_file(&dev, &l, ID, "0.2.5"), Err(InstallError::Bad(m)) if m.contains("0.2.5-dev.9")));
        assert!(!l.incoming.exists());
        // Announced as what it is, it is fine.
        stage_file(&dev, &l, ID, "0.2.5-dev.9").unwrap();
        assert_eq!(version_of(&l.app), "0.2.4");
    }

    #[test]
    fn updater_install_a_top_level_link_named_like_an_app_is_not_an_app() {
        let (dir, l) = installed("0.1.2");
        let victim = dir.join("victim");
        std::fs::create_dir_all(&victim).unwrap();
        std::fs::set_permissions(&victim, std::fs::Permissions::from_mode(0o700)).unwrap();
        let evil = dir.join("link.tar.gz");
        {
            let file = std::fs::File::create(&evil).unwrap();
            let mut builder = tar::Builder::new(flate2::write::GzEncoder::new(file, flate2::Compression::fast()));
            let mut header = tar::Header::new_gnu();
            header.set_entry_type(tar::EntryType::Symlink);
            header.set_size(0);
            header.set_mode(0o755);
            builder.append_link(&mut header, "FlowShip.app", &victim).unwrap();
            builder.into_inner().unwrap().finish().unwrap();
        }
        assert!(matches!(stage_file(&evil, &l, ID, "0.1.3"), Err(InstallError::Bad(m)) if m.contains("exactly one app")));
        let mode = std::fs::metadata(&victim).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode, 0o700, "the folder the link pointed at was not touched");
        assert_eq!(version_of(&l.app), "0.1.2");
    }

    #[test]
    fn updater_install_an_archive_that_claims_to_be_enormous_is_refused_before_it_is_unpacked() {
        let (dir, l) = installed("0.1.2");
        let bomb = dir.join("bomb.tar.gz");
        {
            let file = std::fs::File::create(&bomb).unwrap();
            let mut gz = flate2::write::GzEncoder::new(file, flate2::Compression::fast());
            let mut header = [0u8; 512];
            let name = b"FlowShip.app/big";
            header[..name.len()].copy_from_slice(name);
            header[100..108].copy_from_slice(b"0000644\0");
            // 8 GiB in octal.
            header[124..136].copy_from_slice(b"100000000000");
            header[156] = b'0';
            header[257..263].copy_from_slice(b"ustar\0");
            header[148..156].copy_from_slice(b"        ");
            let sum: u32 = header.iter().map(|b| *b as u32).sum();
            header[148..156].copy_from_slice(format!("{sum:06o}\0 ").as_bytes());
            std::io::Write::write_all(&mut gz, &header).unwrap();
            gz.finish().unwrap();
        }
        assert!(matches!(stage_file(&bomb, &l, ID, "0.1.3"), Err(InstallError::Bad(m)) if m.contains("far larger")));
        assert!(!l.staging.exists() && !l.incoming.exists());
    }

    #[test]
    fn updater_install_a_read_only_place_is_said_plainly_and_not_retried_as_a_failure() {
        // A disk image or a translocated copy.
        let translocated = Path::new("/private/var/folders/xy/T/AppTranslocation/ABCD-1234/d/FlowShip.app");
        assert!(matches!(check_location(translocated), Err(InstallError::ReadOnly)));
        // The error a read-only volume gives.
        let rofs: InstallError = io::Error::from_raw_os_error(libc::EROFS).into();
        assert!(matches!(rofs, InstallError::ReadOnly));
        let denied: InstallError = io::Error::from_raw_os_error(libc::EACCES).into();
        assert!(matches!(denied, InstallError::Permission));
        // A normal folder we can write to passes.
        let (_dir, l) = installed("0.1.2");
        assert!(check_location(&l.app).is_ok());
    }

    #[test]
    fn updater_install_stage_replaces_leftovers_from_an_earlier_try() {
        let (dir, l) = installed("0.1.2");
        std::fs::create_dir_all(l.staging.join("junk")).unwrap();
        std::fs::create_dir_all(&l.incoming).unwrap();
        stage_file(&package(&dir, "0.1.3"), &l, ID, "0.1.3").unwrap();
        assert_eq!(version_of(&l.incoming), "0.1.3");
        assert!(!l.staging.exists());
    }
}
