//! The Free and Premium tiers and the pace rules of unlimited usage (idea 8). Owner: builder-paid.
//! See docs/flow-upgrade/contracts.md and docs/pricing.md. Standard library only, like the rest of this crate.
//!
//! Free: the user brings a key and needs no account. Premium: FlowShip's
//! models for Agent and Flow, paced by a cost bucket after very heavy use.
//! A key the user marked "In use" always wins, and Code mode always uses the
//! user's own key.

use std::time::Duration;

/// The user's plan.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Tier {
    #[default]
    Free,
    Premium,
}

impl Tier {
    /// Reads the plan name the service and the settings use. Anything else is Free.
    pub fn parse(s: &str) -> Tier {
        if s.trim().eq_ignore_ascii_case("premium") { Tier::Premium } else { Tier::Free }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Tier::Free => "free",
            Tier::Premium => "premium",
        }
    }
}

/// What a model request is for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Work {
    /// Agent plans and steps.
    Agent,
    /// Flow's own requests (Smart mode, replies, polishing).
    Flow,
    /// Code mode sessions.
    Code,
}

/// Where a model request goes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Route {
    /// The key the user marked "In use".
    OwnKey,
    /// FlowShip's Premium service.
    Premium,
    /// Neither: the caller asks for a key (or uses the on-device model).
    None,
}

/// Picks the route: a key marked "In use" first; Premium only for Agent and
/// Flow, only when signed in with Premium active; Code never uses Premium.
pub fn route(own_key_in_use: bool, signed_in: bool, tier: Tier, work: Work) -> Route {
    if own_key_in_use {
        return Route::OwnKey;
    }
    if signed_in && tier == Tier::Premium && work != Work::Code {
        return Route::Premium;
    }
    Route::None
}

/// The longest Flow waits on one pacing answer before asking again.
pub const LONGEST_PACE: Duration = Duration::from_secs(15 * 60);

/// How long to wait after the service answered "pacing" (HTTP 429, code
/// flow_pacing) with this Retry-After value: seconds, at least one, at most
/// `LONGEST_PACE`; 30 seconds when the value is missing or not a number.
pub fn pace_wait(retry_after: Option<&str>) -> Duration {
    match retry_after.and_then(|v| v.trim().parse::<u64>().ok()) {
        Some(s) => Duration::from_secs(s.max(1)).min(LONGEST_PACE),
        None => Duration::from_secs(30),
    }
}

/// One plain sentence for the pace state, from the bucket level the service
/// reports (0 to 1), with `fast` the fast Premium model's name (brand.json).
/// None when there is nothing worth saying.
pub fn pace_line(level: f64, pacing: bool, fast: &str) -> Option<String> {
    if pacing {
        Some("Flow is pacing itself after heavy use. Tasks continue as the allowance refills.".to_string())
    } else if level < 0.4 {
        Some(format!("Flow is using {fast}, its fast model, until the allowance refills."))
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn plan_tiers_parse_and_print() {
        assert_eq!(Tier::parse("premium"), Tier::Premium);
        assert_eq!(Tier::parse(" Premium "), Tier::Premium);
        assert_eq!(Tier::parse("free"), Tier::Free);
        assert_eq!(Tier::parse("gold"), Tier::Free);
        assert_eq!(Tier::Premium.as_str(), "premium");
    }

    #[test]
    fn plan_route_prefers_the_key_in_use_and_keeps_code_on_it() {
        assert_eq!(route(true, true, Tier::Premium, Work::Agent), Route::OwnKey);
        assert_eq!(route(false, true, Tier::Premium, Work::Agent), Route::Premium);
        assert_eq!(route(false, true, Tier::Premium, Work::Flow), Route::Premium);
        assert_eq!(route(false, true, Tier::Premium, Work::Code), Route::None);
        assert_eq!(route(false, true, Tier::Free, Work::Agent), Route::None);
        assert_eq!(route(false, false, Tier::Premium, Work::Agent), Route::None);
    }

    #[test]
    fn plan_pace_waits_are_bounded() {
        assert_eq!(pace_wait(Some("90")), Duration::from_secs(90));
        assert_eq!(pace_wait(Some("0")), Duration::from_secs(1));
        assert_eq!(pace_wait(Some("999999")), LONGEST_PACE);
        assert_eq!(pace_wait(Some("soon")), Duration::from_secs(30));
        assert_eq!(pace_wait(None), Duration::from_secs(30));
    }

    #[test]
    fn plan_pace_lines_are_plain() {
        assert!(pace_line(1.0, false, "Clipper").is_none());
        assert!(pace_line(0.2, false, "Clipper").unwrap().contains("fast model"));
        assert!(pace_line(0.2, false, "Clipper").unwrap().contains("using Clipper, its fast model"));
        assert!(pace_line(0.0, true, "Clipper").unwrap().contains("pacing"));
    }
}
