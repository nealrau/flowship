//! Update channels. Stable builds come from the master branch, dev builds from
//! the dev branch (versions like 0.3.0-dev.57). The app asks this module whether
//! a version found by the updater should be offered.

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Channel {
    Stable,
    Dev,
}

impl Channel {
    pub fn parse(s: &str) -> Channel {
        if s.eq_ignore_ascii_case("dev") {
            Channel::Dev
        } else {
            Channel::Stable
        }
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

impl Version {
    pub fn parse(s: &str) -> Option<Version> {
        let s = s.trim().trim_start_matches('v');
        let (core, pre) = match s.split_once('-') {
            Some((c, p)) => (c, p.split('.').map(str::to_string).collect()),
            None => (s, Vec::new()),
        };
        let core = core.split('+').next()?;
        let mut parts = core.split('.').map(|p| p.parse::<u64>().ok());
        Some(Version {
            major: parts.next()??,
            minor: parts.next()??,
            patch: parts.next()??,
            pre,
        })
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
        let base =
            (self.major, self.minor, self.patch).cmp(&(other.major, other.minor, other.patch));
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
}
