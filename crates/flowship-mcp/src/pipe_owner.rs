//! Who holds FlowShip's pipe on Windows, and what the bridge says when it is
//! not FlowShip for this bridge (idea 9). The checks themselves read the
//! process on the other end (`winpipe`); this part is plain logic, compiled on
//! every system, so its tests also run on the build Mac.

/// Mandatory integrity levels (the last sub-authority of a process's label).
pub const MEDIUM: u32 = 0x2000;
pub const HIGH: u32 = 0x3000;

/// The process on the other end of the pipe, as the bridge sees it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Owner {
    /// FlowShip, as this user, with at least the bridge's rights.
    FlowShip,
    /// A process of another Windows user.
    OtherUser,
    /// FlowShip runs normally and the bridge was started as administrator
    /// (its agent runs elevated). Refused: an elevated agent must not trust a
    /// process with fewer rights, but the user can fix it by starting the
    /// agent the same way as FlowShip.
    BridgeElevated,
    /// A program with fewer rights than the bridge (a low-integrity program of
    /// the same user that took the name while FlowShip was not listening).
    FewerRights,
    /// The same user and rights, but not FlowShip's executable.
    NotFlowShip,
    /// The other end could not be read.
    Unknown,
}

/// Judges the other end from what could be read about it.
pub fn judge(same_user: Option<bool>, theirs: Option<u32>, ours: Option<u32>, name_ok: Option<bool>) -> Owner {
    match same_user {
        None => return Owner::Unknown,
        Some(false) => return Owner::OtherUser,
        Some(true) => {}
    }
    let (Some(theirs), Some(ours)) = (theirs, ours) else { return Owner::Unknown };
    if theirs < ours {
        // The bridge runs elevated and the other end is a normal process.
        return if ours >= HIGH && theirs >= MEDIUM && name_ok == Some(true) { Owner::BridgeElevated } else { Owner::FewerRights };
    }
    match name_ok {
        Some(true) => Owner::FlowShip,
        Some(false) => Owner::NotFlowShip,
        None => Owner::Unknown,
    }
}

/// What the bridge tells its agent when it did not use the pipe at `pipe`.
pub fn refusal(owner: Owner, pipe: &str, app: &str) -> String {
    match owner {
        Owner::FlowShip => format!("{app} is on the other end of the pipe at {pipe}."),
        Owner::BridgeElevated => format!(
            "{app} runs without administrator rights, and this agent was started as administrator, so the bridge did not connect to it. Start the agent the same way as {app}, without administrator rights."
        ),
        Owner::OtherUser => format!("The pipe at {pipe} belongs to another Windows user, so the bridge did not use it."),
        Owner::FewerRights => format!("The pipe at {pipe} is held by a program with fewer rights than this bridge, so the bridge did not use it. Quit {app} and start it again."),
        Owner::NotFlowShip => format!("The pipe at {pipe} is held by a program that is not {app}, so the bridge did not use it."),
        Owner::Unknown => format!("The bridge could not check who holds the pipe at {pipe}, so it did not use it."),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const LOW: u32 = 0x1000;

    #[test]
    fn pipe_owner_verdicts() {
        // FlowShip as this user, both normal, or both elevated.
        assert_eq!(judge(Some(true), Some(MEDIUM), Some(MEDIUM), Some(true)), Owner::FlowShip);
        assert_eq!(judge(Some(true), Some(HIGH), Some(HIGH), Some(true)), Owner::FlowShip);
        assert_eq!(judge(Some(true), Some(HIGH), Some(MEDIUM), Some(true)), Owner::FlowShip);
        // The agent was started as administrator, FlowShip was not.
        assert_eq!(judge(Some(true), Some(MEDIUM), Some(HIGH), Some(true)), Owner::BridgeElevated);
        // A low-integrity program took the name.
        assert_eq!(judge(Some(true), Some(LOW), Some(MEDIUM), Some(true)), Owner::FewerRights);
        assert_eq!(judge(Some(true), Some(LOW), Some(HIGH), Some(true)), Owner::FewerRights);
        // A normal program that is not FlowShip, seen from an elevated bridge.
        assert_eq!(judge(Some(true), Some(MEDIUM), Some(HIGH), Some(false)), Owner::FewerRights);
        assert_eq!(judge(Some(false), Some(MEDIUM), Some(MEDIUM), Some(true)), Owner::OtherUser);
        assert_eq!(judge(Some(true), Some(MEDIUM), Some(MEDIUM), Some(false)), Owner::NotFlowShip);
        assert_eq!(judge(None, None, None, None), Owner::Unknown);
        assert_eq!(judge(Some(true), None, Some(MEDIUM), Some(true)), Owner::Unknown);
    }

    #[test]
    fn an_elevated_agent_is_told_the_truth() {
        let text = refusal(Owner::BridgeElevated, r"\\.\pipe\FlowShip-flow-S-1-5-21-1", "FlowShip");
        assert!(text.contains("administrator") && text.contains("Start the agent the same way"), "{text}");
        assert!(!text.contains("does not belong"), "{text}");
        for owner in [Owner::OtherUser, Owner::FewerRights, Owner::NotFlowShip, Owner::Unknown] {
            let text = refusal(owner, "p", "FlowShip");
            assert!(!text.contains("administrator") && text.contains("did not use it"), "{owner:?}: {text}");
        }
    }
}
