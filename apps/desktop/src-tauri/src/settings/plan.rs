//! Settings for the account and the Free and Premium tiers (idea 8) (docs/flow-upgrade/contracts.md). Owner: builder-paid.
//! Mirrors `apps/desktop/src/bridge/areas/plan.ts` (camelCase JSON, same defaults).
//!
//! Holds no secret and no personal data: the session token lives in the vault
//! (`account:session`); this is only what the app last heard from the service.

use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct PlanSettings {
    /// A development override for the service: kept only as an exact loopback
    /// address, honored only in debug builds (account::choose_service).
    pub service_url: String,
    /// Signed in to a FlowShip account (the token itself is in the vault).
    pub signed_in: bool,
    /// "free" or "premium", as the service last said.
    pub tier: String,
    /// When the service last answered, in milliseconds since 1970. 0 for never.
    pub checked_at: u64,
    /// Premium given by FlowShip without a purchase (the service's grant), as
    /// the service last said: there is then no plan to manage in Stripe.
    pub grant: bool,
    /// The account's username (without "@") as the service last said, "" for
    /// none: shown in the Home header and the Account section offline too.
    pub username: String,
}

impl Default for PlanSettings {
    fn default() -> Self {
        PlanSettings { service_url: String::new(), signed_in: false, tier: "free".into(), checked_at: 0, grant: false, username: String::new() }
    }
}

/// A username as the service makes it: 3 to 20 characters, a to z, 0 to 9 and
/// underscore. Anything else is not shown.
pub fn valid_username(name: &str) -> bool {
    (3..=20).contains(&name.len()) && name.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_')
}

/// A service on this Mac, written exactly as `http://127.0.0.1:<port>`,
/// `http://localhost:<port>` or `http://[::1]:<port>` (an optional final slash
/// aside), normalized. Anything else (another host, a look-alike such as
/// `localhost.example`, a user name, a path or a query) is None.
pub fn loopback_service(url: &str) -> Option<String> {
    let u = reqwest::Url::parse(url.trim()).ok()?;
    if u.scheme() != "http" || !u.username().is_empty() || u.password().is_some() || u.query().is_some() || u.fragment().is_some() || !(u.path().is_empty() || u.path() == "/") {
        return None;
    }
    let host = u.host_str()?;
    if !matches!(host, "127.0.0.1" | "localhost" | "[::1]") {
        return None;
    }
    Some(format!("http://{host}:{}", u.port()?))
}

impl PlanSettings {
    /// Clamps values the UI could send out of range.
    pub fn normalized(mut self) -> Self {
        // Only a development override on this Mac can be stored; the real
        // service address is built into the app (account::default_service_url).
        self.service_url = loopback_service(&self.service_url).unwrap_or_default();
        self.tier = flowship_core::plan::Tier::parse(&self.tier).as_str().to_string();
        if !self.signed_in {
            self.tier = "free".into();
        }
        // A grant is Premium; anything else has none.
        if !self.signed_in || !valid_username(&self.username) {
            self.username.clear();
        }
        if self.tier != "premium" {
            self.grant = false;
        }
        self
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn account_plan_settings_normalize() {
        let s = PlanSettings { service_url: "http://example.com/".into(), signed_in: false, tier: "premium".into(), checked_at: 1, grant: true, username: "sam".into() }.normalized();
        assert_eq!(s.service_url, "", "plain http to another host is not allowed");
        assert_eq!(s.tier, "free", "signed out is always Free");
        assert!(!s.grant, "and has no grant");
        assert_eq!(s.username, "", "and no username");
        // Since the review: settings may hold only a loopback development address; https hosts come from the build.
        let s = PlanSettings { service_url: "http://127.0.0.1:8787/".into(), signed_in: true, tier: "PREMIUM".into(), checked_at: 1, grant: false, username: "sam_writes".into() }.normalized();
        assert_eq!(s.service_url, "http://127.0.0.1:8787");
        assert_eq!(s.tier, "premium");
        assert_eq!(s.username, "sam_writes");
        for bad in ["Sam", "sa", "sam writes", "s\u{e1}m", "@sam", "abcdefghijklmnopqrstu"] {
            assert_eq!(PlanSettings { signed_in: true, username: bad.into(), ..Default::default() }.normalized().username, "", "{bad} is not a username");
        }
        assert_eq!(PlanSettings { tier: "gold".into(), signed_in: true, ..Default::default() }.normalized().tier, "free");
        assert_eq!(serde_json::to_value(PlanSettings::default()).unwrap(), serde_json::json!({ "serviceUrl": "", "signedIn": false, "tier": "free", "checkedAt": 0, "grant": false, "username": "" }));
        // A settings file from before grants reads as no grant.
        let old: PlanSettings = serde_json::from_value(serde_json::json!({ "serviceUrl": "", "signedIn": true, "tier": "premium", "checkedAt": 5 })).unwrap();
        assert!(!old.grant);
        assert_eq!(old.username, "", "and as no username");
    }

    #[test]
    fn account_service_address_in_settings_is_only_an_exact_loopback_one() {
        let n = |u: &str| PlanSettings { service_url: u.into(), ..Default::default() }.normalized().service_url;
        for bad in [
            "http://localhost.evil.example",
            "http://localhost.evil.example:8787",
            "http://127.0.0.1.evil.example:8787",
            "https://evil.example",
            "https://cloud.example",
            "http://user@127.0.0.1:8787",
            "http://127.0.0.1:8787/somewhere",
            "http://127.0.0.1:8787?x=1",
            "ftp://127.0.0.1:8787",
        ] {
            assert_eq!(n(bad), "", "{bad} must not be kept");
        }
        assert_eq!(n("http://127.0.0.1:8787/"), "http://127.0.0.1:8787");
        assert_eq!(n("http://localhost:9000"), "http://localhost:9000");
        assert_eq!(n("http://[::1]:8787"), "http://[::1]:8787");
    }
}
